//! Changes finished strokes and repaints everything after them.
//!
//! The result equals painting the stroke that way in the first place, so later brushes
//! carry the changed paint on and the recording always describes the painting.
//!
//! Repainting happens on a second set of canvas buffers over several frames. The
//! painting changes once, when the result is ready.

use crate::{
    gpu::{CanvasDims, Command, Desk, PaintGpu, Patch, MAX_COMMANDS},
    recording::{compile_events_dims, RecordedEvent, RecordedSample, Recording, SurfaceKind},
};
use egui::Pos2;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

/// Canvas pixels repainted per frame, so the window stays responsive.
const PIXELS_PER_STEP: u64 = 4_000_000;
/// A second canvas needs about 208 bytes of graphics memory for every pixel.
const LARGEST_CANVAS: u64 = 2048 * 2048;
/// Every eighth row is compared to see if the recording repaints the painting.
const CHECKED_ROW_STEP: u32 = 8;

/// The commands that repaint an event. Fails for events that can't be repainted here.
fn compile(
    event: &RecordedEvent,
    tile: &mut bool,
    dims: CanvasDims,
) -> Result<Vec<Command>, String> {
    match event {
        // Sketch and reference are separate layers that a paint stroke never touches.
        RecordedEvent::Stroke { charcoal: true, .. }
        | RecordedEvent::ClearSketch
        | RecordedEvent::ClearReference
        | RecordedEvent::ImportReference { .. } => return Ok(Vec::new()),
        RecordedEvent::Stroke {
            ink: true,
            surface: SurfaceKind::Canvas,
            ..
        } => {
            return Err("Strokes can't be moved or deleted yet in a painting that uses ink.".into())
        }
        // Live drips interleave with strokes in ways the recording does not keep.
        RecordedEvent::GravityStep { .. } => {
            return Err(
                "Strokes can't be moved or deleted yet in a painting that uses gravity.".into(),
            )
        }
        _ => {}
    }
    compile_events_dims(std::slice::from_ref(event), tile, None, dims)
}

/// A finished recalculation, ready to replace part of the painting.
pub struct Moved {
    /// The changed events and their places in the recording.
    pub changes: Vec<(usize, RecordedEvent)>,
    pub paste: Command,
}

struct Job {
    commands: VecDeque<Command>,
    total: usize,
    /// Compare with the painting when this many commands are left.
    check_at: Option<usize>,
    comparison: Option<Comparison>,
    changes: Vec<(usize, RecordedEvent)>,
}

/// The same rows of the painting and of its repainted copy, on their way from the GPU.
struct Comparison {
    buffers: [wgpu::Buffer; 2],
    ready: Arc<AtomicUsize>,
}

impl Comparison {
    fn start(buffers: [wgpu::Buffer; 2]) -> Self {
        let ready = Arc::new(AtomicUsize::new(0));
        for buffer in &buffers {
            let ready = ready.clone();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    if result.is_ok() {
                        ready.fetch_add(1, Ordering::Release);
                    }
                });
        }
        Self { buffers, ready }
    }

    fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire) == self.buffers.len()
    }

    /// Allows rounding, but not a missing stroke.
    fn matches(&self) -> bool {
        const PIXEL_BYTES: usize = 64;
        const PIGMENTS: usize = 8;
        let [painting, copy] = self
            .buffers
            .each_ref()
            .map(|b| b.slice(..).get_mapped_range());
        let pairs = painting
            .chunks_exact(PIXEL_BYTES)
            .zip(copy.chunks_exact(PIXEL_BYTES));
        let total = pairs.len();
        let different = pairs
            .filter(|(a, b)| {
                a != b && {
                    let pigments = |pixel: &[u8]| -> [f32; PIGMENTS] {
                        std::array::from_fn(|i| bytemuck::pod_read_unaligned(&pixel[i * 4..][..4]))
                    };
                    let (a, b) = (pigments(a), pigments(b));
                    a.iter().zip(&b).any(|(a, b)| (a - b).abs() > 0.02)
                }
            })
            .count();
        different * 2000 <= total
    }
}

/// Recalculates paintings after a stroke moved.
#[derive(Default)]
pub struct StrokeMover {
    scratch: Option<PaintGpu>,
    /// The scratch canvas can return to the moment before this event with one undo.
    base: Option<usize>,
    /// Repainting the recording gave the same painting.
    checked: bool,
    job: Option<Job>,
}

impl StrokeMover {
    /// Call when recorded events changed from `event` on.
    pub fn invalidate_from(&mut self, event: usize) {
        self.stop();
        self.base = self.base.filter(|base| *base <= event);
    }

