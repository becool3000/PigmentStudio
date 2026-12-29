//! Pipeline CPU stroke expansion with DX12 submission. Only the consumer owns the paint.
use super::{compile_into, Command, PaintGpu, RecordedEvent, ServeSession, STRIDE};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Diagnostics {
    Full,
    #[default]
    Summary,
    Minimal,
}

pub(super) fn summary(events: &[RecordedEvent]) -> serde_json::Value {
    let mut strokes = 0;
    let mut samples = 0;
    for event in events {
        if let RecordedEvent::Stroke {
            samples: points, ..
        } = event
        {
            strokes += 1;
            samples += points.len();
        }
    }
    serde_json::json!({"applied":events.len(),"strokes":strokes,"samples":samples})
}

pub(super) fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

impl ServeSession {
    pub(super) fn prepare_pass(&mut self, checkpoints: bool) -> Result<f64, String> {
        // Checkpoint compression needs exclusive access to the session at exact boundaries.
        if checkpoints {
            self.advance_and_report(usize::MAX, true)?;
            return Ok(0.0);
        }
        let mut tile = self.tile_state;
        let dims = self.paint.dims;
        let base = self.base_dir.as_deref();
        let pending = &self.recording.events[self.applied_len..];
        let (tx, rx) = std::sync::mpsc::sync_channel::<(Vec<Command>, bool, usize)>(1);
        let time = std::thread::scope(|scope| {
            let worker = scope.spawn(move || -> Result<Duration, String> {
                let mut blocked = Duration::ZERO;
                let begin = Instant::now();
                let mut publish = |commands: &mut Vec<Command>, tile, n| {
                    let wait = Instant::now();
                    let _ = tx.send((std::mem::take(commands), tile, n));
                    blocked += wait.elapsed();
                };
                for batch in pending.chunks(STRIDE) {
                    let mut commands = Vec::new();
                    compile_into(
                        batch,
                        &mut tile,
                        base,
                        dims,
                        &mut commands,
                        &mut |cmds, t| publish(cmds, t, 0),
                    )?;
                    publish(&mut commands, tile, batch.len());
                }
                Ok(begin.elapsed().saturating_sub(blocked))
            });
            let mut progress = Instant::now();
            let mut queued = 0;
            for (commands, tile, count) in rx {
                self.paint.tile = tile;
                self.paint.paint_all(&self.device, &self.queue, &commands);
                self.tile_state = tile;
                self.applied_len += count;
                queued += 1;
                // Prevent an unbounded backlog of command buffers on slow GPUs.
                if queued >= 4 {
                    let _ = self.device.poll(wgpu::Maintain::Wait);
                    queued = 0;
                }
                if progress.elapsed().as_secs() >= 2 {
                    eprintln!(
                        "Studio processed {} of {} events",
                        self.applied_len,
                        self.recording.events.len()
                    );
                    progress = Instant::now();
                }
            }
            worker
                .join()
                .map_err(|_| "Stroke preparation stopped".to_owned())?
        })?;
        self.ink = self.paint.keep_ink(&self.queue);
        self.settle_ink();
        Ok(ms(time))
    }
}

// GPU clock interval across the complete pass, including gaps between submissions.
pub(super) struct Timer(wgpu::QuerySet);
impl Timer {
    pub(super) fn start(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        ) {
            return None;
        }
        let q = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("Pass span"),
            ty: wgpu::QueryType::Timestamp,
            count: 2,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.write_timestamp(&q, 0);
        queue.submit([encoder.finish()]);
        Some(Self(q))
    }

    pub(super) fn finish(self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<f64> {
        use wgpu::BufferUsages as Usage;
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Pass timer"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        let resolved = buffer(Usage::QUERY_RESOLVE | Usage::COPY_SRC);
        let read = buffer(Usage::COPY_DST | Usage::MAP_READ);
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.write_timestamp(&self.0, 1);
        encoder.resolve_query_set(&self.0, 0..2, &resolved, 0);
        encoder.copy_buffer_to_buffer(&resolved, 0, &read, 0, 16);
        queue.submit([encoder.finish()]);
        PaintGpu::map_readback(device, &read, |bytes| {
            let [a, b] = bytemuck::pod_read_unaligned::<[u64; 2]>(bytes);
            b.saturating_sub(a) as f64 * f64::from(queue.get_timestamp_period()) / 1e6
        })
        .ok()
    }
}
