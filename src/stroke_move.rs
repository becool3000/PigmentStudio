//! Moves or deletes a finished stroke and recalculates the paint around it.
//!
//! The brush state at the start of every stroke is kept. By default a later stroke
//! is repainted from its own kept state, so it still lays down the paint it carried
//! originally and only strokes that touch changed paint need repainting. A full
//! remix instead lets the brush carry changed paint from stroke to stroke.
//!
//! Repainting happens on a second set of canvas buffers over several frames. The
//! painting changes once, when the result is ready.

use crate::{
    gpu::{CanvasDims, Command, PaintGpu, Patch, BRUSH_BYTES, MAX_COMMANDS},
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

const TILE: u32 = 16;
const STATES_PER_BUFFER: usize = 256;
/// Canvas pixels repainted per frame, so the window stays responsive.
const PIXELS_PER_STEP: u64 = 4_000_000;
/// A second canvas needs about 208 bytes of graphics memory for every pixel.
const LARGEST_CANVAS: u64 = 2048 * 2048;
/// Every eighth row is compared to see if the recording repaints the painting.
const CHECKED_ROW_STEP: u32 = 8;

/// The brush state when each recorded event started.
///
/// Slots are never overwritten while one line of copies is used at a time, so an
/// older copy stays valid for undo after a newer one saved more states.
#[derive(Clone, Default)]
pub struct BrushLog {
    states: Vec<Option<(Arc<wgpu::Buffer>, usize)>>,
    open: Option<(Arc<wgpu::Buffer>, usize)>,
}

impl BrushLog {
    /// Keeps the brush state for `event` when the returned command runs.
    pub fn save(&mut self, device: &wgpu::Device, event: usize) -> Command {
        let (buffer, slot) = self
            .open
            .take()
            .filter(|(_, slot)| *slot < STATES_PER_BUFFER)
            .unwrap_or_else(|| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Brush states"),
                    size: STATES_PER_BUFFER as u64 * BRUSH_BYTES,
                    usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                (Arc::new(buffer), 0)
            });
        self.open = Some((buffer.clone(), slot + 1));
        if self.states.len() <= event {
            self.states.resize(event + 1, None);
        }
        self.states[event] = Some((buffer.clone(), slot));
        Command::SaveBrushState(buffer, slot)
    }

    pub fn restore(&self, event: usize) -> Option<Command> {
        let (buffer, slot) = self.states.get(event)?.clone()?;
        Some(Command::RestoreBrushState(buffer, slot))
    }

    /// Forgets events from `len` on, after they were undone.
    pub fn truncate(&mut self, len: usize) {
        self.states.truncate(len);
    }

    pub fn forget(&mut self, event: usize) {
        if let Some(state) = self.states.get_mut(event) {
            *state = None;
        }
    }
}

/// A set of canvas tiles.
#[derive(Clone, PartialEq, Debug)]
struct Region {
    dims: CanvasDims,
    columns: u32,
    words: Vec<u64>,
}

impl Region {
    fn new(dims: CanvasDims) -> Self {
        let columns = dims.width.div_ceil(TILE);
        let tiles = columns * dims.height.div_ceil(TILE);
        Self {
            dims,
            columns,
            words: vec![0; tiles.div_ceil(64) as usize],
        }
    }

    fn add(&mut self, [x, y, width, height]: [u32; 4], wraps: bool) {
        let columns = spans(x, width, self.dims.width, wraps);
        for (top, bottom) in spans(y, height, self.dims.height, wraps) {
            for &(left, right) in &columns {
                for row in top / TILE..bottom.div_ceil(TILE) {
                    for column in left / TILE..right.div_ceil(TILE) {
                        let tile = row * self.columns + column;
                        self.words[tile as usize / 64] |= 1 << (tile % 64);
                    }
                }
            }
        }
    }

    fn touches(&self, other: &Self) -> bool {
        self.words.iter().zip(&other.words).any(|(a, b)| a & b != 0)
    }

    /// Returns true when this added tiles.
    fn merge(&mut self, other: &Self) -> bool {
        let mut grew = false;
        for (word, more) in self.words.iter_mut().zip(&other.words) {
            grew |= more & !*word != 0;
            *word |= more;
        }
        grew
    }

