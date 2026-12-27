//! Desktop startup only. The compiler is synchronous on each pipeline's worker.
//! The splash samples these milestones independently of the workers' join order.
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
};

pub const PAINT: [&str; 8] = [
    "flow_ink",
    "flow_paint",
    "gather",
    "apply",
    "display",
    "choose_slots",
    "service",
    "preview",
];
pub const UI: usize = PAINT.len();
pub const COUNT: usize = UI + 2;

pub const QUEUED: u8 = 0;
pub const PREPARING: u8 = 1;
pub const CACHE: u8 = 2;
pub const COMPILING: u8 = 3;
pub const LINKING: u8 = 4;
pub const READY: u8 = 5;

#[derive(Clone, Default)]
pub struct Progress(Arc<[AtomicU8; COUNT]>);

thread_local! {
    // D3DCompile is called by wgpu and cannot take a caller-supplied context.
    static CURRENT: RefCell<Option<(Progress, usize)>> = const { RefCell::new(None) };
}

impl Progress {
    pub fn snapshot(&self) -> [u8; COUNT] {
        std::array::from_fn(|i| self.0[i].load(Ordering::Relaxed))
    }

    fn advance(&self, index: usize, stage: u8) {
        self.0[index].fetch_max(stage, Ordering::Relaxed);
    }
}

/// The two UI stages share one render pipeline. Both finish when it returns.
pub fn track<T>(progress: Option<&Progress>, first: usize, build: impl FnOnce() -> T) -> T {
    let Some(progress) = progress else {
        return build();
    };
    let last = if first == UI { UI + 1 } else { first };
    for i in first..=last {
        progress.advance(i, PREPARING);
    }
    let previous = CURRENT.replace(Some((progress.clone(), first)));
    let result = build();
    CURRENT.set(previous);
    for i in first..=last {
        progress.advance(i, READY);
    }
    result
}

/// Ignore other compiler calls, including wgpu's internal helper shaders.
pub fn compiler_stage(target: &[u8], stage: u8) {
    CURRENT.with_borrow(|current| {
        if let Some((progress, first)) = current {
            match (*first, target) {
                (UI, [b'v', b's', b'_', ..]) => progress.advance(UI, stage),
                (UI, [b'p', b's', b'_', ..]) => progress.advance(UI + 1, stage),
                (i, [b'c', b's', b'_', ..]) if i < UI => progress.advance(i, stage),
                _ => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_jobs_report_before_join_and_ui_stages_stay_separate() {
        let progress = Progress::default();
        std::thread::scope(|scope| {
            track(Some(&progress), 0, || {
                compiler_stage(b"cs_5_1", COMPILING);
                scope
                    .spawn(|| {
                        track(Some(&progress), 1, || {
                            compiler_stage(b"cs_5_1", CACHE);
                            assert_eq!(progress.snapshot()[1], CACHE);
                        })
                    })
                    .join()
                    .unwrap();
                assert_eq!(progress.snapshot()[..3], [COMPILING, READY, QUEUED]);
            });
        });
        track(Some(&progress), UI, || {
            compiler_stage(b"vs_5_1", LINKING);
            compiler_stage(b"ps_5_1", CACHE);
            assert_eq!(progress.snapshot()[UI..], [LINKING, CACHE]);
        });
        assert_eq!(progress.snapshot()[UI..], [READY, READY]);
    }
}
