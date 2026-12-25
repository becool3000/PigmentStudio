//! Lays sheets of paint enlarged and shifted, as a camera sees them.

use crate::{
    camera::Place,
    gpu::{CanvasDims, Film, Ground},
};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Job {
    sheet: [i32; 4],
    part: [u32; 4],
    from: [f32; 2],
    to: [f32; 2],
    scale: f32,
    from_stride: u32,
    to_stride: u32,
    stretch: u32,
}

/// What lies on a plate.
#[derive(Clone)]
pub enum Sheet {
    /// Wet paint. The board goes on past its edge, and glass is clear there.
    Film {
        film: Arc<Film>,
        offset: [i32; 2],
        is_board: bool,
    },
    Ground(Ground),
    Sketch(wgpu::Buffer),
}

/// The layers of the canvas that shows the picture.
pub struct Onto<'a> {
    pub dims: CanvasDims,
    pub canvas: &'a wgpu::Buffer,
    pub dry_canvas: &'a wgpu::Buffer,
    pub dry_substrate: &'a wgpu::Buffer,
    pub sketch: &'a wgpu::Buffer,
}

pub struct Lens {
    device: wgpu::Device,
    film: wgpu::ComputePipeline,
    ground: wgpu::ComputePipeline,
    sketch: wgpu::ComputePipeline,
}

impl Lens {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("lens.wgsl"));
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            device: device.clone(),
            film: pipeline("lay_film"),
            ground: pipeline("lay_ground"),
            sketch: pipeline("lay_sketch"),
        }
    }

    /// Fills a `part` of the picture. The canvas has to be dry there.
    pub fn lay(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        sheet: &Sheet,
        place: Place,
        part: [u32; 4],
        onto: &Onto<'_>,
    ) {
        let dims = onto.dims;
        let whole = dims.canvas_bounds().map(|value| value as i32);
        let (pipeline, bounds, from_stride, stretch, buffers) = match sheet {
            Sheet::Film {
                film,
                offset,
                is_board,
            } => {
                let [left, top, width, height] = film.bounds().map(|value| value as i32);
                (
                    &self.film,
                    [left + offset[0], top + offset[1], width, height],
                    film.stride(),
                    u32::from(*is_board),
                    vec![film.buffer(), onto.canvas],
                )
            }
            Sheet::Ground(ground) => (
                &self.ground,
                whole,
                dims.width,
                1,
                vec![
                    &ground.dry_canvas,
                    onto.dry_canvas,
                    &ground.dry_substrate,
                    onto.dry_substrate,
                ],
            ),
            Sheet::Sketch(sketch) => (
                &self.sketch,
                whole,
                dims.width,
                1,
                vec![sketch, onto.sketch],
            ),
        };
        let to_stride = match sheet {
            Sheet::Film { .. } => dims.atlas_width(),
            _ => dims.width,
        };
        let job = Job {
            sheet: bounds,
            part,
            from: place.from,
            to: place.to,
            scale: place.scale,
            from_stride,
            to_stride,
            stretch,
        };
        let job = (self.device).create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Lens settings"),
            contents: bytemuck::bytes_of(&job),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let entries: Vec<_> = (0..)
            .zip(std::iter::once(&job).chain(buffers))
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Lens"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(part[2].div_ceil(8), part[3].div_ceil(8), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::naga;

    #[test]
    fn the_shader_is_valid_and_its_settings_match() {
        let module = naga::front::wgsl::parse_str(include_str!("lens.wgsl"))
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string("")));
        let all = naga::valid::ValidationFlags::all();
        naga::valid::Validator::new(all, Default::default())
            .validate(&module)
            .unwrap();
        let (_, job) = (module.types.iter())
            .find(|(_, kind)| kind.name.as_deref() == Some("Job"))
            .unwrap();
        let size = job.inner.size(module.to_ctx());
        assert_eq!(size as usize, size_of::<Job>());
    }
}
