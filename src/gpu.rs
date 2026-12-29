use std::num::NonZeroU64;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use wgpu::util::DeviceExt;

use crate::{
    camera::Place,
    lens::{Lens, Onto, Sheet},
};

pub const SIDE: u32 = 1024;
pub const PALETTE_WIDTH: u32 = 512;
pub const PALETTE_HEIGHT: u32 = 256;
pub const HISTORY: usize = 8;
pub const MAX_COMMANDS: usize = 1024;
/// [`PaintGpu::paint_all`] sends this many commands to the graphics card at once.
pub(crate) const STEP_COMMANDS: usize = 64;
pub const BRUSH_COUNT: usize = 6;
pub const BRUSH_LANES: usize = 14;
pub const PIGMENT_BYTES: usize = 64;
pub const AUTO_FLOW_BYTES: usize = 80;
pub const BRUSH_LOAD_BYTES: usize = BRUSH_LANES * PIGMENT_BYTES;
/// Pigment mass that fills a brush, summed over its lanes. Matches `capacity` in `paint.wgsl`.
pub const BRUSH_CAPACITY: f32 = 184_000.0;
pub const PRE_FLOW_BRUSH_BYTES: u64 = BRUSH_LOAD_BYTES as u64 + 3 * PIGMENT_BYTES as u64 + 48;
pub const STATE_DIMS_OFFSET: usize = PRE_FLOW_BRUSH_BYTES as usize - 12;
pub const BRUSH_BYTES: u64 = PRE_FLOW_BRUSH_BYTES + 6 * AUTO_FLOW_BYTES as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanvasDims {
    pub width: u32,
    pub height: u32,
}

impl Default for CanvasDims {
    fn default() -> Self {
        Self {
            width: SIDE,
            height: SIDE,
        }
    }
}

impl CanvasDims {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.clamp(128, 4096),
            height: height.clamp(128, 4096),
        }
    }

    pub fn max_history(self) -> usize {
        let pixels = u64::from(self.width) * u64::from(self.height);
        if pixels <= 2_100_000 {
            HISTORY
        } else if pixels <= 4_500_000 {
            4
        } else {
            2
        }
    }

    pub fn atlas_width(self) -> u32 {
        self.width.max(SIDE)
    }

    pub fn atlas_height(self) -> u32 {
        self.height + PALETTE_HEIGHT
    }

    pub fn paint_bytes(self) -> u64 {
        self.atlas_width() as u64 * self.atlas_height() as u64 * PIGMENT_BYTES as u64
    }

    pub fn dry_bytes(self) -> u64 {
        self.width as u64 * self.height as u64 * PIGMENT_BYTES as u64
    }

    pub fn substrate_bytes(self) -> u64 {
        self.width as u64 * self.height as u64 * 64
    }

    pub fn ink_bytes(self) -> u64 {
        self.width as u64 * self.height as u64 * 8
    }

    pub fn ref_bytes(self) -> u64 {
        self.width as u64 * self.height as u64 * 4
    }

    pub fn sketch_bytes(self) -> u64 {
        self.width as u64 * self.height as u64 * 4
    }

    pub fn readback_padded_row(self) -> u32 {
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        (self.width * 4).div_ceil(align) * align
    }

    pub fn readback_bytes(self) -> u64 {
        self.readback_padded_row() as u64 * self.height as u64
    }

    pub fn project_bytes(self) -> u64 {
        self.paint_bytes()
            + self.dry_bytes()
            + self.substrate_bytes()
            + self.ink_bytes()
            + self.sketch_bytes()
            + self.ref_bytes()
            + BRUSH_BYTES
    }

    pub fn canvas_bounds(self) -> [u32; 4] {
        [0, 0, self.width, self.height]
    }

    pub fn palette_bounds(self) -> [u32; 4] {
        [0, self.height, PALETTE_WIDTH, PALETTE_HEIGHT]
    }

    pub fn flat_load_meters(self) -> [u32; 4] {
        [640, self.height + 1, 64, 3]
    }

    pub fn rag_stain(self) -> [u32; 4] {
        [704, self.height + 1, 3, 1]
    }

    pub fn swatch_bounds(self, slot: usize) -> [u32; 4] {
        [544 + slot as u32, self.height, 1, 1]
    }

    pub fn rack_bounds(self, slot: usize) -> [u32; 4] {
        [608 + slot as u32, self.height, 1, 1]
    }
}

/// The size of a picture whose longest edge is at most `max_edge`. It never grows.
pub fn fit_within(dims: CanvasDims, max_edge: Option<u32>) -> CanvasDims {
    let longest = dims.width.max(dims.height);
    let Some(limit) = max_edge.filter(|limit| *limit < longest) else {
        return dims;
    };
    let scale = |size: u32| ((size * limit + longest / 2) / longest).max(1);
    CanvasDims {
        width: scale(dims.width),
        height: scale(dims.height),
    }
}

/// Box-average the sRGB preview. At native size the original pixels are used.
pub(crate) fn scale_alpha(pixels: &[u8], src: CanvasDims, d: CanvasDims) -> Vec<u8> {
    let CanvasDims { width, height } = d;
    let mut p = Vec::with_capacity((width * height * 4) as usize);
    // Alpha-weighted area average so invisible colors never bleed into cutouts.
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u64; 4];
            let mut count = 0;
            for j in y * src.height / height..(y + 1) * src.height / height {
                for i in x * src.width / width..(x + 1) * src.width / width {
                    let q = &pixels[((j * src.width + i) * 4) as usize..];
                    let a = q[3] as u64;
                    for c in 0..3 {
                        sum[c] += a * q[c] as u64;
                    }
                    sum[3] += a;
                    count += 1;
                }
            }
            let alpha = sum[3];
            for v in &sum[..3] {
                p.push(((v + alpha / 2) / alpha.max(1)) as u8)
            }
            p.push(((alpha + count / 2) / count) as u8);
        }
    }
    p
}
pub fn downsample_rgba(pixels: &[u8], source: CanvasDims, destination: CanvasDims) -> Vec<u8> {
    let mut output = Vec::with_capacity((destination.width * destination.height * 4) as usize);
    for y in 0..destination.height {
        let y0 = y * source.height / destination.height;
        let y1 = (y + 1) * source.height / destination.height;
        for x in 0..destination.width {
            let x0 = x * source.width / destination.width;
            let x1 = (x + 1) * source.width / destination.width;
            let count = (x1 - x0) * (y1 - y0);
            let mut sum = [0_u64; 4];
            for row in y0..y1 {
                let at = ((row * source.width + x0) * 4) as usize;
                for pixel in pixels[at..at + ((x1 - x0) * 4) as usize].chunks_exact(4) {
                    for (channel, value) in sum.iter_mut().zip(pixel) {
                        *channel += u64::from(*value);
                    }
                }
            }
            let count = u64::from(count);
            output.extend(sum.map(|value| ((value + count / 2) / count) as u8));
        }
    }
    output
}