    /// An interrupted job leaves the scratch canvas between two known states.
    fn stop(&mut self) {
        if self.job.take().is_some() {
            self.base = None;
        }
    }

    /// The finished share of the current recalculation.
    pub fn progress(&self) -> Option<f32> {
        let job = self.job.as_ref()?;
        Some(1. - job.commands.len() as f32 / job.total.max(1) as f32)
    }

    /// Starts to recalculate `recording` with `changes` in place of the events there.
    /// Strokes without samples leave no paint. A glass plate starts with the palette `desk`.
    pub fn start(
        &mut self,
        paint: &PaintGpu,
        recording: &Recording,
        desk: Option<Arc<Desk>>,
        changes: Vec<(usize, RecordedEvent)>,
    ) -> Result<(), String> {
        self.stop();
        let dims = paint.dims;
        if u64::from(dims.width) * u64::from(dims.height) > LARGEST_CANVAS {
            return Err(
                "Strokes can't be moved or deleted yet on canvases larger than 2048 × 2048.".into(),
            );
        }
        let mut tile = recording.tile.unwrap_or(false);
        let mut steps = Vec::with_capacity(recording.events.len());
        let index = changes
            .iter()
            .map(|(index, _)| *index)
            .min()
            .filter(|index| *index < recording.events.len())
            .ok_or("That stroke is no longer in the painting.")?;
        // The events from the first changed one on, the way they will be.
        let mut changed = Vec::new();
        for (event_index, event) in recording.events.iter().enumerate() {
            let new = changes.iter().find(|(index, _)| *index == event_index);
            let new = match new {
                Some((_, new)) => Some(compile(new, &mut tile.clone(), dims)?),
                None => None,
            };
            let step = compile(event, &mut tile, dims)?;
            if event_index >= index {
                changed.extend(new.unwrap_or_else(|| step.clone()));
            }
            steps.push(step);
        }

        if self
            .scratch
            .as_ref()
            .is_none_or(|scratch| scratch.dims != dims)
        {
            self.scratch = Some(paint.sibling());
            self.base = None;
            self.checked = false;
        }
        let scratch = self.scratch.as_mut().expect("created above");
        let mut commands = Vec::new();
        let first = match self.base.filter(|base| *base <= index) {
            Some(base) => {
                commands.push(Command::Undo);
                base
            }
            None => {
                scratch.clear_undo_history();
                commands.push(Command::Initialize);
                match desk {
                    Some(desk) => commands.push(Command::LoadDesk(desk)),
                    None => crate::recording::equip_cabinet(&mut commands),
                }
                if let Some(path) = &recording.underlayer_path {
                    let words = crate::gpu::load_png_as_substrate_sized(path.as_ref(), dims)?;
                    commands.push(Command::ImportUnderlayer(words));
                }
                0
            }
        };
        commands.extend(steps[first..index].iter().flatten().cloned());
        commands.push(Command::Snapshot);
        self.base = Some(index);

        // Repaint the original once to prove that the recording holds the whole painting.
        let mut check_after = None;
        if !self.checked {
            commands.extend(steps[index..].iter().flatten().cloned());
            check_after = Some(commands.len());
            commands.extend([Command::Undo, Command::Snapshot]);
        }

        commands.extend(changed);
        self.job = Some(Job {
            total: commands.len(),
            check_at: check_after.map(|count| commands.len() - count),
            comparison: None,
            commands: commands.into(),
            changes,
        });
        Ok(())
    }

    /// Repaints a little more. Returns the result once it is complete.
    ///
    /// `paint` must show the whole recording, with no commands still waiting.
    pub fn step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        paint: &PaintGpu,
    ) -> Result<Option<Moved>, String> {
        let (Some(job), Some(scratch)) = (&mut self.job, &mut self.scratch) else {
            return Ok(None);
        };
        if let Some(comparison) = &job.comparison {
            let _ = device.poll(wgpu::Maintain::Poll);
            if !comparison.is_ready() {
                return Ok(None);
            }
            if !comparison.matches() {
                self.stop();
                return Err(
                    "This painting can't be repainted exactly from its recording, so \
                            its strokes can't be moved or deleted."
                        .into(),
                );
            }
            job.comparison = None;
            job.check_at = None;
            self.checked = true;
        }
        let available = job.commands.len() - job.check_at.unwrap_or(0);
        let mut pixels = 0;
        let mut count = 0;
        while count < available.min(MAX_COMMANDS) && pixels < PIXELS_PER_STEP {
            pixels += match &job.commands[count] {
                Command::Dab(dab) => u64::from(dab.bounds()[2]) * u64::from(dab.bounds()[3]),
                Command::Snapshot
                | Command::Service(..)
                | Command::ServiceMaterial(..)
                | Command::EquipRack(..)
                | Command::EquipRackMaterial(..)
                | Command::AutoFlow(..) => 0,
                _ => u64::from(scratch.dims.width) * u64::from(scratch.dims.height),
            };
            count += 1;
        }
        let batch: Vec<_> = job.commands.drain(..count).collect();
        let mut encoder = device.create_command_encoder(&Default::default());
        scratch.encode(device, queue, &mut encoder, &batch);
        let rows = (job.check_at == Some(job.commands.len())).then(|| {
            [paint, &*scratch].map(|canvas| canvas.sample_rows(&mut encoder, CHECKED_ROW_STEP))
        });
        queue.submit([encoder.finish()]);
        job.comparison = rows.map(Comparison::start);
        if !job.commands.is_empty() {
            return Ok(None);
        }
        let paste = Command::Paste(Arc::new(Patch::new(scratch)));
        Ok(self.job.take().map(|job| Moved {
            changes: job.changes,
            paste,
        }))
    }
}

