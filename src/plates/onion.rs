//! Onion skin: the drawings before and after the shown one as faint tracings.
//!
//! The tracing lies over the picture on the screen. It is never part of the paint, of an
//! export or of a capture that doesn't ask for it.

use super::{Drawing, Laid, PerPlate, Plates};
use crate::gpu::{CanvasDims, PaintGpu};
use bytemuck::{Pod, Zeroable};
use std::sync::OnceLock;
use wgpu::util::DeviceExt;

/// Slots of the tracings, as in the shader. Slot 1 holds the drawing after this one.
const BEFORE: usize = 0;
const HERE: usize = 2;
const SCREEN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const CAPTURE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Trace {
    film: [i32; 4],
    part: [u32; 4],
    stride: u32,
    slot: u32,
    first: u32,
    canvas: [u32; 2],
    padding: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Look {
    canvas: [u32; 2],
    shown: u32,
    padding: u32,
    origin: [u32; 2],
    more_padding: [u32; 2],
}

pub(super) struct Onion {
    dims: CanvasDims,
    /// Four bytes for every pixel of the canvas and each of the three drawings.
    marks: wgpu::Buffer,
    pub(super) texture: wgpu::Texture,
    /// One bit for each traced drawing.
    shown: u32,
    trace: wgpu::ComputePipeline,
    shader: wgpu::ShaderModule,
    screen: wgpu::RenderPipeline,
    /// Only agents need this one, so it is made for their first capture.
    capture: OnceLock<wgpu::RenderPipeline>,
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    entry_point: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry_point),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("cover"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn uniform<T: Pod>(device: &wgpu::Device, value: T) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Onion skin settings"),
        contents: bytemuck::bytes_of(&value),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffers: &[&wgpu::Buffer],
) -> wgpu::BindGroup {
    let entries: Vec<_> = (0..)
        .zip(buffers)
        .map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Onion skin"),
        layout,
        entries: &entries,
    })
}

fn target(
    device: &wgpu::Device,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Onion skin"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

fn for_capture(device: &wgpu::Device, shader: &wgpu::ShaderModule) -> wgpu::RenderPipeline {
    let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    pipeline(device, shader, "for_capture", CAPTURE, over)
}

/// Builds the pipelines without tracing anything.
pub fn compile(device: &wgpu::Device) {
    for_capture(device, &Onion::new(device, CanvasDims::default()).shader);
}

impl Onion {
    fn new(device: &wgpu::Device, dims: CanvasDims) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("onion.wgsl"));
        Self {
            dims,
            marks: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Onion skin tracings"),
                size: u64::from(dims.width) * u64::from(dims.height) * 12,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            texture: target(
                device,
                [dims.width, dims.height],
                SCREEN,
                wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            shown: 0,
            trace: device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("trace"),
                layout: None,
                module: &shader,
                entry_point: Some("trace"),
                compilation_options: Default::default(),
                cache: None,
            }),
            screen: pipeline(device, &shader, "for_screen", SCREEN, None),
            capture: OnceLock::new(),
            shader,
        }
    }

    /// Traces a part of a drawing. The pictures need [`Onion::draw`] after this.
    fn trace(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        slot: usize,
        films: &[Laid],
        part: [u32; 4],
    ) {
        self.shown &= !(1 << slot);
        self.shown |= u32::from(!films.is_empty()) << slot;
        for (index, (film, offset)) in films.iter().enumerate() {
            let [left, top, width, height] = film.bounds().map(|value| value as i32);
            let job = uniform(
                device,
                Trace {
                    film: [left + offset[0], top + offset[1], width, height],
                    part,
                    stride: film.stride(),
                    slot: slot as u32,
                    first: u32::from(index == 0),
                    canvas: [self.dims.width, self.dims.height],
                    padding: [0; 3],
                },
            );
            let layout = self.trace.get_bind_group_layout(0);
            let group = bind(device, &layout, &[&job, film.buffer(), &self.marks]);
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.trace);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(part[2].div_ceil(8), part[3].div_ceil(8), 1);
        }
    }

    fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        to: &wgpu::Texture,
        origin: [u32; 2],
        part: [u32; 4],
    ) {
        let look = uniform(
            device,
            Look {
                canvas: [self.dims.width, self.dims.height],
                shown: self.shown,
                padding: 0,
                origin,
                more_padding: [0; 2],
            },
        );
        let layout = pipeline.get_bind_group_layout(0);
        let group = bind(device, &layout, &[&look, &self.marks]);
        let view = to.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Onion skin"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        let [x, y, width, height] = part;
        pass.set_scissor_rect(x, y, width, height);
        pass.draw(0..3, 0..1);
    }
}