pub fn unpad_rgba(bytes: &[u8], dims: CanvasDims) -> Vec<u8> {
    let row_bytes = (dims.width * 4) as usize;
    let padded_row = dims.readback_padded_row() as usize;
    if padded_row == row_bytes && bytes.len() == row_bytes * dims.height as usize {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(row_bytes * dims.height as usize);
    for y in 0..dims.height as usize {
        let start = y * padded_row;
        out.extend_from_slice(&bytes[start..start + row_bytes]);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Canvas,
    Palette,
}

impl Surface {
    pub fn bounds(self) -> [u32; 4] {
        match self {
            Self::Canvas => [0, 0, SIDE, SIDE],
            Self::Palette => [0, SIDE, PALETTE_WIDTH, PALETTE_HEIGHT],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brush {
    Round,
    Flat,
    Filbert,
    Fan,
    PaletteKnife,
    SoftMop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushLane {
    Left,
    Middle,
    Right,
}

impl BrushLane {
    fn selector(self) -> u32 {
        match self {
            Self::Left => 1,
            Self::Middle => 2,
            Self::Right => 3,
        }
    }
}

impl Brush {
    pub const ALL: [Self; BRUSH_COUNT] = [
        Self::Round,
        Self::Flat,
        Self::Filbert,
        Self::Fan,
        Self::PaletteKnife,
        Self::SoftMop,
    ];

    pub fn is_directional(self) -> bool {
        matches!(
            self,
            Self::Flat | Self::Filbert | Self::Fan | Self::PaletteKnife
        )
    }

    pub fn size_index(self) -> usize {
        usize::from(self.is_directional())
    }

    pub fn index(self) -> usize {
        self.profile_id() as usize
    }

    pub fn legacy_reservoir(self) -> Self {
        if self.is_directional() {
            Self::Flat
        } else {
            Self::Round
        }
    }

    pub fn load_start(self) -> u32 {
        match self {
            Self::Round => 0,
            Self::Flat => 1,
            Self::Filbert => 4,
            Self::Fan => 7,
            Self::PaletteKnife => 10,
            Self::SoftMop => 13,
        }
    }

    pub fn load_lanes(self) -> std::ops::Range<u32> {
        let start = self.load_start();
        start..start + if self.is_directional() { 3 } else { 1 }
    }

    pub fn profile_id(self) -> u32 {
        match self {
            Self::Round => 0,
            Self::Flat => 1,
            Self::Filbert => 2,
            Self::Fan => 3,
            Self::PaletteKnife => 4,
            Self::SoftMop => 5,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Dab {
    bounds: [u32; 4],
    brush: [f32; 4],
    axis: [f32; 4],
    mode: [u32; 4],
    tubes: [u32; 4],
    sweep: [f32; 4],
}

#[derive(Clone, Copy)]
pub struct BrushContact {
    pub point: egui::Pos2,
    pub radius: f32,
    pub pressure: f32,
    pub angle: f32,
}

impl Dab {
    pub(crate) fn clipped(mut self, [x, y, w, h]: [u32; 4]) -> Option<Self> {
        let [a, b, c, d] = self.bounds;
        let (left, top) = (x.max(a), y.max(b));
        let (right, bottom) = ((x + w).min(a + c), (y + h).min(b + d));
        if right <= left || bottom <= top {
            return None;
        }
        self.bounds = [left, top, right - left, bottom - top];
        Some(self)
    }
    pub fn bounds(&self) -> [u32; 4] {
        self.bounds
    }

    pub fn set_paint_transfer(&mut self, pickup: f32, laydown: f32) {
        // Oil dabs reuse the tube-operation payload without changing the GPU layout.
        self.tubes = [pickup.to_bits(), laydown.to_bits(), 1, self.tubes[3]];
    }

    pub fn set_stroke_direction(&mut self, delta: egui::Vec2) {
        if self.mode[0] == 0 && delta.length_sq() > 0.000001 {
            self.tubes[3] = (1.
                + delta.y.atan2(delta.x).rem_euclid(std::f32::consts::PI) * 255.
                    / std::f32::consts::PI) as u32;
        }
    }

    pub fn set_directional_mop(&mut self) {
        // Alternate tip profile, using the same single-lane Soft Mop reservoir.
        self.mode[2] = 6;
    }

    pub fn use_legacy_reservoir(&mut self, brush: Brush) {
        if self.mode[0] == 0 {
            self.mode[1] = brush.legacy_reservoir().load_start();
        }
    }

    #[cfg(test)]
    pub fn new(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        surface: Surface,
        brush: Brush,
        angle: f32,
    ) -> Self {
        Self::new_tiled(position, radius, pressure, surface, brush, angle, false)
    }

    #[cfg(test)]
    pub fn new_tiled(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        surface: Surface,
        brush: Brush,
        angle: f32,
        tiled: bool,
    ) -> Self {
        Self::new_tiled_dims(
            position,
            radius,
            pressure,
            surface,
            brush,
            angle,
            tiled,
            CanvasDims::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn splat_dims(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        brush: Brush,
        angle: f32,
        elongation: f32,
        tiled: bool,
        dims: CanvasDims,
    ) -> Self {
        let elong = elongation.clamp(1.0, 4.0);
        let (bounds, center) = Self::footprint_bounds_dims(
            position,
            egui::Vec2::splat(radius * elong * 1.12),
            Surface::Canvas,
            tiled,
            dims,
        );
        let (sin, cos) = angle.sin_cos();
        Self {
            bounds,
            brush: [
                center.x,
                center.y,
                radius.max(1.0),
                pressure.clamp(0.05, 1.0),
            ],
            axis: [cos, sin, elong, 0.0],
            mode: [0, brush.load_start(), 0, u32::from(tiled)],
            tubes: [0; 4],
            sweep: [0.0; 4],
        }
    }

    pub fn swept_contact_dims(
        start: BrushContact,
        end: BrushContact,
        brush: Brush,
        surface: Surface,
        tiled: bool,
        dims: CanvasDims,
    ) -> Self {
        let wrap = tiled && surface == Surface::Canvas;
        let delta = end.point - start.point;
        let radius = start.radius.max(end.radius);
        let (start_sin, start_cos) = start.angle.sin_cos();
        let (end_sin, end_cos) = end.angle.sin_cos();
        let x = start_cos.abs().max(end_cos.abs());
        let y = start_sin.abs().max(end_sin.abs());
        // Bound the rectangular blade between both endpoints. Sine and cosine
        // change by at most the angle to the nearer endpoint.
        let depth = match brush {
            Brush::Flat => 0.36,
            Brush::Filbert => 0.52,
            Brush::Fan => 0.51,
            _ => 0.22,
        };
        let pad = if matches!(brush, Brush::Round | Brush::SoftMop) {
            egui::Vec2::splat(radius * 1.07) + 0.5 * delta.abs()
        } else {
            let turn_margin = (1.0 + depth) * 0.5 * (end.angle - start.angle).abs();
            let footprint = egui::vec2(x + depth * y, y + depth * x);
            (footprint + egui::Vec2::splat(turn_margin)) * radius + 0.5 * delta.abs()
        };
        let (bounds, center) =
            Self::footprint_bounds_dims(start.point + delta * 0.5, pad, surface, wrap, dims);
        Self {
            bounds,
            brush: [center.x, center.y, start.radius, start.pressure],
            axis: [start_cos, start_sin, end_cos, end_sin],
            mode: [0, brush.load_start(), brush.profile_id(), u32::from(wrap)],
            tubes: [0; 4],
            sweep: [delta.x, delta.y, end.radius, end.pressure],
        }
    }

    fn footprint_bounds_dims(
        position: egui::Pos2,
        pad: egui::Vec2,
        surface: Surface,
        wrap: bool,
        dims: CanvasDims,
    ) -> ([u32; 4], egui::Pos2) {
        let [origin_x, origin_y, w, h] = match surface {
            Surface::Canvas => dims.canvas_bounds(),
            Surface::Palette => dims.palette_bounds(),
        };
        let (pos_x, pos_y, x, width, y, height) = if wrap {
            let px = position.x.rem_euclid(w as f32);
            let py = position.y.rem_euclid(h as f32);
            let x0 = (px - pad.x).floor() as i32;
            let x1 = (px + pad.x).ceil() as i32;
            let y0 = (py - pad.y).floor() as i32;
            let y1 = (py + pad.y).ceil() as i32;
            (
                px,
                py,
                x0.rem_euclid(w as i32) as u32,
                ((x1 - x0) as u32).clamp(1, w),
                y0.rem_euclid(h as i32) as u32,
                ((y1 - y0) as u32).clamp(1, h),
            )
        } else {
            let extent = |coordinate: f32, pad: f32, limit: u32| {
                let start = (coordinate - pad).floor().clamp(0., limit as f32) as u32;
                let end = (coordinate + pad).ceil().clamp(0., limit as f32) as u32;
                (start, end - start)
            };
            let (x, width) = extent(position.x, pad.x, w);
            let (y, height) = extent(position.y, pad.y, h);
            (position.x, position.y, x, width, y, height)
        };
        (
            [x + origin_x, y + origin_y, width, height],
            egui::pos2(pos_x + origin_x as f32, pos_y + origin_y as f32),
        )
    }

    #[cfg(test)]
    pub fn ink(position: egui::Pos2, pressure: f32, dwell: bool) -> Self {
        Self::ink_tiled(position, pressure, dwell, false)
    }

    pub fn ink_tiled(position: egui::Pos2, pressure: f32, dwell: bool, tiled: bool) -> Self {
        Self::ink_dims(position, pressure, dwell, tiled, CanvasDims::default())
    }

    pub fn ink_dims(
        position: egui::Pos2,
        pressure: f32,
        dwell: bool,
        tiled: bool,
        dims: CanvasDims,
    ) -> Self {
        let radius = Self::ink_radius(pressure);
        let mut dab = Self::new_tiled_dims(
            position,
            radius,
            pressure,
            Surface::Canvas,
            Brush::Round,
            0.,
            tiled,
            dims,
        );
        dab.mode[0] = 9;
        dab.mode[2] = u32::from(dwell);
        dab
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_tiled_dims(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        surface: Surface,
        brush: Brush,
        angle: f32,
        tiled: bool,
        dims: CanvasDims,
    ) -> Self {
        let wrap = tiled && surface == Surface::Canvas;
        let (bounds, center) = Self::footprint_bounds_dims(
            position,
            egui::Vec2::splat(radius * 1.07),
            surface,
            wrap,
            dims,
        );
        let (sin, cos) = angle.sin_cos();
        Self {
            bounds,
            brush: [center.x, center.y, radius, pressure],
            axis: [cos, sin, 1.0, 0.0],
            mode: [0, brush.load_start(), brush.profile_id(), u32::from(wrap)],
            tubes: [0; 4],
            sweep: [0.0; 4],
        }
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_load(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        surface: Surface,
        brush: Brush,
        angle: f32,
        tiled: bool,
        load_ratio: f32,
    ) -> Self {
        Self::new_with_load_dims(
            position,
            radius,
            pressure,
            surface,
            brush,
            angle,
            tiled,
            load_ratio,
            CanvasDims::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_load_dims(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        surface: Surface,
        brush: Brush,
        angle: f32,
        tiled: bool,
        load_ratio: f32,
        dims: CanvasDims,
    ) -> Self {
        let mut dab = Self::new_tiled_dims(
            position, radius, pressure, surface, brush, angle, tiled, dims,
        );
        dab.axis[2] = load_ratio.clamp(0.0, 1.0);
        dab
    }

    pub fn set_refined_tip(&mut self, weight: f32) {
        self.axis[3] = weight;
    }

    #[cfg(test)]
    pub fn charcoal(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        erase: bool,
        tiled: bool,
    ) -> Self {
        Self::charcoal_dims(
            position,
            radius,
            pressure,
            erase,
            tiled,
            CanvasDims::default(),
        )
    }

    pub fn charcoal_dims(
        position: egui::Pos2,
        radius: f32,
        pressure: f32,
        erase: bool,
        tiled: bool,
        dims: CanvasDims,
    ) -> Self {
        let mut dab = Self::new_tiled_dims(
            position,
            radius,
            pressure,
            Surface::Canvas,
            Brush::Round,
            0.,
            tiled,
            dims,
        );
        dab.mode[0] = 15;
        dab.mode[2] = 0;
        dab.axis[0] = if erase { -1.0 } else { 1.0 };
        dab
    }

    pub fn ink_radius(pressure: f32) -> f32 {
        1.3 + 2.8 * pressure
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn lettering(bounds: [u32; 4], recipe: [f32; 8], relief: f32, angle: f32) -> Self {
        let mut dab = Self::operation(bounds, 20);
        dab.brush.copy_from_slice(&recipe[..4]);
        dab.axis.copy_from_slice(&recipe[4..]);
        dab.sweep = [relief, angle.sin(), angle.cos(), 0.];
        dab
    }

    pub fn operation(bounds: [u32; 4], operation: u32) -> Self {
        Self {
            bounds,
            brush: [0.; 4],
            axis: [0.; 4],
            mode: [operation, 0, 0, 0],
            tubes: [0; 4],
            sweep: [0.0; 4],
        }
    }
}

#[derive(Clone)]
pub enum Command {
    Dab(Dab),
    Snapshot,
    Undo,
    Clear(Surface),
    Initialize,
    AdvanceInk,
    AdvanceGravity {
        strength: f32,
        viscosity: f32,
        angle_deg: f32,
    },
    CheckTubes([u32; 4]),
    Tubes,
    SeedBenchmark,
    Service(Brush, BrushService),
    ServiceMaterial(Brush, BrushService, [f32; 2]),
    SaveSwatch(usize, Surface, [u32; 2]),
    RemoveSwatch(usize),
    EquipRack(usize, [f32; 8]),
    EquipRackMaterial(usize, [f32; 8], [f32; 2]),
    AutoFlow(Brush, bool),
    DryCanvas,
    ImportUnderlayer(std::sync::Arc<Vec<u32>>),
    ImportReference(std::sync::Arc<Vec<u32>>),
    ClearSketch,
    ClearReference,
    LoadProject(std::sync::Arc<Vec<u8>>),
    /// Copies the brush loads into entry `usize` of a [`PaintGpu::brush_load_log`].
    LogBrushLoads(std::sync::Arc<wgpu::Buffer>, usize),
    Paste(std::sync::Arc<Patch>),
    /// Lays a film of wet paint on the canvas, moved by whole pixels and cut to a part of
    /// the canvas. It replaces the wet paint it covers, so dry the canvas first.
    LayFilm(std::sync::Arc<Film>, [i32; 2], [u32; 4]),
    /// Lays a sheet on a part of the canvas as a camera sees it. Dry the canvas first.
    LayThrough(std::sync::Arc<Lens>, Sheet, Place, [u32; 4]),
    /// Covers a part of the canvas with the dried paint of another one.
    LayGround(Ground, [u32; 4]),
    /// Empties a part of the canvas, except for its ink.
    ClearPart([u32; 4]),
    DryPart([u32; 4]),
    /// Brings another palette with its jars and brushes.
    LoadDesk(std::sync::Arc<Desk>),
    SetCoats(Option<Coats>),
}

/// The wet paint in a part of a canvas, without anything below it.
pub struct Film {
    paint: wgpu::Buffer,
    /// Left, top, width and height of the part.
    bounds: [u32; 4],
    /// Pixels from one row to the next in `paint`.
    stride: u32,
}

impl Film {
    pub fn bounds(&self) -> [u32; 4] {
        self.bounds
    }

    pub fn size(bounds: [u32; 4]) -> u64 {
        u64::from(bounds[2]) * u64::from(bounds[3]) * PIGMENT_BYTES as u64
    }

    /// Pixels from one row to the next.
    pub fn stride(&self) -> u32 {
        self.stride
    }

    #[cfg(test)]
    pub fn bytes(&self) -> u64 {
        self.paint.size()
    }

    /// The parts of a kept film, for saving.
    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.paint
    }

    pub fn open(bounds: [u32; 4], paint: wgpu::Buffer) -> Self {
        Self {
            paint,
            bounds,
            stride: bounds[2],
        }
    }
}

/// The dried paint of a canvas and the color it shows.
#[derive(Clone)]
pub struct Ground {
    pub dry_canvas: wgpu::Buffer,
    pub dry_substrate: wgpu::Buffer,
}

/// A palette with its jars, and the paint in the brushes.
#[derive(Clone)]
pub struct Desk {
    pub palette: wgpu::Buffer,
    pub state: wgpu::Buffer,
}

/// What a glass plate has to remember to stay see-through: every dried coat as the film it
/// was before it dried.
#[derive(Clone, Default)]
pub struct Coats {
    pub dried: Vec<std::sync::Arc<Film>>,
    /// The part of the canvas that the wet paint can cover.
    pub painted: Option<[u32; 4]>,
}

/// The undo steps of one plate, set aside while another one is painted.
#[derive(Default)]
pub struct UndoHistory(std::collections::VecDeque<UndoStep>);

impl UndoHistory {
    /// The graphics memory these steps hold.
    pub fn bytes(&self) -> u64 {
        undo_bytes(&self.0)
    }
}

fn undo_bytes(steps: &std::collections::VecDeque<UndoStep>) -> u64 {
    let bands = |step: &UndoStep| step.bands.iter().map(|band| band.data.size()).sum::<u64>();
    steps
        .iter()
        .map(|step| step.state.size() + bands(step))
        .sum()
}

/// What changed on a canvas since [`PaintGpu::take_changes`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Changes {
    pub canvas: bool,
    pub palette: bool,
}

/// Paint set aside is copied back to the easel, or read by the camera and the onion skin.
const KEPT: wgpu::BufferUsages = wgpu::BufferUsages::COPY_SRC
    .union(wgpu::BufferUsages::COPY_DST)
    .union(wgpu::BufferUsages::STORAGE);

/// Paint set aside in graphics memory.
pub fn kept_buffer(device: &wgpu::Device, label: &str, contents: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage: KEPT,
    })
}

impl Desk {
    pub fn palette_size(dims: CanvasDims) -> u64 {
        dims.paint_bytes() - Self::start(dims)
    }

    /// Where the palette begins below the canvas.
    fn start(dims: CanvasDims) -> u64 {
        u64::from(dims.height) * u64::from(dims.atlas_width()) * PIGMENT_BYTES as u64
    }
}

/// The paint, palette, jars and brushes of another canvas of the same size.
pub struct Patch {
    canvas: wgpu::Buffer,
    dry_canvas: wgpu::Buffer,
    dry_substrate: wgpu::Buffer,
    state: wgpu::Buffer,
    coats: Option<Coats>,
}

impl Patch {
    pub fn new(source: &PaintGpu) -> Self {
        Self {
            canvas: source.canvas.clone(),
            dry_canvas: source.dry_canvas.clone(),
            dry_substrate: source.dry_substrate.clone(),
            state: source.state.clone(),
            coats: source.coats.clone(),
        }
    }
}

impl Command {
    pub fn changes_document(&self) -> bool {
        match self {
            Self::Dab(dab) => dab.mode[0] != 1,
            Self::Snapshot
            | Self::Initialize
            | Self::LoadProject(_)
            | Self::LoadDesk(_)
            | Self::SetCoats(_)
            | Self::LogBrushLoads(..)
            | Self::CheckTubes(_)
            | Self::SeedBenchmark
            | Self::EquipRack(..)
            | Self::EquipRackMaterial(..) => false,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActiveLayer {
    Paint,
    Sketch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layers {
    pub active: ActiveLayer,
    pub paint_visible: bool,
    pub sketch_visible: bool,
    pub sketch_opacity: f32,
    pub reference_visible: bool,
    pub reference_opacity: f32,
    pub has_reference: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            active: ActiveLayer::Paint,
            paint_visible: true,
            sketch_visible: true,
            sketch_opacity: 1.0,
            reference_visible: true,
            reference_opacity: 0.65,
            has_reference: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportKind {
    Color,
    Transparent,
    Height,
    Normal,
    /// Unlit paint color on the ground, with no studio light, relief or reflections.
    Albedo,
    /// Perceptual roughness of the paint surface (linear, grayscale).
    Roughness,
    /// Reflection strength weighted by paint coverage (linear, grayscale).
    Specular,
}

impl ExportKind {
    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Color | Self::Transparent | Self::Albedo)
    }

    pub fn shader_mode(self) -> u32 {
        match self {
            // Albedo is the plain color pass with lighting switched off on the CPU side.
            Self::Color | Self::Albedo => 0,
            Self::Transparent => 1,
            Self::Height => 2,
            Self::Normal => 3,
            Self::Roughness => 4,
            Self::Specular => 5,
        }
    }
}

#[derive(Clone, Copy)]
pub enum BrushService {
    DipMetal(Metal, Option<BrushLane>),
    Load(usize),
    Dip(usize),
    DipCustom(usize),
    DipRack(usize),
    DipCustomLane(usize, BrushLane),
    DipRackLane(usize, BrushLane),
    Wipe(f32),
    RagWipe(f32),
    CleanLane(BrushLane),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    pub enabled: bool,
    pub impasto_depth: f32,
    pub canvas_weave: f32,
    pub specular_sheen: f32,
    pub light_angle_deg: f32,
    pub light_elevation_deg: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            enabled: true,
            impasto_depth: 1.0,
            canvas_weave: 0.35,
            specular_sheen: 1.0,
            light_angle_deg: 315.0,
            light_elevation_deg: 45.0,
        }
    }
}

impl Lighting {
    pub fn light_direction(self) -> [f32; 3] {
        let azimuth_rad = self.light_angle_deg.to_radians();
        let elevation_rad = self.light_elevation_deg.to_radians();
        let cos_el = elevation_rad.cos();
        let sin_el = elevation_rad.sin();
        // Clockwise compass angle in screen coordinates (+x right, +y down):
        // 0° = North/Top (0, -1)
        // 90° = East/Right (1, 0)
        // 180° = South/Bottom (0, 1)
        // 270° = West/Left (-1, 0)
        // 315° = Northwest/Top-Left (-0.7071, -0.7071)
        let lx = azimuth_rad.sin() * cos_el;
        let ly = -azimuth_rad.cos() * cos_el;
        let lz = sin_el;
        let len = (lx * lx + ly * ly + lz * lz).sqrt().max(0.0001);
        [lx / len, ly / len, lz / len]
    }
}

#[derive(Clone, Copy)]
pub(crate) struct WetInk {
    bounds: [u32; 4],
    remaining: u32,
}

/// Ink as recorded, before the final runoff shown by a headless session.
#[derive(Clone)]
pub(crate) struct UnsettledInk {
    wet: WetInk,
    canvas: wgpu::Buffer,
}

// Save each band before its first write in an undo step. A band is contiguous
// in the storage buffer even when the canvas has an odd width.
const UNDO_BAND_ROWS: u32 = 4;

#[derive(Clone, Copy)]
enum UndoLayer {
    Paint,
    Ink,
    Dry,
    Substrate,
    Sketch,
}

struct UndoBand {
    layer: UndoLayer,
    offset: u64,
    data: wgpu::Buffer,
}

struct UndoStep {
    ink: Option<WetInk>,
    coats: Option<Coats>,
    state: wgpu::Buffer,
    saved: [Vec<bool>; 5],
    bands: Vec<UndoBand>,
}

/// Pipeline for 16-bit exports, compiled on first use.
struct Export16 {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl Export16 {
    fn new(device: &wgpu::Device) -> Self {
        use wgpu::BufferBindingType as BufferType;
        let buffer = |binding, ty, dynamic, size| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: dynamic,
                min_binding_size: size,
            },
            count: None,
        };
        let storage = |read_only| BufferType::Storage { read_only };
        // Mirrors the bindings of the main paint layout; only binding 3 differs.
        let mut entries = vec![
            buffer(0, storage(false), false, None),
            buffer(1, storage(false), false, None),
            buffer(
                2,
                BufferType::Uniform,
                true,
                NonZeroU64::new(size_of::<Dab>() as u64),
            ),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba16Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            buffer(4, storage(true), false, None),
        ];
        entries.extend((5..=11).map(|binding| buffer(binding, storage(false), false, None)));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("16-bit export bindings"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("16-bit export layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("paint.wgsl (16-bit)"),
            source: wgpu::ShaderSource::Wgsl(pigment_engine::paint_wgsl_16bit().into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("display16"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("display"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self { layout, pipeline }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metal {
    Gold,
    Silver,
    PearlGold,
    InterferenceViolet,
    PeacockTeal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MetalPreview {
    Off = 0,
    Gold = 1,
    Silver = 2,
    Mica = 3,
}

pub struct PaintGpu {
    pub metal_preview: MetalPreview,
    pub mica_thickness_nm: f32,
    may_have_flakes: bool,
    pub dims: CanvasDims,
    export16: std::sync::OnceLock<Export16>,
    /// Bit depth of PNG exports written through [`PaintGpu::export_png`]: 8 or 16.
    pub export_bits: u8,
    bind_layout: wgpu::BindGroupLayout,
    bands: wgpu::Buffer,
    ink: Option<WetInk>,
    /// Set while the canvas is a glass plate.
    coats: Option<Coats>,
    /// The part of the canvas that changed since [`PaintGpu::take_touched`].
    touched: Option<[u32; 4]>,
    changes: Changes,
    ink_canvas: wgpu::Buffer,
    flow_ink: wgpu::ComputePipeline,
    flow_paint: wgpu::ComputePipeline,
    canvas: wgpu::Buffer,
    dry_canvas: wgpu::Buffer,
    pub dry_substrate: wgpu::Buffer,
    reference_layer: wgpu::Buffer,
    sketch_canvas: wgpu::Buffer,
    state: wgpu::Buffer,
    device: wgpu::Device,
    history: std::collections::VecDeque<UndoStep>,
    uniforms: wgpu::Buffer,
    stride: usize,
    bindings: wgpu::BindGroup,
    gather: wgpu::ComputePipeline,
    apply: wgpu::ComputePipeline,
    display: wgpu::ComputePipeline,
    choose_slots: wgpu::ComputePipeline,
    service: wgpu::ComputePipeline,
    preview: wgpu::ComputePipeline,
    output: wgpu::Texture,
    display_atlas: Option<wgpu::Texture>,
    pub lighting: Lighting,
    pub neural_gloss: bool,
    pub reflection_only: bool,
    pub canvas_tilt: egui::Vec2,
    pub layers: Layers,
    pub tile: bool,
    pub smooth_height: bool,
    pub gl_normals: bool,
    pub rack_sheen: Vec<[f32; 2]>,
}

/// Intermediate headless steps have no viewer. Keep the same two submissions
/// in flight as paint_all, but light their combined canvas bounds only once.
#[derive(Default)]
pub(crate) struct PendingDisplay {
    bounds: Option<[u32; 4]>,
    before: Option<wgpu::SubmissionIndex>,
}

impl PaintGpu {
    pub fn new(device: &wgpu::Device) -> Self {
        Self::new_sized(device, SIDE, SIDE)
    }

    pub fn new_sized(device: &wgpu::Device, width: u32, height: u32) -> Self {
        Self::with_progress(device, width, height, None)
    }

    pub fn with_progress(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        progress: Option<&crate::shader_progress::Progress>,
    ) -> Self {
        use wgpu::{
            BufferBindingType as BufferType, BufferUsages as BufferUsage,
            TextureUsages as TextureUsage,
        };
        let dims = CanvasDims::new(width, height);
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let copies = BufferUsage::COPY_SRC | BufferUsage::COPY_DST;
        #[cfg(not(target_arch = "wasm32"))]
        let ink_step = buffer("Ink flow scratch", dims.ink_bytes(), BufferUsage::STORAGE);
        let ink_canvas = buffer(
            "Ink canvas",
            dims.ink_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let canvas = buffer(
            "Pigment canvas",
            dims.paint_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let dry_canvas = buffer(
            "Dry canvas",
            dims.dry_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let dry_substrate = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Dry substrate"),
            contents: &vec![0xFFu8; dims.substrate_bytes() as usize],
            usage: copies | BufferUsage::STORAGE,
        });
        let reference_layer = buffer(
            "Reference layer",
            dims.ref_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let sketch_canvas = buffer(
            "Sketch canvas",
            dims.sketch_bytes(),
            copies | BufferUsage::STORAGE,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let paint_step = buffer(
            "Paint gravity scratch",
            dims.dry_bytes(),
            BufferUsage::STORAGE,
        );
        let history = std::collections::VecDeque::with_capacity(HISTORY);
        let mut init_state = vec![0u8; BRUSH_BYTES as usize];
        init_state[STATE_DIMS_OFFSET..STATE_DIMS_OFFSET + 12].copy_from_slice(
            bytemuck::cast_slice(&[dims.width, dims.height, dims.atlas_width()]),
        );
        let state = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Brush loads and transfer"),
            contents: &init_state,
            usage: copies | BufferUsage::STORAGE,
        });
        let band_data = crate::pigment::render_spectrum();
        let bands = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Spectral coefficients"),
            contents: bytemuck::cast_slice(band_data),
            usage: BufferUsage::STORAGE,
        });
        let stride = size_of::<Dab>()
            .next_multiple_of(device.limits().min_uniform_buffer_offset_alignment as usize);
        let uniforms = buffer(
            "Dab commands",
            (stride * (MAX_COMMANDS + 5 + crate::gif_export::ORBIT_FRAMES)) as u64,
            BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        );
        let output = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sRGB canvas"),
            size: wgpu::Extent3d {
                width: dims.atlas_width(),
                height: dims.atlas_height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: TextureUsage::STORAGE_BINDING | TextureUsage::COPY_SRC,
            view_formats: &[],
        });
        let buffer_layout =
            |binding, ty, has_dynamic_offset, min_binding_size| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset,
                    min_binding_size,
                },
                count: None,
            };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Paint bindings"),
            entries: &[
                buffer_layout(0, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(1, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(
                    2,
                    BufferType::Uniform,
                    true,
                    NonZeroU64::new(size_of::<Dab>() as u64),
                ),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                buffer_layout(4, BufferType::Storage { read_only: true }, false, None),
                #[cfg(not(target_arch = "wasm32"))]
                buffer_layout(5, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(6, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(7, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(8, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(9, BufferType::Storage { read_only: false }, false, None),
                buffer_layout(10, BufferType::Storage { read_only: false }, false, None),
                #[cfg(not(target_arch = "wasm32"))]
                buffer_layout(11, BufferType::Storage { read_only: false }, false, None),
            ],
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Paint resources"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: state.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &uniforms,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<Dab>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &output.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: bands.as_entire_binding(),
                },
                #[cfg(not(target_arch = "wasm32"))]
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: ink_step.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: ink_canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: dry_canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: dry_substrate.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: reference_layer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: sketch_canvas.as_entire_binding(),
                },
                #[cfg(not(target_arch = "wasm32"))]
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: paint_step.as_entire_binding(),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("paint.wgsl"),
            #[cfg(not(target_arch = "wasm32"))]
            source: wgpu::ShaderSource::Wgsl(pigment_engine::PAINT_WGSL.into()),
            // The web host never dispatches gravity or ink flow. Keep the shared
            // entry points, omitting just their scratch declarations and stores.
            #[cfg(target_arch = "wasm32")]
            source: wgpu::ShaderSource::Wgsl(oil_only_shader().into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Pigment compute layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions {
                    // Every shader here fills its workgroup memory before reading it.
                    // Clearing it as well makes `gather` compile six times as long.
                    zero_initialize_workgroup_memory: false,
                    ..Default::default()
                },
                cache: None,
            })
        };
        // Browsers compile in the background and have no threads to share the work with.
        #[cfg(target_arch = "wasm32")]
        let compiled = crate::shader_progress::PAINT
            .map(|entry| crate::shader_progress::track(progress, 0, || pipeline(entry)));
        // Compiling takes seconds when the shader cache is empty, so share the work.
        #[cfg(not(target_arch = "wasm32"))]
        let compiled = std::thread::scope(|scope| {
            std::array::from_fn(|i| {
                scope.spawn(move || {
                    crate::shader_progress::track(progress, i, || {
                        pipeline(crate::shader_progress::PAINT[i])
                    })
                })
            })
            .map(|thread| thread.join().expect("compile a paint shader"))
        });
        let [flow_ink, flow_paint, gather, apply, display, choose_slots, service, preview] =
            compiled;
        Self {
            dims,
            export16: std::sync::OnceLock::new(),
            export_bits: 8,
            bind_layout: layout,
            bands,
            canvas,
            dry_canvas,
            dry_substrate,
            reference_layer,
            sketch_canvas,
            ink: None,
            coats: None,
            touched: None,
            changes: Changes::default(),
            ink_canvas,
            flow_ink,
            flow_paint,
            state,
            device: device.clone(),
            history,
            uniforms,
            stride,
            bindings,
            gather,
            apply,
            display,
            choose_slots,
            service,
            preview,
            output,
            display_atlas: None,
            lighting: Lighting {
                enabled: false,
                ..Default::default()
            },
            neural_gloss: false,
            reflection_only: false,
            metal_preview: MetalPreview::Off,
            mica_thickness_nm: 135.0,
            may_have_flakes: false,
            canvas_tilt: egui::Vec2::ZERO,
            layers: Layers::default(),
            tile: false,
            smooth_height: false,
            gl_normals: false,
            rack_sheen: crate::cabinet::PIGMENTS
                .iter()
                .map(|p| {
                    let v = p.sheen.render_values();
                    [v.reflection_strength, v.roughness]
                })
                .collect(),
        }
    }

    pub fn resize_canvas(&mut self, dims: CanvasDims) {
        if self.dims != dims {
            self.allocate(dims);
        }
    }

    /// A second, blank canvas of the same size that shares the compiled shaders.
    pub fn sibling(&self) -> Self {
        self.sibling_at(self.dims)
    }

    pub fn sibling_at(&self, dims: CanvasDims) -> Self {
        let mut sibling = Self {
            metal_preview: self.metal_preview,
            mica_thickness_nm: self.mica_thickness_nm,
            may_have_flakes: true,
            dims: self.dims,
            export16: std::sync::OnceLock::new(),
            export_bits: self.export_bits,
            bind_layout: self.bind_layout.clone(),
            bands: self.bands.clone(),
            ink: None,
            coats: self.coats.as_ref().map(|_| Coats::default()),
            touched: None,
            changes: Changes::default(),
            ink_canvas: self.ink_canvas.clone(),
            flow_ink: self.flow_ink.clone(),
            flow_paint: self.flow_paint.clone(),
            canvas: self.canvas.clone(),
            dry_canvas: self.dry_canvas.clone(),
            dry_substrate: self.dry_substrate.clone(),
            reference_layer: self.reference_layer.clone(),
            sketch_canvas: self.sketch_canvas.clone(),
            state: self.state.clone(),
            device: self.device.clone(),
            history: Default::default(),
            uniforms: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Paint operations"),
                size: self.uniforms.size(),
                usage: self.uniforms.usage(),
                mapped_at_creation: false,
            }),
            stride: self.stride,
            bindings: self.bindings.clone(),
            gather: self.gather.clone(),
            apply: self.apply.clone(),
            display: self.display.clone(),
            choose_slots: self.choose_slots.clone(),
            service: self.service.clone(),
            preview: self.preview.clone(),
            output: self.output.clone(),
            display_atlas: None,
            lighting: self.lighting,
            neural_gloss: false,
            reflection_only: false,
            canvas_tilt: self.canvas_tilt,
            layers: self.layers,
            tile: self.tile,
            smooth_height: self.smooth_height,
            gl_normals: self.gl_normals,
            rack_sheen: self.rack_sheen.clone(),
        };
        // Replaces every canvas buffer that is still shared.
        sibling.allocate(dims);
        sibling
    }

    fn allocate(&mut self, dims: CanvasDims) {
        use wgpu::{BufferUsages as BufferUsage, TextureUsages as TextureUsage};
        let buffer = |label, size, usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let copies = BufferUsage::COPY_SRC | BufferUsage::COPY_DST;
        let ink_step = buffer("Ink flow scratch", dims.ink_bytes(), BufferUsage::STORAGE);
        let ink_canvas = buffer(
            "Ink canvas",
            dims.ink_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let canvas = buffer(
            "Pigment canvas",
            dims.paint_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let dry_canvas = buffer(
            "Dry canvas",
            dims.dry_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let dry_substrate = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Dry substrate"),
                contents: &vec![0xFFu8; dims.substrate_bytes() as usize],
                usage: copies | BufferUsage::STORAGE,
            });
        let reference_layer = buffer(
            "Reference layer",
            dims.ref_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let sketch_canvas = buffer(
            "Sketch canvas",
            dims.sketch_bytes(),
            copies | BufferUsage::STORAGE,
        );
        let paint_step = buffer(
            "Paint gravity scratch",
            dims.dry_bytes(),
            BufferUsage::STORAGE,
        );
        let mut init_state = vec![0u8; BRUSH_BYTES as usize];
        init_state[STATE_DIMS_OFFSET..STATE_DIMS_OFFSET + 12].copy_from_slice(
            bytemuck::cast_slice(&[dims.width, dims.height, dims.atlas_width()]),
        );
        let state = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Brush loads and transfer"),
                contents: &init_state,
                usage: copies | BufferUsage::STORAGE,
            });
        let output = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sRGB canvas"),
            size: wgpu::Extent3d {
                width: dims.atlas_width(),
                height: dims.atlas_height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: TextureUsage::STORAGE_BINDING | TextureUsage::COPY_SRC,
            view_formats: &[],
        });
        self.dims = dims;
        self.canvas = canvas;
        self.dry_canvas = dry_canvas;
        self.dry_substrate = dry_substrate;
        self.reference_layer = reference_layer;
        self.sketch_canvas = sketch_canvas;
        self.ink_canvas = ink_canvas;
        self.state = state;
        self.output = output;
        self.bindings = self.bind(&ink_step, &paint_step);
        self.display_atlas = None;
        self.ink = None;
        self.history.clear();
        self.touched = None;
        self.layers.has_reference = false;
    }

    /// Lets the shaders use the current canvas buffers.
    fn bind(&self, ink_step: &wgpu::Buffer, paint_step: &wgpu::Buffer) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Paint resources"),
            layout: &self.bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.state.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniforms,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<Dab>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &self.output.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.bands.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: ink_step.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: self.ink_canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: self.dry_canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: self.dry_substrate.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: self.reference_layer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: self.sketch_canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: paint_step.as_entire_binding(),
                },
            ],
        })
    }

    pub fn clear_undo_history(&mut self) {
        self.history.clear();
    }

    /// A second canvas that shows a stack of plates. It shares the layers that lie over
    /// all of them: ink and reference. The sketch is a copy, because a camera can move it.
    pub fn stack_view(&self) -> Self {
        let mut view = self.sibling();
        view.coats = None;
        view.ink_canvas = self.ink_canvas.clone();
        view.sketch_canvas = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Shown sketch"),
            size: self.dims.sketch_bytes(),
            usage: KEPT,
            mapped_at_creation: false,
        });
        view.reference_layer = self.reference_layer.clone();
        let unused = |size| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Flow scratch"),
                size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let ink_step = unused(self.dims.ink_bytes());
        let paint_step = unused(self.dims.dry_bytes());
        view.bindings = view.bind(&ink_step, &paint_step);
        view
    }

    pub fn sketch(&self) -> &wgpu::Buffer {
        &self.sketch_canvas
    }

    /// Copies the rows of the sketch that `part` touches.
    pub fn copy_sketch(&self, encoder: &mut wgpu::CommandEncoder, from: &Self, part: [u32; 4]) {
        let row = self.dims.sketch_bytes() / u64::from(self.dims.height);
        let (start, size) = (u64::from(part[1]) * row, u64::from(part[3]) * row);
        encoder.copy_buffer_to_buffer(&from.sketch_canvas, start, &self.sketch_canvas, start, size);
    }

    /// Shows paint under the same light and with the same layers as `other`.
    pub fn look_like(&mut self, other: &Self) {
        self.metal_preview = other.metal_preview;
        self.mica_thickness_nm = other.mica_thickness_nm;
        self.export_bits = other.export_bits;
        self.lighting = other.lighting;
        self.neural_gloss = other.neural_gloss;
        self.reflection_only = other.reflection_only;
        self.canvas_tilt = other.canvas_tilt;
        self.layers = other.layers;
        self.tile = other.tile;
        self.smooth_height = other.smooth_height;
        self.gl_normals = other.gl_normals;
    }

    /// The part of the canvas that changed since the last call.
    pub fn take_touched(&mut self) -> Option<[u32; 4]> {
        self.touched.take()
    }

    /// What changed since the last call.
    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
    }

    /// Makes the canvas an ordinary one again.
    pub fn drop_coats(&mut self) {
        self.coats = None;
    }

    pub fn coats(&self) -> Option<&Coats> {
        self.coats.as_ref()
    }

    /// Takes the undo steps away until [`PaintGpu::put_history`].
    pub fn take_history(&mut self) -> UndoHistory {
        UndoHistory(std::mem::take(&mut self.history))
    }

    pub fn put_history(&mut self, history: UndoHistory) {
        self.history = history.0;
    }

    /// The wet paint as it is and as it will be, without copying it.
    pub fn live_film(&self) -> Film {
        Film {
            paint: self.canvas.clone(),
            bounds: self.dims.canvas_bounds(),
            stride: self.dims.atlas_width(),
        }
    }

    /// The dried paint as it is and as it will be, without copying it.
    pub fn live_ground(&self) -> Ground {
        Ground {
            dry_canvas: self.dry_canvas.clone(),
            dry_substrate: self.dry_substrate.clone(),
        }
    }

    fn copied(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Buffer,
        start: u64,
    ) -> wgpu::Buffer {
        let copy = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Kept paint"),
            size: source.size() - start,
            usage: KEPT,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(source, start, &copy, 0, copy.size());
        copy
    }

    pub fn keep_ground(&self, encoder: &mut wgpu::CommandEncoder) -> Ground {
        Ground {
            dry_canvas: self.copied(encoder, &self.dry_canvas, 0),
            dry_substrate: self.copied(encoder, &self.dry_substrate, 0),
        }
    }

    /// Keeps the palette, jars and brushes. `palette` is an earlier copy that still holds.
    pub fn keep_desk(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        palette: Option<wgpu::Buffer>,
    ) -> Desk {
        Desk {
            palette: palette
                .unwrap_or_else(|| self.copied(encoder, &self.canvas, Desk::start(self.dims))),
            state: self.copied(encoder, &self.state, 0),
        }
    }

    /// Brushes without paint, for a [`Desk`].
    pub fn clean_brushes(&self) -> wgpu::Buffer {
        let mut state = vec![0; BRUSH_BYTES as usize];
        state[STATE_DIMS_OFFSET..STATE_DIMS_OFFSET + 12].copy_from_slice(bytemuck::cast_slice(&[
            self.dims.width,
            self.dims.height,
            self.dims.atlas_width(),
        ]));
        kept_buffer(&self.device, "Clean brushes", &state)
    }

    /// Notes that wet paint may now cover `bounds`.
    fn mark_painted(&mut self, bounds: [u32; 4]) {
        let [x, y, width, height] = bounds;
        let (right, bottom) = (
            (x + width).min(self.dims.width),
            (y + height).min(self.dims.height),
        );
        if x >= right || y >= bottom {
            return;
        }
        if let Some(coats) = &mut self.coats {
            let bounds = [x, y, right - x, bottom - y];
            coats.painted = Some(coats.painted.map_or(bounds, |old| union(old, bounds)));
        }
    }

    pub fn display_view(&mut self) -> wgpu::TextureView {
        // An sRGB sampling texture decodes the stored bytes for egui. Some DX12
        // drivers reject reinterpreting the UAV as sRGB, so keep the UAV and SRV separate.
        self.display_atlas
            .get_or_insert_with(|| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Paint atlas display"),
                    size: self.output.size(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            })
            .create_view(&Default::default())
    }

    fn update_display_atlas(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        updates: impl IntoIterator<Item = [u32; 4]>,
    ) {
        let Some(display_atlas) = &self.display_atlas else {
            return;
        };
        for [x, y, width, height] in updates {
            let origin = wgpu::Origin3d { x, y, z: 0 };
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    origin,
                    ..self.output.as_image_copy()
                },
                wgpu::TexelCopyTextureInfo {
                    origin,
                    ..display_atlas.as_image_copy()
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn ink_is_wet(&self) -> bool {
        self.ink.is_some()
    }

    pub fn wet_ink(&self) -> Option<WetInk> {
        self.ink
    }

    /// Keep one copy so appending more events can continue the recorded flow.
    pub fn keep_ink(&self, queue: &wgpu::Queue) -> Option<UnsettledInk> {
        let wet = self.ink?;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let canvas = self.copied(&mut encoder, &self.ink_canvas, 0);
        queue.submit([encoder.finish()]);
        Some(UnsettledInk { wet, canvas })
    }

    pub fn resume_ink(&mut self, queue: &wgpu::Queue, ink: UnsettledInk) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&ink.canvas, 0, &self.ink_canvas, 0, self.dims.ink_bytes());
        queue.submit([encoder.finish()]);
        self.ink = Some(ink.wet);
    }

    #[cfg(test)]
    pub fn undo_payload_bytes(&self) -> u64 {
        undo_bytes(&self.history)
    }

    /// Retain the latest operation even if it alone exceeds the soft budget.
    /// Call only after draining commands so CPU undo marks can be evicted in sync.
    pub fn trim_history(&mut self, budget: u64) -> usize {
        let mut removed = 0;
        while self.history.len() > 1 && undo_bytes(&self.history) > budget {
            self.history.pop_front();
            removed += 1;
        }
        removed
    }

    fn snapshot(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if self.history.len() == self.dims.max_history() {
            self.history.pop_front();
        }
        let state = self.undo_buffer(BRUSH_BYTES);
        encoder.copy_buffer_to_buffer(&self.state, 0, &state, 0, BRUSH_BYTES);
        self.history.push_back(UndoStep {
            ink: self.ink,
            coats: self.coats.clone(),
            state,
            saved: Default::default(),
            bands: Vec::new(),
        });
    }

    fn undo_buffer(&self, size: u64) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Undo data"),
            size,
            usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn undo_surface(&self, layer: UndoLayer) -> (&wgpu::Buffer, u32, u64) {
        let dims = self.dims;
        let width = u64::from(dims.width);
        match layer {
            UndoLayer::Paint => (
                &self.canvas,
                dims.atlas_height(),
                u64::from(dims.atlas_width()) * PIGMENT_BYTES as u64,
            ),
            UndoLayer::Ink => (&self.ink_canvas, dims.height, width * 8),
            UndoLayer::Dry => (&self.dry_canvas, dims.height, width * PIGMENT_BYTES as u64),
            UndoLayer::Substrate => (&self.dry_substrate, dims.height, width * 64),
            UndoLayer::Sketch => (&self.sketch_canvas, dims.height, width * 4),
        }
    }

    fn save_undo_rows(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        layer: UndoLayer,
        y: u32,
        height: u32,
    ) {
        let (_, rows, row_bytes) = self.undo_surface(layer);
        let end = y.saturating_add(height).min(rows);
        if y >= end {
            return;
        }
        let Some(step) = self.history.back_mut() else {
            return;
        };
        let saved = &mut step.saved[layer as usize];
        saved.resize(rows.div_ceil(UNDO_BAND_ROWS) as usize, false);
        let first = (y / UNDO_BAND_ROWS) as usize;
        let last = end.div_ceil(UNDO_BAND_ROWS) as usize;
        let mut runs = Vec::new();
        let mut band = first;
        while band < last {
            if saved[band] {
                band += 1;
                continue;
            }
            let start = band;
            while band < last && !saved[band] {
                saved[band] = true;
                band += 1;
            }
            runs.push((
                start as u32 * UNDO_BAND_ROWS,
                (band as u32 * UNDO_BAND_ROWS).min(rows),
            ));
        }
        for (start, end) in runs {
            let offset = u64::from(start) * row_bytes;
            let data = self.undo_buffer(u64::from(end - start) * row_bytes);
            encoder.copy_buffer_to_buffer(
                self.undo_surface(layer).0,
                offset,
                &data,
                0,
                data.size(),
            );
            self.history.back_mut().unwrap().bands.push(UndoBand {
                layer,
                offset,
                data,
            });
        }
    }

    /// Makes the ground under dried paint white again, without a full-size upload.
    fn clear_substrate(&self, encoder: &mut wgpu::CommandEncoder) {
        const CHUNK: u64 = 1 << 20;
        let white = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("White ground"),
                contents: &[0xFF; CHUNK as usize],
                usage: wgpu::BufferUsages::COPY_SRC,
            });
        let size = self.dims.substrate_bytes();
        for offset in (0..size).step_by(CHUNK as usize) {
            let length = CHUNK.min(size - offset);
            encoder.copy_buffer_to_buffer(&white, 0, &self.dry_substrate, offset, length);
        }
    }

    /// Copies the wet and dry paint of every `step`th canvas row into a new buffer.
    pub fn sample_rows(&self, encoder: &mut wgpu::CommandEncoder, step: u32) -> wgpu::Buffer {
        let rows = self.dims.height.div_ceil(step);
        let layers = [UndoLayer::Paint, UndoLayer::Dry].map(|layer| self.undo_surface(layer));
        let size = layers[1].2;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Canvas rows"),
            size: size * u64::from(rows) * 2,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut target = 0;
        for (source, _, row_bytes) in layers {
            for row in 0..rows {
                let offset = u64::from(row * step) * row_bytes;
                encoder.copy_buffer_to_buffer(source, offset, &buffer, target, size);
                target += size;
            }
        }
        buffer
    }

    fn paste(&mut self, encoder: &mut wgpu::CommandEncoder, patch: &Patch) {
        let layers = [
            (UndoLayer::Paint, &patch.canvas),
            (UndoLayer::Dry, &patch.dry_canvas),
            (UndoLayer::Substrate, &patch.dry_substrate),
        ];
        for (layer, source) in layers {
            self.save_undo_rows(encoder, layer, 0, u32::MAX);
            let target = self.undo_surface(layer).0;
            encoder.copy_buffer_to_buffer(source, 0, target, 0, target.size());
        }
        encoder.copy_buffer_to_buffer(&patch.state, 0, &self.state, 0, BRUSH_BYTES);
        self.coats = patch.coats.clone();
    }

    /// Keeps the wet paint on a part of the canvas for [`Command::LayFilm`].
    pub fn film(&self, encoder: &mut wgpu::CommandEncoder, bounds: [u32; 4]) -> Film {
        let [left, top, width, height] = bounds;
        assert!(left + width <= self.dims.width && top + height <= self.dims.height);
        let row = u64::from(width) * PIGMENT_BYTES as u64;
        let paint = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Paint film"),
            size: row * u64::from(height),
            usage: KEPT,
            mapped_at_creation: false,
        });
        for y in 0..height {
            let from = u64::from(top + y) * u64::from(self.dims.atlas_width()) + u64::from(left);
            let from = from * PIGMENT_BYTES as u64;
            encoder.copy_buffer_to_buffer(&self.canvas, from, &paint, u64::from(y) * row, row);
        }
        Film {
            paint,
            bounds,
            stride: width,
        }
    }

    fn lay_ground(&self, encoder: &mut wgpu::CommandEncoder, ground: &Ground, part: [u32; 4]) {
        let [left, top, width, height] = part;
        for (from, to) in [
            (&ground.dry_canvas, &self.dry_canvas),
            (&ground.dry_substrate, &self.dry_substrate),
        ] {
            // Both hold 64 bytes for every pixel.
            for y in top..top + height {
                let start = u64::from(y) * u64::from(self.dims.width) + u64::from(left);
                let start = start * PIGMENT_BYTES as u64;
                encoder.copy_buffer_to_buffer(from, start, to, start, u64::from(width) * 64);
            }
        }
    }

    fn lay(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        film: &Film,
        offset: [i32; 2],
        part: [u32; 4],
    ) {
        let [left, top, width, height] = film.bounds.map(i64::from);
        let [x, y] = [left + i64::from(offset[0]), top + i64::from(offset[1])];
        let [part_left, part_top, part_width, part_height] = part.map(i64::from);
        let columns = (part_left - x).max(0)..width.min(part_left + part_width - x);
        let rows = (part_top - y).max(0)..height.min(part_top + part_height - y);
        if columns.is_empty() || rows.is_empty() {
            return;
        }
        let first = (y + rows.start) as u32;
        self.mark_painted([
            (x + columns.start) as u32,
            first,
            (columns.end - columns.start) as u32,
            (rows.end - rows.start) as u32,
        ]);
        self.save_undo_rows(
            encoder,
            UndoLayer::Paint,
            first,
            (rows.end - rows.start) as u32,
        );
        let atlas_width = i64::from(self.dims.atlas_width());
        let bytes = |pixels: i64| pixels as u64 * PIGMENT_BYTES as u64;
        for row in rows {
            encoder.copy_buffer_to_buffer(
                &film.paint,
                bytes(row * i64::from(film.stride) + columns.start),
                &self.canvas,
                bytes((y + row) * atlas_width + x + columns.start),
                bytes(columns.end - columns.start),
            );
        }
    }

    fn save_dab_undo(&mut self, encoder: &mut wgpu::CommandEncoder, dab: &Dab) {
        use UndoLayer::*;
        let layers: &[UndoLayer] = match dab.mode[0] {
            0 if self.may_have_flakes => &[Paint, Substrate],
            0 | 2 | 3 | 7 | 13 | 18 | 20 => &[Paint],
            4 => &[Paint, Ink, Dry, Substrate],
            9 | 10 => &[Ink],
            14 => &[Paint, Dry, Substrate],
            15 | 16 => &[Sketch],
            _ => &[],
        };
        let [_, y, width, height] = dab.bounds;
        if width == 0 || height == 0 {
            return;
        }
        for &layer in layers {
            if dab.mode[3] != 0 && matches!(dab.mode[0], 0 | 9 | 15 | 18) {
                let rows = self.dims.height;
                let start = y % rows;
                let count = height.min(rows);
                self.save_undo_rows(encoder, layer, start, count.min(rows - start));
                self.save_undo_rows(encoder, layer, 0, count.saturating_sub(rows - start));
            } else {
                self.save_undo_rows(encoder, layer, y, height);
            }
        }
    }

    fn stamp_state_dims(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        let staging = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("State dims staging"),
            contents: bytemuck::cast_slice(&[
                self.dims.width,
                self.dims.height,
                self.dims.atlas_width(),
            ]),
            usage: wgpu::BufferUsages::COPY_SRC,
        });
        encoder.copy_buffer_to_buffer(&staging, 0, &self.state, STATE_DIMS_OFFSET as u64, 12);
    }

    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        commands: &[Command],
    ) {
        self.encode_step(device, queue, encoder, commands, None);
    }

    fn encode_step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        commands: &[Command],
        pending: Option<&mut PendingDisplay>,
    ) {
        assert!(commands.len() <= MAX_COMMANDS);
        let mut upload = Vec::new();
        let mut preview_needed = false;
        let mut rag_wiped = false;
        let mut placement = false;
        let mut dirty = [None; 3];
        for command in commands {
            let dab = match *command {
                Command::Snapshot => {
                    self.snapshot(encoder);
                    continue;
                }
                Command::LogBrushLoads(ref log, index) => {
                    self.copy_brush_loads(encoder, log, index);
                    continue;
                }
                Command::Paste(ref patch) => {
                    self.paste(encoder, patch);
                    preview_needed = true;
                    dirty = [
                        Some(self.dims.canvas_bounds()),
                        Some(self.dims.palette_bounds()),
                        Some([
                            544,
                            self.dims.height,
                            crate::workbench::CUSTOM_JAR_COUNT as u32 + 8,
                            1,
                        ]),
                    ];
                    continue;
                }
                Command::LayFilm(ref film, offset, part) => {
                    self.lay(encoder, film, offset, part);
                    dirty[0] = Some(dirty[0].map_or(part, |old| union(old, part)));
                    continue;
                }
                Command::LayGround(ref ground, part) => {
                    self.lay_ground(encoder, ground, part);
                    dirty[0] = Some(dirty[0].map_or(part, |old| union(old, part)));
                    continue;
                }
                Command::LayThrough(ref lens, ref sheet, place, part) => {
                    let onto = Onto {
                        dims: self.dims,
                        canvas: &self.canvas,
                        dry_canvas: &self.dry_canvas,
                        dry_substrate: &self.dry_substrate,
                        sketch: &self.sketch_canvas,
                    };
                    lens.lay(encoder, sheet, place, part, &onto);
                    dirty[0] = Some(dirty[0].map_or(part, |old| union(old, part)));
                    continue;
                }
                Command::ClearPart(part) => {
                    let mut dab = Dab::operation(part, 4);
                    dab.mode[2] = 1;
                    dab
                }
                Command::DryPart(part) => Dab::operation(part, 14),
                Command::LoadDesk(ref desk) => {
                    let start = Desk::start(self.dims);
                    let size = desk.palette.size();
                    encoder.copy_buffer_to_buffer(&desk.palette, 0, &self.canvas, start, size);
                    encoder.copy_buffer_to_buffer(&desk.state, 0, &self.state, 0, BRUSH_BYTES);
                    preview_needed = true;
                    dirty[1] = Some(self.dims.palette_bounds());
                    dirty[2] = Some([
                        544,
                        self.dims.height,
                        crate::workbench::CUSTOM_JAR_COUNT as u32 + 8,
                        1,
                    ]);
                    continue;
                }
                Command::SetCoats(ref coats) => {
                    self.coats = coats.clone();
                    continue;
                }
                Command::Initialize => {
                    self.save_undo_rows(encoder, UndoLayer::Paint, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Ink, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Dry, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Substrate, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Sketch, 0, u32::MAX);
                    self.ink = None;
                    self.coats = self.coats.as_ref().map(|_| Coats::default());
                    encoder.clear_buffer(&self.canvas, 0, None);
                    encoder.clear_buffer(&self.dry_canvas, 0, None);
                    self.clear_substrate(encoder);
                    encoder.clear_buffer(&self.state, 0, None);
                    self.stamp_state_dims(device, encoder);
                    encoder.clear_buffer(&self.ink_canvas, 0, None);
                    encoder.clear_buffer(&self.sketch_canvas, 0, None);
                    preview_needed = true;
                    Dab::operation([0, 0, self.dims.atlas_width(), self.dims.atlas_height()], 1)
                }
                Command::Clear(surface) => {
                    if surface == Surface::Canvas && self.coats.is_some() {
                        self.coats = Some(Coats::default());
                        let mut dab = Dab::operation(self.dims.canvas_bounds(), 4);
                        dab.mode[2] = 1;
                        dab
                    } else {
                        if surface == Surface::Canvas {
                            self.save_undo_rows(encoder, UndoLayer::Ink, 0, u32::MAX);
                            self.ink = None;
                            self.coats = self.coats.as_ref().map(|_| Coats::default());
                            encoder.clear_buffer(&self.ink_canvas, 0, None);
                        }
                        let bounds = match surface {
                            Surface::Canvas => self.dims.canvas_bounds(),
                            Surface::Palette => self.dims.palette_bounds(),
                        };
                        Dab::operation(bounds, 4)
                    }
                }
                Command::DryCanvas => {
                    preview_needed = true;
                    if let Some(part) = self.coats.as_mut().and_then(|coats| coats.painted.take()) {
                        let film = std::sync::Arc::new(self.film(encoder, part));
                        self.coats.as_mut().expect("checked above").dried.push(film);
                    }
                    Dab::operation(self.dims.canvas_bounds(), 14)
                }
                Command::ImportReference(ref words) => {
                    let staging = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Reference layer staging"),
                        contents: bytemuck::cast_slice(words),
                        usage: wgpu::BufferUsages::COPY_SRC,
                    });
                    encoder.copy_buffer_to_buffer(
                        &staging,
                        0,
                        &self.reference_layer,
                        0,
                        self.dims.ref_bytes(),
                    );
                    self.layers.has_reference = true;
                    dirty[0] = Some(self.dims.canvas_bounds());
                    continue;
                }
                Command::ClearSketch => {
                    self.save_undo_rows(encoder, UndoLayer::Sketch, 0, u32::MAX);
                    encoder.clear_buffer(&self.sketch_canvas, 0, None);
                    dirty[0] = Some(self.dims.canvas_bounds());
                    continue;
                }
                Command::ClearReference => {
                    encoder.clear_buffer(&self.reference_layer, 0, None);
                    self.layers.has_reference = false;
                    dirty[0] = Some(self.dims.canvas_bounds());
                    continue;
                }
                Command::LoadProject(ref bytes) => {
                    self.may_have_flakes = true;
                    self.save_undo_rows(encoder, UndoLayer::Paint, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Ink, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Dry, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Substrate, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Sketch, 0, u32::MAX);
                    self.ink = None;
                    // A valid painting can exceed the size limit for a single buffer.
                    let mut rest = &bytes[..];
                    for (target, size, shared) in self.project_layers() {
                        let (layer, after) = rest.split_at(size as usize);
                        rest = after;
                        if !(shared && self.coats.is_some()) {
                            let staging =
                                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                    label: Some("Project layer staging"),
                                    contents: layer,
                                    usage: wgpu::BufferUsages::COPY_SRC,
                                });
                            encoder.copy_buffer_to_buffer(&staging, 0, target, 0, size);
                        }
                    }
                    self.stamp_state_dims(device, encoder);
                    preview_needed = true;
                    dirty = [
                        Some(self.dims.canvas_bounds()),
                        Some(self.dims.palette_bounds()),
                        Some([
                            544,
                            self.dims.height,
                            crate::workbench::CUSTOM_JAR_COUNT as u32 + 8,
                            1,
                        ]),
                    ];
                    continue;
                }
                Command::ImportUnderlayer(ref words) => {
                    self.save_undo_rows(encoder, UndoLayer::Paint, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Ink, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Dry, 0, u32::MAX);
                    self.save_undo_rows(encoder, UndoLayer::Substrate, 0, u32::MAX);
                    self.ink = None;
                    encoder.clear_buffer(
                        &self.canvas,
                        0,
                        Some(
                            u64::from(self.dims.atlas_width())
                                * u64::from(self.dims.height)
                                * PIGMENT_BYTES as u64,
                        ),
                    );
                    encoder.clear_buffer(&self.dry_canvas, 0, None);
                    encoder.clear_buffer(&self.ink_canvas, 0, None);
                    let staging = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Underlayer staging"),
                        contents: bytemuck::cast_slice(words),
                        usage: wgpu::BufferUsages::COPY_SRC,
                    });
                    encoder.copy_buffer_to_buffer(
                        &staging,
                        0,
                        &self.dry_substrate,
                        0,
                        self.dims.substrate_bytes(),
                    );
                    dirty[0] = Some(self.dims.canvas_bounds());
                    continue;
                }
                Command::AdvanceInk => {
                    let Some(mut ink) = self.ink else { continue };
                    let [_, y, _, height] = ink.bounds;
                    ink.bounds[3] = (height + 1).min(self.dims.height - y);
                    let dab = Dab::operation(ink.bounds, 10);
                    ink.remaining -= 1;
                    self.ink = (ink.remaining > 0).then_some(ink);
                    dab
                }
                Command::AdvanceGravity {
                    strength,
                    viscosity,
                    angle_deg,
                } => {
                    let rad = angle_deg.to_radians();
                    self.mark_painted(self.dims.canvas_bounds());
                    let mut dab = Dab::operation(self.dims.canvas_bounds(), 18);
                    dab.axis = [rad.cos(), rad.sin(), 0.0, 0.0];
                    dab.brush = [
                        strength.clamp(0.0, 1.0),
                        viscosity.clamp(0.0, 1.0),
                        0.0,
                        0.0,
                    ];
                    dab
                }
                Command::Undo => {
                    let Some(step) = self.history.pop_back() else {
                        continue;
                    };
                    self.ink = step.ink;
                    self.coats = step.coats;
                    encoder.copy_buffer_to_buffer(&step.state, 0, &self.state, 0, BRUSH_BYTES);
                    let dims = self.dims;
                    for band in step.bands {
                        let (surface, _, row_bytes) = self.undo_surface(band.layer);
                        let size = band.data.size();
                        encoder.copy_buffer_to_buffer(&band.data, 0, surface, band.offset, size);
                        let start = (band.offset / row_bytes) as u32;
                        let end = start + (size / row_bytes) as u32;
                        let canvas_end = end.min(dims.height);
                        if start < canvas_end {
                            let bounds = if self.tile && (start == 0 || canvas_end == dims.height) {
                                dims.canvas_bounds()
                            } else {
                                [0, start, dims.width, canvas_end - start]
                            };
                            dirty[0] = Some(dirty[0].map_or(bounds, |old| union(old, bounds)));
                        }
                        if end > dims.height {
                            let start = start.max(dims.height);
                            let bounds = [0, start, PALETTE_WIDTH, end - start];
                            dirty[1] = Some(dirty[1].map_or(bounds, |old| union(old, bounds)));
                            if start == dims.height {
                                dirty[2] = Some([
                                    544,
                                    start,
                                    crate::workbench::CUSTOM_JAR_COUNT as u32 + 8,
                                    1,
                                ]);
                            }
                        }
                    }
                    preview_needed = true;
                    continue;
                }
                Command::Dab(mut dab) => {
                    if dab.bounds[1] < self.dims.height && dab.mode[3] == 0 {
                        let x0 = dab.bounds[0].min(self.dims.width);
                        let y0 = dab.bounds[1].min(self.dims.height);
                        let x1 = (dab.bounds[0] + dab.bounds[2]).min(self.dims.width);
                        let y1 = (dab.bounds[1] + dab.bounds[3]).min(self.dims.height);
                        dab.bounds = [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)];
                    }
                    if dab.mode[0] == 9 {
                        if dab.brush[3] > 0.56 && dab.bounds[2] > 0 && dab.bounds[3] > 0 {
                            let bounds = self
                                .ink
                                .map_or(dab.bounds, |ink| union(ink.bounds, dab.bounds));
                            self.ink = Some(WetInk {
                                bounds,
                                remaining: 100,
                            });
                        }
                    } else {
                        preview_needed = true;
                    }
                    if matches!(dab.mode[0], 0 | 18 | 20) && dab.bounds[1] < self.dims.height {
                        self.mark_painted(if dab.mode[3] != 0 {
                            self.dims.canvas_bounds()
                        } else {
                            dab.bounds
                        });
                    }
                    dab
                }
                Command::CheckTubes(tubes) => {
                    placement = true;
                    let mut dab = Dab::operation([0; 4], 8);
                    dab.tubes = tubes;
                    dab
                }
                Command::Tubes => Dab::operation([0, self.dims.height, PALETTE_WIDTH, 64], 2),
                Command::SeedBenchmark => Dab::operation(self.dims.canvas_bounds(), 7),
                Command::AutoFlow(brush, enabled) => {
                    preview_needed = true;
                    let mut dab = Dab::operation([0; 4], 19);
                    dab.mode[1] = brush.load_start();
                    dab.mode[2] = u32::from(enabled);
                    dab
                }
                Command::Service(brush, ref action)
                | Command::ServiceMaterial(brush, ref action, _) => {
                    preview_needed = true;
                    let mut dab = Dab::operation([0; 4], 5);
                    dab.mode[1] = brush.load_start();
                    if let Command::ServiceMaterial(_, _, material) = command {
                        dab.sweep = [material[0], material[1], 1.0, 0.0];
                    }
                    match *action {
                        BrushService::Load(tube) => {
                            dab.mode[2] = tube as u32;
                            dab.brush[3] = 1150.;
                        }
                        BrushService::DipMetal(metal, lane) => {
                            self.may_have_flakes = true;
                            dab.mode[3] = lane.map_or(0, BrushLane::selector);
                            dab.brush[3] = 46000.;
                            dab.sweep[3] = match metal {
                                Metal::Gold => 1.,
                                Metal::Silver => 2.,
                                Metal::PearlGold => 3.,
                                Metal::InterferenceViolet => 4.,
                                Metal::PeacockTeal => 5.,
                            };
                        }
                        BrushService::Dip(tube) => {
                            dab.mode[2] = tube as u32;
                            dab.brush[3] = 46000.;
                        }
                        BrushService::DipCustom(slot) => {
                            dab.mode[0] = 11;
                            dab.mode[2] = slot as u32;
                            dab.brush[3] = 46000.;
                        }
                        BrushService::DipRack(slot) => {
                            dab.mode[0] = 12;
                            dab.mode[2] = slot as u32;
                            dab.brush[3] = 46000.;
                        }
                        BrushService::DipRackLane(slot, lane)
                        | BrushService::DipCustomLane(slot, lane) => {
                            dab.mode[0] = if matches!(action, BrushService::DipRackLane(..)) {
                                12
                            } else {
                                11
                            };
                            dab.mode[2] = slot as u32;
                            dab.mode[3] = lane.selector();
                            dab.brush[3] = 46000.;
                        }
                        BrushService::CleanLane(lane) => {
                            dab.mode[0] = 6;
                            dab.mode[3] = lane.selector();
                        }
                        BrushService::Wipe(fraction) | BrushService::RagWipe(fraction) => {
                            dab.mode[0] = 6;
                            dab.brush[3] = fraction;
                            if matches!(action, BrushService::RagWipe(_)) {
                                dab.mode[2] = 1;
                                rag_wiped = true;
                            }
                        }
                    }
                    dab
                }
                Command::SaveSwatch(slot, surface, [x, y]) => {
                    let mut dab = Dab::operation(self.dims.swatch_bounds(slot), 3);
                    [dab.mode[2], dab.mode[3]] = self.sampled_pixel(surface, [x, y]);
                    dab
                }
                Command::RemoveSwatch(slot) => Dab::operation(self.dims.swatch_bounds(slot), 4),
                Command::EquipRack(slot, recipe) | Command::EquipRackMaterial(slot, recipe, _) => {
                    let mut dab = Dab::operation(self.dims.rack_bounds(slot), 13);
                    dab.brush = [
                        recipe[0] * 45.0,
                        recipe[1] * 45.0,
                        recipe[2] * 45.0,
                        recipe[3] * 45.0,
                    ];
                    let profile = match command {
                        Command::EquipRackMaterial(_, _, material) => *material,
                        _ => self.rack_sheen.get(slot).copied().unwrap_or([0.42, 0.53]),
                    };
                    dab.sweep = [profile[0], profile[1], 0.0, 0.0];
                    dab.axis = [
                        recipe[4] * 45.0,
                        recipe[5] * 45.0,
                        recipe[6] * 45.0,
                        recipe[7] * 45.0,
                    ];
                    dab
                }
            };
            self.save_dab_undo(encoder, &dab);
            let offset = self.upload(&mut upload, &dab);
            match dab.mode[0] {
                0 => {
                    self.dispatch(
                        encoder,
                        &self.gather,
                        offset,
                        [
                            if matches!(dab.mode[2], 0 | 5 | 6) {
                                1
                            } else {
                                3
                            },
                            1,
                        ],
                    );
                }
                8 => self.dispatch(encoder, &self.choose_slots, offset, [1, 1]),
                10 => self.dispatch(
                    encoder,
                    &self.flow_ink,
                    offset,
                    [dab.bounds[2].div_ceil(8), dab.bounds[3].div_ceil(8)],
                ),
                18 => self.dispatch(
                    encoder,
                    &self.flow_paint,
                    offset,
                    [dab.bounds[2].div_ceil(8), dab.bounds[3].div_ceil(8)],
                ),
                5 | 6 | 11 | 12 | 19 => {
                    self.dispatch(encoder, &self.service, offset, [1, 1]);
                    continue;
                }
                _ => {}
            }
            if dab.bounds[2] != 0 && dab.bounds[3] != 0 {
                if dab.mode[0] != 1 {
                    self.dispatch(
                        encoder,
                        &self.apply,
                        offset,
                        [dab.bounds[2].div_ceil(8), dab.bounds[3].div_ceil(8)],
                    );
                }
                if dab.mode[0] == 1 {
                    dirty = [
                        Some(self.dims.canvas_bounds()),
                        Some(self.dims.palette_bounds()),
                        Some([
                            544,
                            self.dims.height,
                            crate::workbench::CUSTOM_JAR_COUNT as u32 + 8,
                            1,
                        ]),
                    ];
                } else {
                    let region = if dab.bounds[1] < self.dims.height {
                        0
                    } else if dab.bounds[0] < PALETTE_WIDTH {
                        1
                    } else {
                        2
                    };
                    let bounds = if region == 0
                        && dab.mode[3] != 0
                        && (dab.bounds[0] + dab.bounds[2] > self.dims.width
                            || dab.bounds[1] + dab.bounds[3] > self.dims.height)
                    {
                        self.dims.canvas_bounds()
                    } else {
                        dab.bounds
                    };
                    dirty[region] =
                        Some(dirty[region].map_or(bounds, |existing| union(existing, bounds)));
                }
            }
        }
        self.changes.canvas |= dirty[0].is_some();
        self.changes.palette |= dirty[1].is_some() || dirty[2].is_some();
        if let Some(pending) = pending {
            if let Some(rect) = dirty[0].take() {
                pending.bounds = Some(pending.bounds.map_or(rect, |old| union(old, rect)));
            }
        }
        self.shade(encoder, &mut upload, &mut dirty);
        if preview_needed || placement {
            let dab = Dab::operation([0; 4], if placement { 2 } else { 1 });
            let offset = self.upload(&mut upload, &dab);
            self.dispatch(encoder, &self.preview, offset, [1, 1]);
        }
        self.update_display_atlas(
            encoder,
            dirty
                .into_iter()
                .flatten()
                .chain((preview_needed || placement).then_some([512, self.dims.height, 26, 1]))
                .chain((preview_needed || placement).then_some(self.dims.flat_load_meters()))
                .chain(rag_wiped.then_some(self.dims.rag_stain())),
        );
        if !upload.is_empty() {
            queue.write_buffer(&self.uniforms, 0, &upload);
        }
    }

    fn shade(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        upload: &mut Vec<u8>,
        dirty: &mut [Option<[u32; 4]>],
    ) {
        for bounds in dirty.iter_mut().flatten() {
            let is_canvas = bounds[1] < self.dims.height;
            let display_bounds = if is_canvas {
                let x0 = bounds[0].saturating_sub(1);
                let y0 = bounds[1].saturating_sub(1);
                let x1 = (bounds[0] + bounds[2] + 1).min(self.dims.width);
                let y1 = (bounds[1] + bounds[3] + 1).min(self.dims.height);
                [x0, y0, x1 - x0, y1 - y0]
            } else {
                *bounds
            };
            *bounds = display_bounds;
            if is_canvas {
                self.touched = Some(
                    self.touched
                        .map_or(display_bounds, |old| union(old, display_bounds)),
                );
            }
            let mut dab = Dab::operation(display_bounds, 1);
            self.configure_display_dab(&mut dab, is_canvas, 0);
            let offset = self.upload(upload, &dab);
            self.dispatch(
                encoder,
                &self.display,
                offset,
                [display_bounds[2].div_ceil(8), display_bounds[3].div_ceil(8)],
            );
        }
    }

    pub(crate) fn paint_deferred(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        commands: &[Command],
        pending: &mut PendingDisplay,
    ) {
        for step in commands.chunks(STEP_COMMANDS) {
            let mut encoder = device.create_command_encoder(&Default::default());
            self.encode_step(device, queue, &mut encoder, step, Some(pending));
            let submitted = queue.submit([encoder.finish()]);
            if let Some(previous) = pending.before.replace(submitted) {
                let _ = device.poll(wgpu::Maintain::WaitForSubmissionIndex(previous));
            }
        }
    }

    pub(crate) fn finish_display(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pending: PendingDisplay,
    ) {
        if let Some(rect) = pending.bounds {
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut upload = Vec::new();
            let mut dirty = [Some(rect)];
            self.shade(&mut encoder, &mut upload, &mut dirty);
            self.update_display_atlas(&mut encoder, dirty.into_iter().flatten());
            queue.write_buffer(&self.uniforms, 0, &upload);
            queue.submit([encoder.finish()]);
        }
        let _ = device.poll(wgpu::Maintain::Wait);
    }

    /// Paints any number of commands and waits for them.
    ///
    /// The driver takes about a megabyte to record a command. wgpu keeps that memory for the
    /// next recording and never gives it back, so what counts is how much is recorded or
    /// waiting at any one time. Two small steps keep the graphics card busy.
    pub fn paint_all(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, commands: &[Command]) {
        let mut before = None;
        for step in commands.chunks(STEP_COMMANDS) {
            let mut encoder = device.create_command_encoder(&Default::default());
            self.encode(device, queue, &mut encoder, step);
            let submitted = queue.submit([encoder.finish()]);
            if let Some(before) = before.replace(submitted) {
                let _ = device.poll(wgpu::Maintain::WaitForSubmissionIndex(before));
            }
        }
        let _ = device.poll(wgpu::Maintain::Wait);
    }

    /// Lets wet ink run until it is dry.
    pub fn settle_ink(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        while self.ink_is_wet() {
            self.paint_all(device, queue, &vec![Command::AdvanceInk; STEP_COMMANDS]);
        }
    }

    fn upload(&self, upload: &mut Vec<u8>, dab: &Dab) -> u32 {
        let offset = upload.len();
        upload.extend_from_slice(bytemuck::bytes_of(dab));
        upload.resize(offset + self.stride, 0);
        offset as u32
    }

    fn dispatch(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        offset: u32,
        groups: [u32; 2],
    ) {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.bindings, &[offset]);
        pass.dispatch_workgroups(groups[0], groups[1], 1);
    }

    /// Where a sample on the canvas or the palette lies in the atlas.
    fn sampled_pixel(&self, surface: Surface, [x, y]: [u32; 2]) -> [u32; 2] {
        match surface {
            Surface::Canvas => [x.min(self.dims.width - 1), y.min(self.dims.height - 1)],
            // The palette can be wider than the canvas.
            Surface::Palette => [
                x.min(PALETTE_WIDTH - 1),
                self.dims.height + y.min(PALETTE_HEIGHT - 1),
            ],
        }
    }

    /// Copies the paint that `Command::SaveSwatch` would put in a jar, for `holds_paint`.
    pub fn swatch_readback(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        surface: Surface,
        point: [u32; 2],
    ) -> wgpu::Buffer {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Jar sample"),
            size: 64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let [x, y] = self.sampled_pixel(surface, point);
        let at = |width: u32| u64::from(y * width + x) * PIGMENT_BYTES as u64;
        encoder.copy_buffer_to_buffer(&self.canvas, at(self.dims.atlas_width()), &buffer, 0, 32);
        // Only the canvas has dried paint.
        if surface == Surface::Canvas {
            encoder.copy_buffer_to_buffer(&self.dry_canvas, at(self.dims.width), &buffer, 32, 32);
        }
        buffer
    }

    pub fn placement_readback(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Palette placement result"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d {
                    x: 528,
                    y: self.dims.height,
                    z: 0,
                },
                ..self.output.as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: None,
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        buffer
    }
    pub fn readback(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        self.readback_region(device, encoder, 0, 0, self.dims)
    }

    pub(crate) fn readback_region(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        x: u32,
        y: u32,
        dims: CanvasDims,
    ) -> wgpu::Buffer {
        Self::read_texture(device, encoder, &self.output, [x, y], dims)
    }

    /// Copies a part of the shown picture to the whole of `to`.
    pub fn copy_picture(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        [x, y]: [u32; 2],
        to: &wgpu::Texture,
    ) {
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..self.output.as_image_copy()
            },
            to.as_image_copy(),
            to.size(),
        );
    }

    /// Copies a part of a picture for [`PaintGpu::map_bytes_async`] or [`PaintGpu::read_picture`].
    pub fn read_texture(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        [x, y]: [u32; 2],
        dims: CanvasDims,
    ) -> wgpu::Buffer {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PNG readback"),
            size: dims.readback_bytes(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..texture.as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(dims.readback_padded_row()),
                    rows_per_image: Some(dims.height),
                },
            },
            wgpu::Extent3d {
                width: dims.width,
                height: dims.height,
                depth_or_array_layers: 1,
            },
        );
        buffer
    }

    fn configure_display_dab(&self, dab: &mut Dab, is_canvas: bool, export_mode: u32) {
        if !is_canvas {
            return;
        }
        let basis = canvas_tilt_basis(self.canvas_tilt);
        dab.tubes = [
            basis[0][0].to_bits(),
            basis[1][0].to_bits(),
            basis[2][0].to_bits(),
            if export_mode == 0 {
                let thick = (((self.mica_thickness_nm - 70.0) / 150.0).clamp(0.0, 1.0) * 255.0)
                    .round() as u32;
                (self.metal_preview as u32) | (thick << 8)
            } else {
                0
            },
        ];
        let mut light_dir = self.lighting.light_direction();
        if self.canvas_tilt != egui::Vec2::ZERO {
            let basis = canvas_tilt_basis(self.canvas_tilt);
            light_dir = basis.map(|axis| {
                axis[0] * light_dir[0] + axis[1] * light_dir[1] + axis[2] * light_dir[2]
            });
            let view = basis.map(|axis| axis[2]);
            dab.sweep = [view[0], view[1], view[2], 1.0];
        }
        dab.mode[1] = u32::from(self.lighting.enabled);
        dab.mode[2] = export_mode;
        dab.mode[3] = u32::from(self.tile)
            | (u32::from(!self.layers.paint_visible) << 1)
            | (u32::from(export_mode != 0 && self.smooth_height) << 2)
            | (u32::from(export_mode == 3 && self.gl_normals) << 3)
            | (u32::from(self.neural_gloss) << 4)
            | (u32::from(self.reflection_only && export_mode == 0) << 5);
        let sketch_alpha = if self.layers.sketch_visible {
            self.layers.sketch_opacity
        } else {
            0.0
        };
        let ref_alpha = if self.layers.reference_visible && self.layers.has_reference {
            self.layers.reference_opacity
        } else {
            0.0
        };
        dab.brush = [
            self.lighting.impasto_depth,
            self.lighting.canvas_weave,
            self.lighting.specular_sheen,
            sketch_alpha,
        ];
        dab.axis = [light_dir[0], light_dir[1], light_dir[2], ref_alpha];
    }

    /// Display-pass inputs for exporting `kind` with the session's current settings.
    fn export_dab(&self, kind: ExportKind) -> Dab {
        let mut dab = Dab::operation(self.dims.canvas_bounds(), 1);
        self.configure_display_dab(&mut dab, true, kind.shader_mode());
        if kind == ExportKind::Albedo {
            // Surface color only: no relief shading, reflections or reference image.
            dab.mode[1] = 0;
            dab.axis[3] = 0.0;
        }
        dab
    }

    pub fn readback_kind(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        kind: ExportKind,
    ) -> wgpu::Buffer {
        if kind == ExportKind::Color {
            return self.readback(device, encoder);
        }
        let export_dab = self.export_dab(kind);
        self.readback_dab(device, queue, encoder, export_dab)
    }
    pub(crate) fn readback_film(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        transparent: bool,
        key: Option<(f32, f32, [f32; 2])>,
    ) -> wgpu::Buffer {
        if key.is_none() && !transparent {
            return self.readback(device, encoder);
        }
        let saved = (self.lighting, self.canvas_tilt);
        if let Some((angle, elevation, tilt)) = key {
            self.lighting.enabled = true;
            self.lighting.light_angle_deg = angle;
            self.lighting.light_elevation_deg = elevation;
            self.canvas_tilt = egui::vec2(tilt[0], tilt[1]);
        }
        let dab = self.export_dab(if transparent {
            ExportKind::Transparent
        } else {
            ExportKind::Color
        });
        (self.lighting, self.canvas_tilt) = saved;
        self.readback_dab(device, queue, encoder, dab)
    }
    fn readback_dab(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        export_dab: Dab,
    ) -> wgpu::Buffer {
        let restore_dab = self.export_dab(ExportKind::Color);
        let offset0 = (self.stride * MAX_COMMANDS) as u64;
        let offset1 = (self.stride * (MAX_COMMANDS + 1)) as u64;
        queue.write_buffer(&self.uniforms, offset0, bytemuck::bytes_of(&export_dab));
        queue.write_buffer(&self.uniforms, offset1, bytemuck::bytes_of(&restore_dab));

        let groups = [self.dims.width.div_ceil(8), self.dims.height.div_ceil(8)];
        self.dispatch(encoder, &self.display, offset0 as u32, groups);
        let buffer = self.readback(device, encoder);
        self.dispatch(encoder, &self.display, offset1 as u32, groups);
        buffer
    }

    pub fn readback_viewer_maps(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) -> [wgpu::Buffer; 4] {
        let bounds = self.dims.canvas_bounds();
        let groups = [bounds[2].div_ceil(8), bounds[3].div_ceil(8)];
        let mut passes = [
            ExportKind::Albedo,
            ExportKind::Normal,
            ExportKind::Roughness,
            ExportKind::Specular,
        ]
        .map(|kind| self.export_dab(kind));
        // Albedo for sharing includes the visible reference layer. Normal maps use OpenGL Y-up.
        passes[0].axis[3] = self.export_dab(ExportKind::Color).axis[3];
        passes[1].mode[3] |= 8;
        // A distinct uniform slot per pass keeps every dispatch valid in the same submission.
        let mut readbacks = Vec::with_capacity(4);
        for (index, dab) in passes.iter().enumerate() {
            let offset = (self.stride * (MAX_COMMANDS + index)) as u64;
            queue.write_buffer(&self.uniforms, offset, bytemuck::bytes_of(dab));
            self.dispatch(encoder, &self.display, offset as u32, groups);
            readbacks.push(self.readback(device, encoder));
        }
        let restore = self.export_dab(ExportKind::Color);
        let offset = (self.stride * (MAX_COMMANDS + 4)) as u64;
        queue.write_buffer(&self.uniforms, offset, bytemuck::bytes_of(&restore));
        self.dispatch(encoder, &self.display, offset as u32, groups);
        readbacks.try_into().expect("four viewer maps")
    }

    pub fn readback_custom_jars(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let size = (crate::workbench::CUSTOM_JAR_COUNT * PIGMENT_BYTES) as u64;
        let offset =
            ((self.dims.height * self.dims.atlas_width() + 544) as u64) * PIGMENT_BYTES as u64;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Custom jars readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&self.canvas, offset, &buffer, 0, size);
        buffer
    }

    pub fn inspect_custom_jars(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<(f32, Option<[f32; 2]>)>, String> {
        let mut encoder = device.create_command_encoder(&Default::default());
        let staging = self.readback_custom_jars(device, &mut encoder);
        queue.submit(Some(encoder.finish()));
        Self::map_readback(device, &staging, |bytes| {
            bytes
                .chunks_exact(PIGMENT_BYTES)
                .map(|paint| {
                    let values = bytemuck::pod_read_unaligned::<[f32; 16]>(paint);
                    let mass: f32 = values[..8].iter().sum();
                    (
                        mass,
                        (mass > 0.000001).then(|| [values[8] / mass, values[9] / mass]),
                    )
                })
                .collect()
        })
    }

    pub fn readback_brush_state(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Agent brush state readback"),
            size: BRUSH_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&self.state, 0, &buffer, 0, BRUSH_BYTES);
        buffer
    }

    pub fn map_bytes_async(buffer: wgpu::Buffer) -> Receiver<Result<Vec<u8>, String>> {
        let (sender, receiver) = mpsc::channel();
        let buffer = std::sync::Arc::new(buffer);
        let mapped = buffer.clone();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let data = result
                    .map(|()| {
                        let bytes = mapped.slice(..).get_mapped_range().to_vec();
                        mapped.unmap();
                        bytes
                    })
                    .map_err(|err| err.to_string());
                let _ = sender.send(data);
            });
        receiver
    }

    /// Fails without changing anything if there is no memory for the copy.
    #[cfg(not(target_arch = "wasm32"))]
    fn readback_project(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<Vec<wgpu::Buffer>, String> {
        let layers = self.project_layers();
        let together = self.dims.project_bytes() <= device.limits().max_buffer_size;
        let mut buffers = Vec::new();
        for group in layers.chunks(if together { layers.len() } else { 1 }) {
            let size = group.iter().map(|(_, size, _)| size).sum();
            let buffer = readback_buffer(device, "Project readback", size)?;
            let mut off = 0;
            for &(source, size, _) in group {
                encoder.copy_buffer_to_buffer(source, 0, &buffer, off, size);
                off += size;
            }
            buffers.push(buffer);
        }
        Ok(buffers)
    }

    /// File order. Ink, sketch and reference are shared and must survive a glass rewind.
    fn project_layers(&self) -> [(&wgpu::Buffer, u64, bool); 7] {
        [
            (&self.canvas, self.dims.paint_bytes(), false),
            (&self.dry_canvas, self.dims.dry_bytes(), false),
            (&self.dry_substrate, self.dims.substrate_bytes(), false),
            (&self.ink_canvas, self.dims.ink_bytes(), true),
            (&self.sketch_canvas, self.dims.sketch_bytes(), true),
            (&self.reference_layer, self.dims.ref_bytes(), true),
            (&self.state, BRUSH_BYTES, false),
        ]
    }

    /// Restores a checkpoint outside the desktop undo ring. Each piece ends at
    /// a layer boundary or after CHECKPOINT_PIECE bytes, just as on readback.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore_checkpoint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pieces: &[std::sync::Arc<[u8]>],
        wet: Option<WetInk>,
    ) -> Result<(), String> {
        debug_assert!(self.history.is_empty());
        let mut pieces = pieces.iter();
        let mut decoded = Vec::with_capacity(CHECKPOINT_PIECE);
        let mut pending = 0;
        let damaged = "A checkpoint has another size than the canvas.";
        for (target, size, shared) in self.project_layers() {
            for start in (0..size).step_by(CHECKPOINT_PIECE) {
                let length = CHECKPOINT_PIECE.min((size - start) as usize);
                let piece = pieces.next().ok_or(damaged)?;
                if shared && self.coats.is_some() {
                    continue;
                }
                decoded.clear();
                crate::project::rle_decode_onto(piece, &mut decoded, length)?;
                if decoded.len() != length {
                    return Err(damaged.into());
                }
                queue.write_buffer(target, start, &decoded);
                pending += length;
                if pending >= PLATE_READBACK as usize {
                    queue.submit([]);
                    let _ = device.poll(wgpu::Maintain::Wait);
                    pending = 0;
                }
            }
        }
        if pieces.next().is_some() {
            return Err(damaged.into());
        }
        self.may_have_flakes = true;
        self.ink = wet;
        // This redraw submits the last writes and refreshes the palette and brush previews.
        let redraw = Dab::operation(self.dims.canvas_bounds(), 1);
        self.paint_all(device, queue, &[Command::Dab(redraw)]);
        Ok(())
    }

    /// Hands out the bytes of a project one after another, in pieces of at most
    /// [`PLATE_READBACK`], so the whole of it never has to fit in memory.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_project_in_pieces(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut take: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let passage = readback_buffer(device, "Project passage", PLATE_READBACK)?;
        for (source, size, _) in self.project_layers() {
            for start in (0..size).step_by(PLATE_READBACK as usize) {
                let length = PLATE_READBACK.min(size - start);
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.copy_buffer_to_buffer(source, start, &passage, 0, length);
                queue.submit([encoder.finish()]);
                Self::map_readback(device, &passage, |bytes| take(&bytes[..length as usize]))??;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    #[cfg(not(target_arch = "wasm32"))]
    pub fn readback_project_bytes(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::with_capacity(self.dims.project_bytes() as usize);
        self.read_project_in_pieces(device, queue, |piece| {
            bytes.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(bytes)
    }

    /// Renders one export pass at 16 bits per channel and returns RGBA `u16` samples.
    ///
    /// Uses a transient `rgba16uint` texture and the display pass with the same inputs as
    /// [`PaintGpu::readback_kind`], so the live 8-bit output texture is not touched.
    pub fn readback_rgba16(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        kind: ExportKind,
    ) -> Result<Vec<u16>, String> {
        use wgpu::BufferUsages as BufferUsage;
        let export = self.export16.get_or_init(|| Export16::new(device));
        let (width, height) = (self.dims.width, self.dims.height);
        let groups = [width.div_ceil(8), height.div_ceil(8)];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("16-bit export"),
            size: wgpu::Extent3d {
                width: groups[0] * 8,
                height: groups[1] * 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Uint,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // The display pass never touches the flow scratch buffers, so tiny stand-ins
        // satisfy their bindings.
        let scratch = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage: BufferUsage::STORAGE,
                mapped_at_creation: false,
            })
        };
        let (ink_step, paint_step) = (
            scratch("16-bit ink scratch"),
            scratch("16-bit paint scratch"),
        );
        let view = texture.create_view(&Default::default());
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("16-bit export resources"),
            layout: &export.layout,
            entries: &[
                entry(0, self.canvas.as_entire_binding()),
                entry(1, self.state.as_entire_binding()),
                entry(
                    2,
                    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniforms,
                        offset: 0,
                        size: NonZeroU64::new(size_of::<Dab>() as u64),
                    }),
                ),
                entry(3, wgpu::BindingResource::TextureView(&view)),
                entry(4, self.bands.as_entire_binding()),
                entry(5, ink_step.as_entire_binding()),
                entry(6, self.ink_canvas.as_entire_binding()),
                entry(7, self.dry_canvas.as_entire_binding()),
                entry(8, self.dry_substrate.as_entire_binding()),
                entry(9, self.reference_layer.as_entire_binding()),
                entry(10, self.sketch_canvas.as_entire_binding()),
                entry(11, paint_step.as_entire_binding()),
            ],
        });
        let dab = self.export_dab(kind);
        let offset = (self.stride * MAX_COMMANDS) as u64;
        queue.write_buffer(&self.uniforms, offset, bytemuck::bytes_of(&dab));

        let padded_row = (width * 8).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("16-bit export readback"),
            size: padded_row as u64 * height as u64,
            usage: BufferUsage::COPY_DST | BufferUsage::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&export.pipeline);
            pass.set_bind_group(0, &bind_group, &[offset as u32]);
            pass.dispatch_workgroups(groups[0], groups[1], 1);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        Self::map_readback(device, &readback, |bytes| {
            let row_bytes = width as usize * 8;
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for y in 0..height as usize {
                let start = y * padded_row as usize;
                out.extend(
                    bytes[start..start + row_bytes]
                        .chunks_exact(2)
                        .map(|pair| u16::from_le_bytes([pair[0], pair[1]])),
                );
            }
            out
        })
    }

    /// Renders `kind` and writes it as a PNG at [`PaintGpu::export_bits`] bits per channel.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn export_png(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        kind: ExportKind,
        path: &std::path::Path,
    ) -> Result<(), String> {
        if self.export_bits == 16 {
            let pixels = self.readback_rgba16(device, queue, kind)?;
            return write_png16_sized(path, &pixels, self.dims, kind.is_srgb());
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        let buffer = self.readback_kind(device, queue, &mut encoder, kind);
        queue.submit([encoder.finish()]);
        let rx = export_sized(buffer, self.dims, path.to_path_buf(), kind.is_srgb());
        let _ = device.poll(wgpu::Maintain::Wait);
        rx.recv().map_err(|e| e.to_string())??;
        Ok(())
    }

    pub fn readback_rgba_bytes(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        kind: ExportKind,
    ) -> Result<Vec<u8>, String> {
        let mut encoder = device.create_command_encoder(&Default::default());
        let buffer = self.readback_kind(device, queue, &mut encoder, kind);
        queue.submit([encoder.finish()]);
        Self::map_readback(device, &buffer, |bytes| unpad_rgba(bytes, self.dims))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn readback_gif_frames(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        settings: &crate::gif_export::Settings,
    ) -> Vec<wgpu::Buffer> {
        let mut frames = Vec::with_capacity(settings.angles.len());
        self.render_gif_frames(
            queue,
            encoder,
            settings,
            0..settings.angles.len(),
            |paint, encoder| {
                frames.push(paint.readback_region(device, encoder, 0, 0, settings.source));
            },
        );
        frames
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn preview_gif_frame(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        settings: &crate::gif_export::Settings,
        index: usize,
        texture: &wgpu::Texture,
    ) {
        self.render_gif_frames(
            queue,
            encoder,
            settings,
            index..index + 1,
            |paint, encoder| {
                encoder.copy_texture_to_texture(
                    paint.output.as_image_copy(),
                    texture.as_image_copy(),
                    texture.size(),
                );
            },
        );
    }

    // Keep the live preview and final export on the same display shader and frame path.
    #[cfg(not(target_arch = "wasm32"))]
    fn render_gif_frames(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        settings: &crate::gif_export::Settings,
        indices: std::ops::Range<usize>,
        mut capture: impl FnMut(&Self, &mut wgpu::CommandEncoder),
    ) {
        let dims = settings.source;
        let bounds = [0, 0, dims.width, dims.height];
        let groups = [dims.width.div_ceil(8), dims.height.div_ceil(8)];
        let mut restore = Dab::operation(bounds, 1);
        self.configure_display_dab(&mut restore, true, 0);
        let saved = (self.canvas_tilt, self.reflection_only, self.lighting);
        self.reflection_only = settings.reflection_only;
        self.lighting.enabled |= settings.reflection_only || settings.light_angles.is_some();
        for index in indices {
            self.canvas_tilt = settings.angles[index];
            if let Some(angles) = &settings.light_angles {
                self.lighting.light_angle_deg = angles[index];
                self.lighting.light_elevation_deg = settings.light_elevation;
            }
            let mut dab = Dab::operation(bounds, 1);
            self.configure_display_dab(&mut dab, true, 0);
            dab.mode[3] |= 64;
            let offset = (self.stride * (MAX_COMMANDS + 5 + index)) as u64;
            queue.write_buffer(&self.uniforms, offset, bytemuck::bytes_of(&dab));
            self.dispatch(encoder, &self.display, offset as u32, groups);
            capture(self, encoder);
        }
        (self.canvas_tilt, self.reflection_only, self.lighting) = saved;
        let offset = (self.stride * (MAX_COMMANDS + 4)) as u64;
        queue.write_buffer(&self.uniforms, offset, bytemuck::bytes_of(&restore));
        self.dispatch(encoder, &self.display, offset as u32, groups);
    }

    pub fn readback_tilt_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: [u32; 4],
        tilt: egui::Vec2,
        reflection_only: bool,
    ) -> Result<Vec<u8>, String> {
        let mut restore = Dab::operation(bounds, 1);
        self.configure_display_dab(&mut restore, true, 0);
        let saved = (
            self.canvas_tilt,
            self.reflection_only,
            self.lighting.enabled,
        );
        self.canvas_tilt = tilt;
        self.reflection_only = reflection_only;
        self.lighting.enabled = true;
        let mut view = Dab::operation(bounds, 1);
        self.configure_display_dab(&mut view, true, 0);
        (
            self.canvas_tilt,
            self.reflection_only,
            self.lighting.enabled,
        ) = saved;

        let offset = (self.stride * MAX_COMMANDS) as u64;
        let restore_offset = offset + self.stride as u64;
        queue.write_buffer(&self.uniforms, offset, bytemuck::bytes_of(&view));
        queue.write_buffer(&self.uniforms, restore_offset, bytemuck::bytes_of(&restore));
        let [x, y, width, height] = bounds;
        let dims = CanvasDims { width, height };
        let groups = [width.div_ceil(8), height.div_ceil(8)];
        let mut encoder = device.create_command_encoder(&Default::default());
        self.dispatch(&mut encoder, &self.display, offset as u32, groups);
        let buffer = self.readback_region(device, &mut encoder, x, y, dims);
        self.dispatch(&mut encoder, &self.display, restore_offset as u32, groups);
        queue.submit([encoder.finish()]);
        Self::map_readback(device, &buffer, |bytes| unpad_rgba(bytes, dims))
    }

    pub fn readback_display_region(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: [u32; 4],
    ) -> Result<Vec<u8>, String> {
        let [x, y, width, height] = bounds;
        let dims = CanvasDims { width, height };
        let mut encoder = device.create_command_encoder(&Default::default());
        let buffer = self.readback_region(device, &mut encoder, x, y, dims);
        queue.submit([encoder.finish()]);
        Self::read_picture(device, &buffer, dims)
    }

    /// Waits for the pixels of a copied picture.
    pub fn read_picture(
        device: &wgpu::Device,
        buffer: &wgpu::Buffer,
        dims: CanvasDims,
    ) -> Result<Vec<u8>, String> {
        Self::map_readback(device, buffer, |bytes| unpad_rgba(bytes, dims))
    }

    /// Buffer for `count` brush states written by [`PaintGpu::copy_brush_loads`].
    pub fn brush_load_log(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Brush load log"),
            size: (count * BRUSH_LOAD_BYTES) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        })
    }

    fn copy_brush_loads(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        log: &wgpu::Buffer,
        index: usize,
    ) {
        let size = BRUSH_LOAD_BYTES as u64;
        encoder.copy_buffer_to_buffer(&self.state, 0, log, index as u64 * size, size);
    }

    /// Reads the pigment mass on `brushes[i]` from entry `i` of a brush load log.
    pub fn read_brush_loads(
        device: &wgpu::Device,
        log: &wgpu::Buffer,
        brushes: &[Brush],
    ) -> Result<Vec<f32>, String> {
        Self::map_readback(device, log, |bytes| {
            brushes
                .iter()
                .zip(bytes.chunks_exact(BRUSH_LOAD_BYTES))
                .map(|(brush, state)| {
                    brush
                        .load_lanes()
                        .map(|lane| {
                            let at = lane as usize * PIGMENT_BYTES;
                            bytemuck::pod_read_unaligned::<[f32; 8]>(&state[at..at + 32])
                                .iter()
                                .sum::<f32>()
                        })
                        .sum()
                })
                .collect()
        })
    }

    pub fn readback_palette_pixel(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        x: u32,
        y: u32,
    ) -> Result<([f32; 8], [u8; 3]), String> {
        let y = y + self.dims.height;
        let mass_offset = u64::from(y * self.dims.atlas_width() + x) * PIGMENT_BYTES as u64;
        const COLOR_OFFSET: u64 = 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Palette pixel readback"),
            size: COLOR_OFFSET + 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.canvas, mass_offset, &buffer, 0, 32);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..self.output.as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: COLOR_OFFSET,
                    bytes_per_row: None,
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        Self::map_readback(device, &buffer, |bytes| {
            let mass = bytemuck::pod_read_unaligned(&bytes[..32]);
            let rgb = bytes[COLOR_OFFSET as usize..COLOR_OFFSET as usize + 3]
                .try_into()
                .unwrap();
            (mass, rgb)
        })
    }

    /// Read just the requested rows of the wet atlas, keeping the staging allocation bounded.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn wet_map(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        [x, y, w, h]: [u32; 4],
    ) -> Result<Vec<u8>, String> {
        let mut pixels = Vec::with_capacity((4 * w * h) as usize);
        for start in (0..h).step_by(64) {
            let rows = (h - start).min(64);
            let bytes = w as u64 * PIGMENT_BYTES as u64;
            let buffer = readback_buffer(device, "Wet paint inspection", bytes * rows as u64)?;
            let mut enc = device.create_command_encoder(&Default::default());
            for row in 0..rows {
                let at =
                    ((y + start + row) * self.dims.atlas_width() + x) as u64 * PIGMENT_BYTES as u64;
                enc.copy_buffer_to_buffer(&self.canvas, at, &buffer, row as u64 * bytes, bytes);
            }
            queue.submit([enc.finish()]);
            Self::map_readback(device, &buffer, |data| {
                for p in data.chunks_exact(PIGMENT_BYTES) {
                    let mass: f32 = bytemuck::pod_read_unaligned::<[f32; 8]>(&p[..32])
                        .iter()
                        .sum();
                    let v = (255. * mass.max(0.) / (1. + mass.max(0.))).round() as u8;
                    pixels.extend_from_slice(&[v, v, v, 255]);
                }
            })?;
        }
        Ok(pixels)
    }

    pub(crate) fn map_readback<T>(
        device: &wgpu::Device,
        buffer: &wgpu::Buffer,
        read: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, String> {
        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("Could not read image buffer: {e}"))?;
        let data = buffer.slice(..).get_mapped_range();
        let out = read(&data);
        drop(data);
        buffer.unmap();
        Ok(out)
    }

    #[cfg(test)]
    pub fn inspect(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> (wgpu::Buffer, wgpu::Buffer) {
        let read = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        };
        let paint_bytes = self.dims.paint_bytes();
        let pigment = read("Test pigment state", paint_bytes);
        let brush = read("Test brush state", BRUSH_BYTES);
        encoder.copy_buffer_to_buffer(&self.canvas, 0, &pigment, 0, paint_bytes);
        encoder.copy_buffer_to_buffer(&self.state, 0, &brush, 0, BRUSH_BYTES);
        (pigment, brush)
    }

    #[cfg(test)]
    pub fn inspect_dry(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> wgpu::Buffer {
        let size = self.dims.dry_bytes();
        let dry = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Test dry state"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&self.dry_canvas, 0, &dry, 0, size);
        dry
    }

    #[cfg(test)]
    pub fn reference_material(&self, queue: &wgpu::Queue, colors: &[[f32; 16]]) {
        queue.write_buffer(&self.canvas, 0, bytemuck::cast_slice(colors));
    }

    #[cfg(test)]
    pub fn write_test_wet_pixel(&self, queue: &wgpu::Queue, x: u32, y: u32, paint: [f32; 16]) {
        let offset = u64::from(y * self.dims.atlas_width() + x) * PIGMENT_BYTES as u64;
        queue.write_buffer(&self.canvas, offset, bytemuck::bytes_of(&paint));
    }

    #[cfg(test)]
    pub fn reference_swatches(&self, queue: &wgpu::Queue, colors: &[[f32; 8]]) {
        let data: Vec<[f32; 16]> = colors
            .iter()
            .map(|color| {
                let mut value = [0.0; 16];
                value[..8].copy_from_slice(color);
                let mass: f32 = color.iter().sum();
                value[8] = mass * 0.42;
                value[9] = mass * 0.53;
                value
            })
            .collect();
        queue.write_buffer(&self.canvas, 0, bytemuck::cast_slice(&data));
    }

    #[cfg(test)]
    pub fn refresh(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder) {
        let bounds = Surface::Canvas.bounds();
        let mut dab = Dab::operation(bounds, 1);
        self.configure_display_dab(&mut dab, true, 0);
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&dab));
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.display);
        pass.set_bind_group(0, &self.bindings, &[0]);
        pass.dispatch_workgroups(SIDE / 8, SIDE / 8, 1);
        drop(pass);
        self.update_display_atlas(encoder, [bounds]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn sample_diagnostics(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        x: u32,
        y: u32,
    ) -> crate::notes::GpuDiagnostics {
        let mut encoder = device.create_command_encoder(&Default::default());
        let staging = self.encode_diagnostics(device, &mut encoder, x, y);
        queue.submit(Some(encoder.finish()));
        Self::map_readback(device, &staging, Self::decode_diagnostics)
            .expect("diagnostic GPU readback failed")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn encode_diagnostics(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        x: u32,
        y: u32,
    ) -> wgpu::Buffer {
        let x = x.min(self.dims.width - 1);
        let y = y.min(self.dims.height - 1);
        let offset = (y * self.dims.atlas_width() + x) as u64 * PIGMENT_BYTES as u64;
        let dry_offset = (y * self.dims.width + x) as u64 * PIGMENT_BYTES as u64;
        let sub_offset = (y * self.dims.width + x) as u64 * 64;
        let ink_offset = (y * self.dims.width + x) as u64 * 8;

        const LOAD_END: usize = 72 + BRUSH_LOAD_BYTES;
        const SUBSTRATE_END: usize = LOAD_END + 64;
        const PIXEL_START: usize = SUBSTRATE_END.next_multiple_of(256);
        const FLOW_START: usize = PIXEL_START + 256;
        const SHEEN_START: usize = FLOW_START + 6 * AUTO_FLOW_BYTES;
        const STAGING_SIZE: u64 = (SHEEN_START + 24).next_multiple_of(256) as u64;

        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Diagnostic sample staging"),
            size: STAGING_SIZE,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        encoder.copy_buffer_to_buffer(&self.canvas, offset + 32, &staging, SHEEN_START as u64, 8);
        encoder.copy_buffer_to_buffer(
            &self.dry_canvas,
            dry_offset + 32,
            &staging,
            (SHEEN_START + 8) as u64,
            16,
        );
        encoder.copy_buffer_to_buffer(&self.canvas, offset, &staging, 0, 32);
        encoder.copy_buffer_to_buffer(&self.dry_canvas, dry_offset, &staging, 32, 32);
        encoder.copy_buffer_to_buffer(&self.ink_canvas, ink_offset, &staging, 64, 8);
        encoder.copy_buffer_to_buffer(&self.state, 0, &staging, 72, BRUSH_LOAD_BYTES as u64);
        encoder.copy_buffer_to_buffer(
            &self.state,
            PRE_FLOW_BRUSH_BYTES,
            &staging,
            FLOW_START as u64,
            (6 * AUTO_FLOW_BYTES) as u64,
        );
        encoder.copy_buffer_to_buffer(
            &self.dry_substrate,
            sub_offset,
            &staging,
            LOAD_END as u64,
            64,
        );
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.output,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: PIXEL_START as u64,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        staging
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn decode_diagnostics(slice: &[u8]) -> crate::notes::GpuDiagnostics {
        const LOAD_END: usize = 72 + BRUSH_LOAD_BYTES;
        const SUBSTRATE_END: usize = LOAD_END + 64;
        const PIXEL_START: usize = SUBSTRATE_END.next_multiple_of(256);
        const FLOW_START: usize = PIXEL_START + 256;
        const SHEEN_START: usize = FLOW_START + 6 * AUTO_FLOW_BYTES;
        let wet_channels: [f32; 8] = *bytemuck::from_bytes(&slice[0..32]);
        let dry_channels: [f32; 8] = *bytemuck::from_bytes(&slice[32..64]);
        let ink: [f32; 2] = *bytemuck::from_bytes(&slice[64..72]);
        let auto_flow = std::array::from_fn(|i| {
            u32::from_le_bytes(
                slice[FLOW_START + i * AUTO_FLOW_BYTES + PIGMENT_BYTES
                    ..FLOW_START + i * AUTO_FLOW_BYTES + PIGMENT_BYTES + 4]
                    .try_into()
                    .unwrap(),
            ) != 0
        });
        let feed_recipes = std::array::from_fn(|i| {
            std::array::from_fn(|c| {
                f32::from_le_bytes(
                    slice[FLOW_START + i * AUTO_FLOW_BYTES + c * 4
                        ..FLOW_START + i * AUTO_FLOW_BYTES + c * 4 + 4]
                        .try_into()
                        .unwrap(),
                )
            })
        });
        let brush_loads = slice[72..LOAD_END]
            .chunks_exact(PIGMENT_BYTES)
            .map(|chunk| bytemuck::pod_read_unaligned::<[f32; 8]>(&chunk[..32]))
            .collect();
        let substrate_words: [u32; 16] = *bytemuck::from_bytes(&slice[LOAD_END..SUBSTRATE_END]);
        let display_srgb = slice[PIXEL_START..PIXEL_START + 3].try_into().unwrap();

        let mut substrate_bands = [1.0f32; 31];
        for w in 0..16 {
            let lo = (substrate_words[w] & 0xFFFF) as f32 / 65535.0;
            let hi = ((substrate_words[w] >> 16) & 0xFFFF) as f32 / 65535.0;
            if w * 2 < 31 {
                substrate_bands[w * 2] = lo;
            }
            if w * 2 + 1 < 31 {
                substrate_bands[w * 2 + 1] = hi;
            }
        }

        let wet_total: f32 = wet_channels.iter().sum();
        let dry_total: f32 = dry_channels.iter().sum();
        let optical =
            crate::notes::compute_optical_diagnostics(wet_channels, dry_channels, substrate_bands);

        let material = |bytes: &[u8], mass: f32| -> Option<[f32; 2]> {
            (mass > 0.000001).then(|| {
                [
                    f32::from_le_bytes(bytes[..4].try_into().unwrap()) / mass,
                    f32::from_le_bytes(bytes[4..8].try_into().unwrap()) / mass,
                ]
            })
        };
        let brush_sheen = slice[72..LOAD_END]
            .chunks_exact(PIGMENT_BYTES)
            .map(|paint| {
                let mass: f32 = paint[..32]
                    .chunks_exact(4)
                    .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                    .sum();
                material(&paint[32..40], mass)
            })
            .collect();
        let feed_sheen = (0..6)
            .map(|i| {
                let paint = &slice[FLOW_START + i * AUTO_FLOW_BYTES
                    ..FLOW_START + i * AUTO_FLOW_BYTES + PIGMENT_BYTES];
                let mass: f32 = paint[..32]
                    .chunks_exact(4)
                    .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                    .sum();
                material(&paint[32..40], mass)
            })
            .collect();
        let wet_sheen = material(&slice[SHEEN_START..SHEEN_START + 8], wet_total);
        let mut dry_sheen = material(&slice[SHEEN_START + 8..SHEEN_START + 16], dry_total);
        let [strength, marker] =
            bytemuck::pod_read_unaligned::<[f32; 2]>(&slice[SHEEN_START + 16..SHEEN_START + 24]);
        if dry_sheen.is_some() && strength < 0.0 {
            dry_sheen = Some([
                (-strength - 1.0).div_euclid(4096.) / 4095.,
                marker.div_euclid(4096.) / 4095.,
            ]);
        } else if dry_sheen.is_some() && marker >= 1.0 {
            dry_sheen = Some([strength, marker - 1.0]);
        }
        let surface_sheen = match (wet_sheen, dry_sheen) {
            (Some(wet), Some(dry)) => {
                let band = crate::pigment::spectrum()[15];
                let k: f32 = (0..8).map(|i| wet_channels[i] * band[i / 4][i % 4]).sum();
                let s: f32 = (0..8)
                    .map(|i| wet_channels[i] * band[2 + i / 4][i % 4])
                    .sum();
                let u = (k * (k + 2.0 * s)).sqrt();
                let coverage = if u < 0.00001 {
                    s / (1.0 + s)
                } else {
                    let t = u.tanh();
                    let black = s * t / (u + (k + s) * t);
                    let white = (u - k * t) / (u + k * t);
                    1.0 - (white - black)
                }
                .clamp(0.0, 1.0);
                Some(std::array::from_fn(|i| {
                    dry[i] + (wet[i] - dry[i]) * coverage
                }))
            }
            (wet, dry) => wet.or(dry),
        };
        crate::notes::GpuDiagnostics {
            surface_sheen,
            wet_sheen,
            dry_sheen,
            brush_sheen,
            feed_sheen,
            wet_channels,
            wet_total,
            dry_channels,
            dry_total,
            ink,
            display_srgb,
            optical,
            brush_loads,
            auto_flow,
            feed_recipes,
        }
    }
}

/// Local canvas axes in screen space. Positive tilt follows the on-screen pad.
pub fn canvas_tilt_basis(tilt: egui::Vec2) -> [[f32; 3]; 3] {
    let (sy, cy) = tilt.x.to_radians().sin_cos();
    let (sp, cp) = (-tilt.y).to_radians().sin_cos();
    [
        [cy, 0.0, -sy],
        [sy * sp, cp, cy * sp],
        [sy * cp, -sp, cy * cp],
    ]
}

fn union(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    let x = a[0].min(b[0]);
    let y = a[1].min(b[1]);
    [
        x,
        y,
        (a[0] + a[2]).max(b[0] + b[2]) - x,
        (a[1] + a[3]).max(b[1] + b[3]) - y,
    ]
}

#[cfg(test)]
pub fn atlas_uv([x, y, width, height]: [u32; 4]) -> egui::Rect {
    atlas_uv_dims([x, y, width, height], CanvasDims::default())
}

pub fn atlas_uv_dims([x, y, width, height]: [u32; 4], dims: CanvasDims) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(
            (x as f32 + 0.5) / dims.atlas_width() as f32,
            (y as f32 + 0.5) / dims.atlas_height() as f32,
        ),
        egui::pos2(
            (x as f32 + width as f32 - 0.5) / dims.atlas_width() as f32,
            (y as f32 + height as f32 - 0.5) / dims.atlas_height() as f32,
        ),
    )
}