/// The topmost movable paint stroke within reach of `point`.
pub fn stroke_at(recording: &Recording, point: Pos2) -> Option<usize> {
    for (index, event) in recording.events.iter().enumerate().rev() {
        match event {
            RecordedEvent::Clear {
                surface: SurfaceKind::Canvas,
            }
            | RecordedEvent::ImportUnderlayer { .. } => return None,
            RecordedEvent::Stroke {
                surface: SurfaceKind::Canvas,
                ink: false,
                charcoal: false,
                diameter,
                samples,
                ..
            } if distance(samples, point) <= diameter * 0.5 => return Some(index),
            _ => {}
        }
    }
    None
}

fn distance(samples: &[RecordedSample], point: Pos2) -> f32 {
    let at = |sample: &RecordedSample| Pos2::new(sample.x, sample.y);
    let start = samples
        .first()
        .map_or(f32::INFINITY, |sample| at(sample).distance(point));
    samples.windows(2).fold(start, |nearest, pair| {
        let (from, to) = (at(&pair[0]), at(&pair[1]));
        let along = to - from;
        let share = ((point - from).dot(along) / along.length_sq().max(1e-6)).clamp(0., 1.);
        nearest.min((from + along * share).distance(point))
    })
}

pub fn shifted(samples: &[RecordedSample], by: egui::Vec2) -> Vec<RecordedSample> {
    samples
        .iter()
        .map(|sample| RecordedSample {
            x: sample.x + by.x,
            y: sample.y + by.y,
            ..*sample
        })
        .collect()
}

/// The distance along the path from its start to every sample.
fn lengths(samples: &[RecordedSample]) -> Vec<f32> {
    let mut total = 0.;
    let mut previous = None;
    samples
        .iter()
        .map(|sample| {
            let point = Pos2::new(sample.x, sample.y);
            total += previous
                .replace(point)
                .map_or(0., |p: Pos2| p.distance(point));
            total
        })
        .collect()
}

/// Evenly spaced places for points that `bent` can pull, as distances along the path.
/// A dot has none.
pub fn default_points(samples: &[RecordedSample], diameter: f32) -> Vec<f32> {
    let total = lengths(samples).last().copied().unwrap_or(0.);
    if total < 4. {
        return Vec::new();
    }
    let gaps = (total / (diameter * 2.).max(30.)).round().clamp(2., 8.);
    (0..=gaps as usize)
        .map(|point| total * point as f32 / gaps)
        .collect()
}

fn between(a: &RecordedSample, b: &RecordedSample, share: f32) -> RecordedSample {
    let mix = |a: f32, b: f32| a + (b - a) * share;
    let turn = |a: f32, b: f32| a + ((b - a + 180.).rem_euclid(360.) - 180.) * share;
    RecordedSample {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        pressure: mix(a.pressure, b.pressure),
        timestamp_ms: a.timestamp_ms
            + (b.timestamp_ms.saturating_sub(a.timestamp_ms) as f32 * share) as u32,
        angle_deg: match (a.angle_deg, b.angle_deg) {
            (Some(a), Some(b)) => Some(turn(a, b)),
            (a, _) => a,
        },
    }
}

/// Where the points lie on the canvas.
pub fn positions(samples: &[RecordedSample], points: &[f32]) -> Vec<Pos2> {
    if samples.len() < 2 {
        return Vec::new();
    }
    let lengths = lengths(samples);
    points
        .iter()
        .map(|along| {
            let next = lengths
                .partition_point(|length| length < along)
                .clamp(1, samples.len() - 1);
            let (from, to) = (lengths[next - 1], lengths[next]);
            let share = ((along - from) / (to - from).max(1e-6)).clamp(0., 1.);
            let point = between(&samples[next - 1], &samples[next], share);
            Pos2::new(point.x, point.y)
        })
        .collect()
}