    /// The region as pixel rectangles, one for each run of tiles in a row.
    fn rects(&self) -> Vec<[u32; 4]> {
        let mut rects = Vec::new();
        for row in 0..self.dims.height.div_ceil(TILE) {
            let has = |column: u32| {
                let tile = row * self.columns + column;
                self.words[tile as usize / 64] & (1 << (tile % 64)) != 0
            };
            let mut column = 0;
            while column < self.columns {
                let start = column;
                while column < self.columns && has(column) {
                    column += 1;
                }
                if column > start {
                    let (x, y) = (start * TILE, row * TILE);
                    rects.push([
                        x,
                        y,
                        (column * TILE).min(self.dims.width) - x,
                        TILE.min(self.dims.height - y),
                    ]);
                }
                column += 1;
            }
        }
        rects
    }
}

/// The parts of `start..start + length` that lie on a side of `size` pixels.
fn spans(start: u32, length: u32, size: u32, wraps: bool) -> Vec<(u32, u32)> {
    if length == 0 {
        return Vec::new();
    }
    if !wraps {
        let end = (start + length).min(size);
        return if start < end {
            vec![(start, end)]
        } else {
            Vec::new()
        };
    }
    if length >= size {
        return vec![(0, size)];
    }
    let start = start % size;
    let end = start + length;
    if end <= size {
        vec![(start, end)]
    } else {
        vec![(start, size), (0, end - size)]
    }
}

/// How an event can change wet or dry paint on the canvas.
enum Reach {
    Nothing,
    /// Changes every pixel, each without looking at its neighbors.
    EachPixel,
    Area(Region),
}

struct Step {
    commands: Vec<Command>,
    reach: Reach,
    /// Starts with a brush that can carry paint from earlier events.
    is_stroke: bool,
}

fn compile(event: &RecordedEvent, tile: &mut bool, dims: CanvasDims) -> Result<Step, String> {
    let is_stroke = match event {
        RecordedEvent::Stroke { charcoal: true, .. }
        | RecordedEvent::ClearSketch
        | RecordedEvent::ClearReference
        | RecordedEvent::ImportReference { .. } => {
            // Sketch and reference are separate layers that a paint stroke never touches.
            return Ok(Step {
                commands: Vec::new(),
                reach: Reach::Nothing,
                is_stroke: false,
            });
        }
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
            );
        }
        RecordedEvent::Stroke { .. } | RecordedEvent::Splatter { .. } => true,
        _ => false,
    };
    let commands = compile_events_dims(std::slice::from_ref(event), tile, None, dims)?;
    let mut area = Region::new(dims);
    let mut reach = Reach::Nothing;
    for command in &commands {
        match command {
            Command::Dab(dab) if dab.bounds()[1] < dims.height => {
                area.add(dab.bounds(), dab.wraps());
            }
            Command::DryCanvas
            | Command::Clear(crate::gpu::Surface::Canvas)
            | Command::ImportUnderlayer(_) => reach = Reach::EachPixel,
            _ => {}
        }
    }
    if area.words.iter().any(|word| *word != 0) {
        reach = Reach::Area(area);
    }
    Ok(Step {
        commands,
        reach,
        is_stroke,
    })
}

/// A finished recalculation, ready to replace part of the painting.
pub struct Moved {
    pub index: usize,
    pub samples: Vec<RecordedSample>,
    pub paste: Command,
    /// The brush states that belong to the changed painting.
    pub log: BrushLog,
}

struct Job {
    commands: VecDeque<Command>,
    total: usize,
    /// Compare with the painting when this many commands are left.
    check_at: Option<usize>,
    comparison: Option<Comparison>,
    moved: Moved,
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