/// Whether the masses of a `swatch_readback` are enough to load a brush. `paint.wgsl` loads
/// nothing from a jar that holds less.
pub fn holds_paint(masses: &[u8]) -> bool {
    masses
        .chunks_exact(4)
        .map(bytemuck::pod_read_unaligned::<f32>)
        .sum::<f32>()
        > 0.0001
}

/// Answers a yes or no question about the bytes in `buffer`, or nothing if they can't be read.
pub fn read_answer(
    buffer: wgpu::Buffer,
    answer: impl FnOnce(&[u8]) -> bool + Send + 'static,
) -> Receiver<Option<bool>> {
    let (sender, result) = mpsc::channel();
    let mapped = buffer.clone();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |outcome| {
            let placed = outcome
                .ok()
                .map(|()| answer(&mapped.slice(..).get_mapped_range()));
            if placed.is_some() {
                mapped.unmap();
            }
            let _ = sender.send(placed);
        });
    result
}

pub fn load_png_rgba_sized(
    path: &std::path::Path,
    target_w: u32,
    target_h: u32,
) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = &buf[..info.buffer_size()];
    let src_w = info.width as usize;
    let src_h = info.height as usize;
    if src_w == 0 || src_h == 0 {
        return Err("Image has zero dimensions.".into());
    }

    let mut src_rgba = vec![255u8; src_w * src_h * 4];
    match info.color_type {
        png::ColorType::Rgba => src_rgba.copy_from_slice(bytes),
        png::ColorType::Rgb => {
            for (dst, src) in src_rgba.chunks_exact_mut(4).zip(bytes.chunks_exact(3)) {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (dst, src) in src_rgba.chunks_exact_mut(4).zip(bytes.chunks_exact(2)) {
                dst[0] = src[0];
                dst[1] = src[0];
                dst[2] = src[0];
                dst[3] = src[1];
            }
        }
        png::ColorType::Grayscale => {
            for (dst, &g) in src_rgba.chunks_exact_mut(4).zip(bytes.iter()) {
                dst[0] = g;
                dst[1] = g;
                dst[2] = g;
            }
        }
        _ => return Err("Unsupported PNG color format.".into()),
    }

    let tw = target_w as usize;
    let th = target_h as usize;
    let canvas_rgba = if src_w == tw && src_h == th {
        src_rgba
    } else {
        let mut dst = vec![255u8; tw * th * 4];
        let scale = (tw as f32 / src_w as f32).min(th as f32 / src_h as f32);
        let fit_w = (src_w as f32 * scale).round().max(1.0) as usize;
        let fit_h = (src_h as f32 * scale).round().max(1.0) as usize;
        let off_x = (tw - fit_w) / 2;
        let off_y = (th - fit_h) / 2;
        for y in 0..fit_h {
            let sy = ((y as f32 + 0.5) / fit_h as f32 * src_h as f32 - 0.5)
                .clamp(0.0, (src_h - 1) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(src_h - 1);
            let fy = sy - y0 as f32;
            for x in 0..fit_w {
                let sx = ((x as f32 + 0.5) / fit_w as f32 * src_w as f32 - 0.5)
                    .clamp(0.0, (src_w - 1) as f32);
                let x0 = sx.floor() as usize;
                let x1 = (x0 + 1).min(src_w - 1);
                let fx = sx - x0 as f32;
                let out_idx = ((off_y + y) * tw + (off_x + x)) * 4;
                for c in 0..4 {
                    let p00 = src_rgba[(y0 * src_w + x0) * 4 + c] as f32;
                    let p10 = src_rgba[(y0 * src_w + x1) * 4 + c] as f32;
                    let p01 = src_rgba[(y1 * src_w + x0) * 4 + c] as f32;
                    let p11 = src_rgba[(y1 * src_w + x1) * 4 + c] as f32;
                    let top = p00 * (1.0 - fx) + p10 * fx;
                    let bot = p01 * (1.0 - fx) + p11 * fx;
                    dst[out_idx + c] = (top * (1.0 - fy) + bot * fy).round() as u8;
                }
            }
        }
        dst
    };

    Ok(canvas_rgba)
}

pub fn load_png_as_reference(path: &std::path::Path) -> Result<std::sync::Arc<Vec<u32>>, String> {
    load_png_as_reference_sized(path, CanvasDims::default())
}

pub fn load_png_as_reference_sized(
    path: &std::path::Path,
    dims: CanvasDims,
) -> Result<std::sync::Arc<Vec<u32>>, String> {
    let rgba = load_png_rgba_sized(path, dims.width, dims.height)?;
    let words: Vec<u32> = rgba
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    Ok(std::sync::Arc::new(words))
}

pub fn load_png_as_substrate_sized(
    path: &std::path::Path,
    dims: CanvasDims,
) -> Result<std::sync::Arc<Vec<u32>>, String> {
    let canvas_rgba = load_png_rgba_sized(path, dims.width, dims.height)?;
    Ok(std::sync::Arc::new(
        crate::pigment::uplift_srgb_to_substrate(&canvas_rgba),
    ))
}

#[cfg(test)]
pub fn export(buffer: wgpu::Buffer, path: PathBuf) -> Receiver<Result<PathBuf, String>> {
    export_sized(buffer, CanvasDims::default(), path, true)
}

/// A buffer to read paint back with, or an error if there is no memory for it. Without this,
/// wgpu ends the program and all unsaved paint is lost.
#[cfg(not(target_arch = "wasm32"))]
fn readback_buffer(device: &wgpu::Device, label: &str, size: u64) -> Result<wgpu::Buffer, String> {
    // wgpu reports a buffer that doesn't fit in memory as either kind.
    device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let errors = [(); 2].map(|()| pollster::block_on(device.pop_error_scope()));
    match errors.into_iter().flatten().next() {
        None => Ok(buffer),
        Some(error) => Err(format!(
            "There is not enough memory to read {} MB of paint. The painting is still open. \
             Close other programs and try again. {error}",
            size.div_ceil(1 << 20)
        )),
    }
}

/// Waits until `buffer` can be read. The window keeps drawing meanwhile, because this only
/// looks at the device and never blocks it.
fn map_from_worker(device: &wgpu::Device, buffer: wgpu::BufferSlice<'_>) -> Result<(), String> {
    let (mapped, waiting) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, move |result| {
        let _ = mapped.send(result);
    });
    let failed = |error: String| format!("Could not read project buffers: {error}");
    loop {
        let _ = device.poll(wgpu::Maintain::Poll);
        match waiting.try_recv() {
            Ok(result) => return result.map_err(|error| failed(error.to_string())),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(failed("The graphics device is gone.".into()))
            }
            Err(mpsc::TryRecvError::Empty) => {
                std::thread::sleep(std::time::Duration::from_millis(1))
            }
        }
    }
}