/// The distance along the path to its place nearest to `point`, and how far off that is.
pub fn nearest_along(samples: &[RecordedSample], point: Pos2) -> Option<(f32, f32)> {
    let lengths = lengths(samples);
    samples
        .windows(2)
        .zip(lengths.windows(2))
        .map(|(pair, length)| {
            let from = Pos2::new(pair[0].x, pair[0].y);
            let along = Pos2::new(pair[1].x, pair[1].y) - from;
            let share = ((point - from).dot(along) / along.length_sq().max(1e-6)).clamp(0., 1.);
            (
                length[0] + (length[1] - length[0]) * share,
                (from + along * share).distance(point),
            )
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The path with one of its sorted points pulled by `by`, and the places of all points
/// on the new path. It bends smoothly up to the neighboring points.
pub fn bent(
    samples: &[RecordedSample],
    points: &[f32],
    pulled: usize,
    by: egui::Vec2,
) -> (Vec<RecordedSample>, Vec<f32>) {
    let Some(&center) = points.get(pulled) else {
        return (samples.to_vec(), points.to_vec());
    };
    let before = pulled
        .checked_sub(1)
        .map(|point| (center - points[point]).max(1e-3));
    let after = points
        .get(pulled + 1)
        .map(|point| (point - center).max(1e-3));
    let old = lengths(samples);
    // An outer point has a neighbor on one side only, and the stroke ends on the other.
    let (left, right) = (before.or(after), after.or(before));
    let (Some(left), Some(right)) = (left, right) else {
        return (samples.to_vec(), points.to_vec());
    };
    let spacing = (left.min(right) / 12.).max(0.5);

    let mut path = Vec::with_capacity(samples.len() + 64);
    let mut places = Vec::with_capacity(samples.len() + 64);
    let mut push = |sample: RecordedSample, along: f32| {
        let gap = if along < center { left } else { right };
        let near = (1. - (along - center).abs() / gap).max(0.);
        let by = by * (near * near * (3. - 2. * near));
        path.push(RecordedSample {
            x: sample.x + by.x,
            y: sample.y + by.y,
            ..sample
        });
        places.push(along);
    };
    for (index, sample) in samples.iter().enumerate() {
        if index > 0 {
            // Widely spaced samples need more points to show the bend.
            let (from, to) = (old[index - 1], old[index]);
            if to > center - left && from < center + right {
                let parts = ((to - from) / spacing).ceil() as usize;
                for part in 1..parts {
                    let share = part as f32 / parts as f32;
                    push(
                        between(&samples[index - 1], sample, share),
                        from + (to - from) * share,
                    );
                }
            }
        }
        push(*sample, old[index]);
    }

    let new = lengths(&path);
    let points = points
        .iter()
        .map(|point| {
            let next = places
                .partition_point(|place| place < point)
                .clamp(1, places.len() - 1);
            let (from, to) = (places[next - 1], places[next]);
            let share = ((point - from) / (to - from).max(1e-6)).clamp(0., 1.);
            new[next - 1] + (new[next] - new[next - 1]) * share
        })
        .collect();
    (path, points)
}

/// The path with everything within `reach` of `at` pulled by `by`, less and less towards
/// the edge. `None` if the path does not come that close.
pub fn bent_around(
    samples: &[RecordedSample],
    at: Pos2,
    by: egui::Vec2,
    reach: f32,
) -> Option<Vec<RecordedSample>> {
    let spacing = (reach / 12.).max(1.);
    let mut near_path = false;
    let mut path = Vec::with_capacity(samples.len() + 32);
    let mut push = |sample: RecordedSample| {
        let near = (1. - Pos2::new(sample.x, sample.y).distance(at) / reach).max(0.);
        near_path |= near > 0.;
        let by = by * (near * near * (3. - 2. * near));
        path.push(RecordedSample {
            x: sample.x + by.x,
            y: sample.y + by.y,
            ..sample
        });
    };
    for (index, sample) in samples.iter().enumerate() {
        if index > 0 {
            let pair = &samples[index - 1..=index];
            if distance(pair, at) < reach {
                // Widely spaced samples need more points to show the bend.
                let length =
                    Pos2::new(pair[0].x, pair[0].y).distance(Pos2::new(sample.x, sample.y));
                let parts = (length / spacing).ceil() as usize;
                for part in 1..parts {
                    push(between(&pair[0], sample, part as f32 / parts as f32));
                }
            }
        }
        push(*sample);
    }
    near_path.then_some(path)
}