/// The part with the pixels next to it, because their lines depend on it.
fn with_edge([x, y, width, height]: [u32; 4], dims: CanvasDims) -> [u32; 4] {
    let (left, top) = (x.saturating_sub(1), y.saturating_sub(1));
    let right = (x + width + 1).min(dims.width);
    let bottom = (y + height + 1).min(dims.height);
    [left, top, right - left, bottom - top]
}

impl<E: PerPlate> Plates<E> {
    /// Turns the tracing on or off for the next [`Plates::refresh`].
    pub fn show_onion(&mut self, on: bool) {
        self.onion_is_old |= on && !self.onion_on;
        self.onion_on = on;
    }

    /// The tracing to lay over the canvas, if there is one.
    pub fn onion_skin(&self) -> Option<&wgpu::Texture> {
        let shown = self.onion_on && !self.shows_camera();
        let onion = self.onion.as_ref().filter(|_| shown)?;
        self.neighbors().map(|_| &onion.texture)
    }

    /// The drawing before the shown one, the one after it if that is another one, and the
    /// shown one itself. The drawings of a plate repeat, so the last comes before the first.
    fn neighbors(&self) -> Option<[Option<&Drawing<E>>; 3]> {
        let plate = &self.list[self.active];
        let count = plate.drawings.len();
        if !plate.visible || count < 2 {
            return None;
        }
        let here = plate.at(self.shown_frame());
        let before = (here + count - 1) % count;
        let after = Some((here + 1) % count).filter(|after| *after != before);
        Some([Some(before), after, Some(here)].map(|index| Some(&plate.drawings[index?])))
    }

    /// Brings the tracing up to date. `part` is what changed on the canvas, and `all` says
    /// that other drawings are its neighbors now.
    pub(super) fn trace_onion(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        paint: &PaintGpu,
        part: Option<[u32; 4]>,
        all: bool,
    ) {
        // Tracings belong to the painting and not to what the camera sees.
        if !self.onion_on || self.shows_camera() {
            self.onion_is_old |= self.onion_on;
            return;
        }
        let all = all || std::mem::take(&mut self.onion_is_old);
        let mut onion = self
            .onion
            .take()
            .unwrap_or_else(|| Onion::new(device, paint.dims));
        let whole = paint.dims.canvas_bounds();
        let part = if all { Some(whole) } else { part };
        if let (Some(part), Some(neighbors)) = (part, self.neighbors()) {
            let plate = &self.list[self.active];
            let slots = if all { BEFORE..=HERE } else { HERE..=HERE };
            for slot in slots {
                let films = neighbors[slot]
                    .map(|drawing| plate.films(drawing, paint).0)
                    .unwrap_or_default();
                onion.trace(device, encoder, slot, &films, part);
            }
            let part = with_edge(part, paint.dims);
            let (pipeline, texture) = (&onion.screen, &onion.texture);
            onion.draw(device, encoder, pipeline, texture, [0, 0], part);
        }
        self.onion = Some(onion);
    }

    /// Copies a part of the shown stack for reading, with the tracing over it.
    pub fn capture_onion(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        paint: &mut PaintGpu,
        [x, y, width, height]: [u32; 4],
    ) -> Result<wgpu::Buffer, String> {
        if self.neighbors().is_none() {
            return Err(
                "onion needs a visible glass plate with at least two drawings. \
                        Select one first."
                    .into(),
            );
        }
        let before = self.onion_on;
        self.show_onion(true);
        let picture = target(
            device,
            [width, height],
            CAPTURE,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        self.show_now(device, queue, paint)
            .copy_picture(&mut encoder, [x, y], &picture);
        self.show_onion(before);
        let onion = self.onion.as_ref().expect("the tracing was just drawn");
        let capture = (onion.capture).get_or_init(|| for_capture(device, &onion.shader));
        let part = [0, 0, width, height];
        onion.draw(device, &mut encoder, capture, &picture, [x, y], part);
        let dims = CanvasDims { width, height };
        let buffer = PaintGpu::read_texture(device, &mut encoder, &picture, [0, 0], dims);
        queue.submit([encoder.finish()]);
        Ok(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_match_the_shader() {
        // Uniform structures round up to 16 bytes, and vec2 starts at a multiple of 8.
        assert_eq!(size_of::<Trace>(), 64);
        assert_eq!(size_of::<Look>(), 32);
        assert_eq!((BEFORE, HERE), (0, 2));
    }

    #[test]
    fn edges_stay_on_the_canvas() {
        let dims = CanvasDims::new(256, 192);
        assert_eq!(with_edge([0, 5, 10, 10], dims), [0, 4, 11, 12]);
        assert_eq!(with_edge(dims.canvas_bounds(), dims), dims.canvas_bounds());
    }
}