/// Paint of plates passes through a buffer of at most this size on its way to a file.
pub const PLATE_READBACK: u64 = 32 << 20;
pub const CHECKPOINT_PIECE: usize = 4 << 20;
const _: () = assert!(PLATE_READBACK.is_multiple_of(CHECKPOINT_PIECE as u64));

/// The paint of a project on its way to a file: a copy of the painting itself, and the paint
/// of the plates, which stays in graphics memory until it is written.
#[cfg(not(target_arch = "wasm32"))]
pub struct ProjectPaint {
    painting: Vec<wgpu::Buffer>,
    plates: Vec<wgpu::Buffer>,
    /// The paint of the plates goes through this one, piece by piece.
    passage: Option<wgpu::Buffer>,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

#[cfg(not(target_arch = "wasm32"))]
impl ProjectPaint {
    /// `plates` holds the paint that [`crate::plates::Plates::save`] returned. It goes through
    /// a buffer of at most `most` bytes, usually [`PLATE_READBACK`]. Takes all the graphics
    /// memory that saving needs, or fails. Submit `encoder` before saving.
    pub fn new(
        paint: &PaintGpu,
        plates: Vec<wgpu::Buffer>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        most: u64,
    ) -> Result<Self, String> {
        let largest = plates.iter().map(wgpu::Buffer::size).max();
        let passage = largest
            .map(|largest| readback_buffer(device, "Plate readback", largest.min(most)))
            .transpose()?;
        Ok(Self {
            painting: paint.readback_project(device, encoder)?,
            plates,
            passage,
            device: device.clone(),
            queue: queue.clone(),
        })
    }

