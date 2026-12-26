//! Tells an agent what each stroke did to the brush and which part of the surface it covered.

use super::{gpu, CanvasDims, Command, PaintGpu, RecordedEvent, Recording, ServeSession};
use crate::gpu::{Brush, BRUSH_CAPACITY};
use serde_json::json;
use std::{ops::Range, sync::Arc};

/// Loads below this mass leave no useful mark.
const EMPTY: f32 = BRUSH_CAPACITY * 0.0005;
/// Strokes that start above this mass were meant to lay down paint.
const LOADED: f32 = BRUSH_CAPACITY * 0.01;

pub(crate) struct StrokeMark {
    /// Position within the submitted events.
    event: usize,
    commands: Range<usize>,
    brush: Brush,
    oil: bool,
    tiled: bool,
    /// Extent of the stroke clipped to its surface, as `[x, y, width, height]`.
    bounds: Option<[u32; 4]>,
    loads: Option<[f32; 2]>,
}

impl StrokeMark {
    pub fn new(
        index: usize,
        event: &RecordedEvent,
        commands: Range<usize>,
        dims: CanvasDims,
        session_tile: bool,
    ) -> Option<Self> {
        let RecordedEvent::Stroke {
            surface,
            brush,
            ink,
            charcoal,
            tile,
            ..
        } = event
        else {
            return None;
        };
        let [_, _, width, height] = match (*surface).into() {
            gpu::Surface::Canvas => dims.canvas_bounds(),
            gpu::Surface::Palette => dims.palette_bounds(),
        };
        let bounds = Recording::stroke_bounds(event).and_then(|[x0, y0, x1, y1]| {
            let x0 = x0.floor().clamp(0.0, width as f32) as u32;
            let y0 = y0.floor().clamp(0.0, height as f32) as u32;
            let x1 = x1.ceil().clamp(0.0, width as f32) as u32;
            let y1 = y1.ceil().clamp(0.0, height as f32) as u32;
            (x1 > x0 && y1 > y0).then(|| [x0, y0, x1 - x0, y1 - y0])
        });
        Some(Self {
            event: index,
            commands,
            brush: (*brush).into(),
            oil: !ink && !charcoal,
            tiled: tile.unwrap_or(session_tile),
            bounds,
            loads: None,
        })
    }

    pub(super) fn read_loads(device: &wgpu::Device, log: &wgpu::Buffer, marks: &mut [Self]) {
        let brushes: Vec<_> = marks.iter().flat_map(|mark| [mark.brush; 2]).collect();
        // The paint is already committed, so a failed readback only omits the loads.
        if let Ok(loads) = PaintGpu::read_brush_loads(device, log, &brushes) {
            for (mark, load) in marks.iter_mut().zip(loads.chunks_exact(2)) {
                mark.loads = Some([load[0], load[1]]);
            }
        }
    }

    fn warning(&self) -> Option<&'static str> {
        if self.bounds.is_none() && !self.tiled {
            return Some("is outside the surface and painted nothing");
        }
        let [before, after] = self.loads.filter(|_| self.oil)?;
        // Blending and scraping with an empty mop or knife is a normal technique.
        let blends = matches!(self.brush, Brush::SoftMop | Brush::PaletteKnife);
        if before < EMPTY && after < EMPTY && !blends {
            Some("used an empty brush, so load it with set_mix or a dip first")
        } else if before >= LOADED && after < EMPTY {
            Some("ran out of paint before it ended")
        } else {
            None
        }
    }
}

pub(crate) fn percent(load: f32) -> f64 {
    (f64::from(load / BRUSH_CAPACITY) * 10_000.0).round() / 100.0
}

impl ServeSession {
    /// Paints `commands`, recording the brush load on either side of each marked stroke.
    /// The copies travel with the strokes and are read back once at the end. Submitting them
    /// separately would leave hundreds of command buffers in flight, and wgpu never frees those.
    pub(super) fn submit_reported(&mut self, commands: &[Command], marks: &mut [StrokeMark]) {
        if marks.is_empty() {
            self.submit(commands);
            return;
        }
        let log = Arc::new(PaintGpu::brush_load_log(&self.device, marks.len() * 2));
        let mut logged = Vec::with_capacity(commands.len() + marks.len() * 2);
        let mut done = 0;
        for (index, mark) in marks.iter().enumerate() {
            logged.extend_from_slice(&commands[done..mark.commands.start]);
            logged.push(Command::LogBrushLoads(log.clone(), index * 2));
            logged.extend_from_slice(&commands[mark.commands.clone()]);
            logged.push(Command::LogBrushLoads(log.clone(), index * 2 + 1));
            done = mark.commands.end;
        }
        logged.extend_from_slice(&commands[done..]);
        self.submit(&logged);

        StrokeMark::read_loads(&self.device, &log, marks);
    }

    /// Adds `strokes`, and `warnings` when a stroke probably missed its intent.
    pub(super) fn add_stroke_report(
        &self,
        response: &mut serde_json::Value,
        first_event: usize,
        marks: &[StrokeMark],
    ) {
        if marks.is_empty() {
            return;
        }
        let mut strokes = Vec::with_capacity(marks.len());
        let mut warnings = Vec::new();
        for mark in marks {
            let id = match &self.recording.events[first_event + mark.event] {
                RecordedEvent::Stroke { id, .. } => id.as_deref().unwrap_or_default(),
                _ => continue,
            };
            let mut stroke = json!({ "id": id, "bounds": mark.bounds });
            if let Some([before, after]) = mark.loads.filter(|_| mark.oil) {
                stroke["load_before_pct"] = percent(before).into();
                stroke["load_after_pct"] = percent(after).into();
            }
            strokes.push(stroke);
            if let Some(warning) = mark.warning() {
                warnings.push(format!("Stroke '{id}' {warning}."));
            }
        }
        response["strokes"] = strokes.into();
        if !warnings.is_empty() {
            response["warnings"] = warnings.into();
        }
    }
}