    /// Starts to recalculate `recording` with the stroke at `index` following `samples`.
    /// Without samples the stroke leaves no paint.
    pub fn start(
        &mut self,
        device: &wgpu::Device,
        paint: &PaintGpu,
        recording: &Recording,
        log: &BrushLog,
        (index, samples): (usize, Vec<RecordedSample>),
        remix: bool,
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
        let mut changed = None;
        for (event_index, event) in recording.events.iter().enumerate() {
            if event_index == index {
                let mut event = event.clone();
                let RecordedEvent::Stroke { samples: path, .. } = &mut event else {
                    return Err("Only paint strokes can be moved or deleted.".into());
                };
                path.clone_from(&samples);
                changed = Some(compile(&event, &mut tile.clone(), dims)?);
            }
            steps.push(compile(event, &mut tile, dims)?);
        }
        let changed = changed.ok_or("That stroke is no longer in the painting.")?;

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
        let mut log = log.clone();
        let mut commands = Vec::new();
        let first = match self.base.filter(|base| *base <= index) {
            Some(base) => {
                commands.push(Command::Undo);
                base
            }
            None => {
                scratch.clear_undo_history();
                commands.push(Command::Initialize);
                crate::recording::equip_cabinet(&mut commands);
                if let Some(path) = &recording.underlayer_path {
                    let words = crate::gpu::load_png_as_substrate_sized(path.as_ref(), dims)?;
                    commands.push(Command::ImportUnderlayer(words));
                }
                0
            }
        };
        let replay =
            |range: std::ops::Range<usize>, log: &mut BrushLog, commands: &mut Vec<Command>| {
                for event in range {
                    if steps[event].is_stroke {
                        let state = log
                            .restore(event)
                            .unwrap_or_else(|| log.save(device, event));
                        commands.push(state);
                    }
                    commands.extend(steps[event].commands.iter().cloned());
                }
            };
        replay(first..index, &mut log, &mut commands);
        commands.push(Command::Snapshot);
        self.base = Some(index);

        // Strokes from a file or an agent have no kept state yet. Repaint the original
        // once to learn them, and to prove that the recording holds the whole painting.
        let unknown = (index..steps.len())
            .any(|event| steps[event].is_stroke && log.restore(event).is_none());
        let mut check_after = None;
        if unknown || !self.checked {
            replay(index..steps.len(), &mut log, &mut commands);
            check_after = Some(commands.len());
            commands.extend([Command::Undo, Command::Snapshot]);
        }

        commands.extend(log.restore(index));
        commands.extend(changed.commands.iter().cloned());
        let rects = if remix {
            for (event, step) in steps.iter().enumerate().skip(index + 1) {
                if step.is_stroke {
                    commands.push(log.save(device, event));
                }
                commands.extend(step.commands.iter().cloned());
            }
            None
        } else {
            let region = affected(&steps, index, &changed, dims);
            for (event, step) in steps.iter().enumerate().skip(index + 1) {
                let repaint = match &step.reach {
                    Reach::Nothing => false,
                    Reach::EachPixel => true,
                    Reach::Area(area) => area.touches(&region),
                };
                if repaint {
                    commands.extend(log.restore(event).filter(|_| step.is_stroke));
                    commands.extend(step.commands.iter().cloned());
                }
            }
            Some(region.rects())
        };
        self.job = Some(Job {
            total: commands.len(),
            check_at: check_after.map(|count| commands.len() - count),
            comparison: None,
            commands: commands.into(),
            moved: Moved {
                index,
                samples,
                paste: Command::Paste(Arc::new(Patch::new(scratch, rects))),
                log,
            },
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
                | Command::SaveBrushState(..)
                | Command::RestoreBrushState(..)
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
        Ok(self.job.take().map(|job| job.moved))
    }
}

/// The tiles that can change when the stroke at `index` becomes `changed`.
///
/// A repainted stroke lands on a canvas that lacks strokes skipped as unaffected, so
/// the area grows until no stroke crosses its edge.
fn affected(steps: &[Step], index: usize, changed: &Step, dims: CanvasDims) -> Region {
    let mut region = Region::new(dims);
    for step in [&steps[index], changed] {
        if let Reach::Area(area) = &step.reach {
            region.merge(area);
        }
    }
    let later = &steps[index + 1..];
    loop {
        let mut grew = false;
        for step in later {
            if let Reach::Area(area) = &step.reach {
                grew |= area.touches(&region) && region.merge(area);
            }
        }
        if !grew {
            return region;
        }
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