    fn write(
        self,
        meta: crate::project::ProjectMeta,
        path: &std::path::Path,
    ) -> Result<(), String> {
        let mut file = {
            let mut mapped = Vec::new();
            for buffer in &self.painting {
                map_from_worker(&self.device, buffer.slice(..))?;
                mapped.push(buffer.slice(..).get_mapped_range());
            }
            let layers: Vec<&[u8]> = mapped.iter().map(|part| &part[..]).collect();
            crate::project::ProjectWriter::new(path, meta, &layers)?
        };
        drop(self.painting);
        let mut bytes = Vec::new();
        if let Some(passage) = &self.passage {
            for part in self.plates {
                read_through(&self.device, &self.queue, &part, passage, &mut bytes)?;
                file.part(&bytes)?;
            }
        }
        file.finish()
    }
}

/// Reads all of `source` into `bytes`, as much at a time as fits in `passage`.
fn read_through(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::Buffer,
    passage: &wgpu::Buffer,
    bytes: &mut Vec<u8>,
) -> Result<(), String> {
    bytes.clear();
    bytes
        .try_reserve_exact(source.size() as usize)
        .map_err(|error| format!("There is not enough memory to save a drawing. {error}"))?;
    let mut start = 0;
    while start < source.size() {
        let length = (source.size() - start).min(passage.size());
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(source, start, passage, 0, length);
        queue.submit([encoder.finish()]);
        let piece = passage.slice(..length);
        map_from_worker(device, piece)?;
        bytes.extend_from_slice(&piece.get_mapped_range());
        passage.unmap();
        start += length;
    }
    Ok(())
}

/// Writes a project on another thread. The file replaces an older one only when it is whole.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_project(
    paint: ProjectPaint,
    meta: crate::project::ProjectMeta,
    path: PathBuf,
) -> Receiver<Result<PathBuf, String>> {
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(paint.write(meta, &path).map(|()| path));
    });
    result
}

#[cfg(not(target_arch = "wasm32"))]
pub fn export_sized(
    buffer: wgpu::Buffer,
    dims: CanvasDims,
    path: PathBuf,
    is_srgb: bool,
) -> Receiver<Result<PathBuf, String>> {
    let (done, result) = mpsc::channel();
    let mapped_buffer = buffer.clone();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |mapped| {
            if let Err(error) = mapped {
                let _ = done.send(Err(format!("Could not read the canvas: {error}")));
                return;
            }
            std::thread::spawn(move || {
                let pixels = mapped_buffer.slice(..).get_mapped_range();
                let clean = unpad_rgba(&pixels, dims);
                let result = write_png_sized(&path, &clean, dims, is_srgb).map(|()| path);
                drop(pixels);
                mapped_buffer.unmap();
                let _ = done.send(result);
            });
        });
    result
}

#[cfg(not(target_arch = "wasm32"))]
pub fn export_palette(
    buffer: wgpu::Buffer,
    occupied: [bool; crate::workbench::CUSTOM_JAR_COUNT],
    path: PathBuf,
) -> Receiver<Result<PathBuf, String>> {
    let (done, result) = mpsc::channel();
    let mapped_buffer = buffer.clone();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |mapped| {
            if let Err(error) = mapped {
                let _ = done.send(Err(format!("Could not read custom jars: {error}")));
                return;
            }
            std::thread::spawn(move || {
                let bytes = mapped_buffer.slice(..).get_mapped_range();
                let channels: Vec<[f32; 8]> = bytes
                    .chunks_exact(PIGMENT_BYTES)
                    .map(|chunk| bytemuck::pod_read_unaligned(&chunk[..32]))
                    .collect();
                let result = write_palette(&path, &channels, &occupied).map(|()| path);
                drop(bytes);
                mapped_buffer.unmap();
                let _ = done.send(result);
            });
        });
    result
}

const CHANNEL_NAMES: [&str; 8] = [
    "Hansa Yellow (PY74)",
    "Phthalo Blue (PB15)",
    "Quinacridone Magenta (PR122)",
    "Titanium White (PW6)",
    "Ultramarine Blue (PB29)",
    "Burnt Sienna (PBr7)",
    "Vermilion / Cadmium Red (PR106/PR108)",
    "Bone Black / Sepia (PBk9)",
];

#[derive(serde::Serialize)]
struct ExportedPalette {
    format: &'static str,
    jars: Vec<ExportedJar>,
}

#[derive(serde::Serialize)]
struct ExportedJar {
    slot: usize,
    name: String,
    hex: String,
    srgb: [u8; 3],
    channels: [f32; 8],
    ratios: Vec<(&'static str, f32)>,
}

#[cfg(not(target_arch = "wasm32"))]
fn write_palette(
    path: &std::path::Path,
    channels: &[[f32; 8]],
    occupied: &[bool; crate::workbench::CUSTOM_JAR_COUNT],
) -> Result<(), String> {
    let entries: Vec<(String, [f32; 8])> = occupied
        .iter()
        .enumerate()
        .filter(|&(_, &used)| used)
        .map(|(slot, _)| (format!("Jar {}", slot + 1), channels[slot]))
        .collect();
    export_named_palette(path, &entries)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn export_named_palette(
    path: &std::path::Path,
    entries: &[(String, [f32; 8])],
) -> Result<(), String> {
    let mut jars = Vec::with_capacity(entries.len());
    for (slot, (name, ch)) in entries.iter().enumerate() {
        let srgb = crate::pigment::rgb(*ch);
        let hex = format!("#{:02X}{:02X}{:02X}", srgb[0], srgb[1], srgb[2]);
        let total: f32 = ch.iter().sum();
        let ratios = CHANNEL_NAMES
            .iter()
            .zip(ch.iter())
            .filter(|(_, &v)| v > 0.0001)
            .map(|(&cname, &v)| (cname, if total > 0.0 { v / total } else { 0.0 }))
            .collect();
        jars.push(ExportedJar {
            slot: slot + 1,
            name: name.clone(),
            hex,
            srgb,
            channels: *ch,
            ratios,
        });
    }

    let is_gpl = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gpl"));

    let content = if is_gpl {
        let mut out = String::from("GIMP Palette\nName: Pigment Studio\nColumns: 8\n#\n");
        for jar in &jars {
            out.push_str(&format!(
                "{:3} {:3} {:3}\t{}\n",
                jar.srgb[0], jar.srgb[1], jar.srgb[2], jar.name
            ));
        }
        out
    } else {
        serde_json::to_string_pretty(&ExportedPalette {
            format: "pigment-studio-palette-v1",
            jars,
        })
        .map_err(|e| e.to_string())?
    };

    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    std::io::Write::write_all(file.as_file_mut(), content.as_bytes()).map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_png_sized(
    path: &std::path::Path,
    pixels: &[u8],
    dims: CanvasDims,
    is_srgb: bool,
) -> Result<(), String> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    encode_png(file.as_file_mut(), pixels, dims, is_srgb)?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Writes RGBA bytes as an 8-bit PNG.
pub fn encode_png(
    target: impl std::io::Write,
    pixels: &[u8],
    dims: CanvasDims,
    is_srgb: bool,
) -> Result<(), String> {
    let mut png = png::Encoder::new(target, dims.width, dims.height);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    if is_srgb {
        png.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
    }
    let mut writer = png.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

/// Channels kept when writing a 16-bit PNG from RGBA samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PngChannels {
    /// One channel, taken from red.
    Gray,
    Rgb,
    Rgba,
}

/// Writes RGBA samples as a 16-bit PNG. PNG stores 16-bit samples big-endian.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_png16_sized(
    path: &std::path::Path,
    pixels: &[u16],
    dims: CanvasDims,
    is_srgb: bool,
) -> Result<(), String> {
    write_png16_channels(path, pixels, dims, PngChannels::Rgba, is_srgb)
}

/// Writes the chosen channels of RGBA samples as a 16-bit PNG.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_png16_channels(
    path: &std::path::Path,
    pixels: &[u16],
    dims: CanvasDims,
    channels: PngChannels,
    is_srgb: bool,
) -> Result<(), String> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    let mut png = png::Encoder::new(file.as_file_mut(), dims.width, dims.height);
    png.set_color(match channels {
        PngChannels::Gray => png::ColorType::Grayscale,
        PngChannels::Rgb => png::ColorType::Rgb,
        PngChannels::Rgba => png::ColorType::Rgba,
    });
    png.set_depth(png::BitDepth::Sixteen);
    if is_srgb {
        png.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
    }
    let mut writer = png.write_header().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = pixels
        .chunks_exact(4)
        .flat_map(|texel| match channels {
            PngChannels::Gray => &texel[..1],
            PngChannels::Rgb => &texel[..3],
            PngChannels::Rgba => texel,
        })
        .flat_map(|sample| sample.to_be_bytes())
        .collect();
    writer.write_image_data(&bytes).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Builds every pipeline of the app, including those that are normally built on first use.
#[cfg(not(target_arch = "wasm32"))]
pub fn compile_everything(device: &wgpu::Device) {
    PaintGpu::new(device);
    Export16::new(device);
    crate::lens::Lens::new(device);
    crate::plates::onion::compile(device);
    egui_wgpu::Renderer::new(device, wgpu::TextureFormat::Bgra8Unorm, None, 1, false);
}

pub async fn device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Device, wgpu::Queue, wgpu::Adapter), String> {
    device_with_options(instance, surface, false).await
}

pub(crate) async fn device_with_options(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    profiling: bool,
) -> Result<(wgpu::Device, wgpu::Queue, wgpu::Adapter), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
        })
        .await
        .ok_or("No Direct3D 12 adapter found. Check your GPU driver.")?;
    let adapter_limits = adapter.limits();
    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                label: Some("Pigment GPU"),
                required_features: if profiling {
                    adapter.features()
                        & (wgpu::Features::TIMESTAMP_QUERY
                            | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
                } else {
                    wgpu::Features::empty()
                },
                required_limits: wgpu::Limits {
                    max_storage_buffers_per_shader_stage: 12
                        .min(adapter_limits.max_storage_buffers_per_shader_stage),
                    max_buffer_size: adapter_limits.max_buffer_size.min(2 * 1024 * 1024 * 1024),
                    max_storage_buffer_binding_size: adapter_limits
                        .max_storage_buffer_binding_size
                        .min(1024 * 1024 * 1024),
                    max_texture_dimension_2d: adapter_limits.max_texture_dimension_2d.min(8192),
                    ..Default::default()
                },
                ..Default::default()
            },
            None,
        )
        .await
        .map_err(|e| format!("Could not start Direct3D 12. Check your GPU driver. {e}"))?;
    Ok((device, queue, adapter))
}

#[cfg(any(test, target_arch = "wasm32"))]
fn oil_only_shader() -> String {
    let mut omitted = 0;
    let source = pigment_engine::PAINT_WGSL
        .lines()
        .filter(|line| {
            let keep = !line.contains("ink_step") && !line.contains("paint_step");
            if !keep {
                omitted += 1;
            }
            keep
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(omitted, 6, "Review flow scratch accesses in paint.wgsl");
    source
}

#[test]
fn web_oil_shader_uses_eight_storage_buffers() {
    assert_eq!(oil_only_shader().matches("var<storage,").count(), 8);
}
