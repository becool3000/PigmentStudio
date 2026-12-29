//! Shows a part of the paint atlas on an HTML canvas, one canvas pixel per painted pixel.

use crate::gpu::PaintGpu;
use std::collections::HashMap;

const SHADER: &str = "
@group(0) @binding(0) var atlas: texture_2d<f32>;
override left: i32 = 0;
override top: i32 = 0;

@vertex
fn cover(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn show(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(atlas, vec2<i32>(at.xy) + vec2<i32>(left, top), 0).rgb, 1.0);
}
";

pub struct Screen {
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
}

impl Screen {
    /// `part` is the left, top, width and height of what to show.
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        paint: &mut PaintGpu,
        [left, top, width, height]: [u32; 4],
    ) -> Self {
        let capabilities = surface.get_capabilities(adapter);
        let stored = capabilities.formats[0];
        // The atlas decodes sRGB when it is read, so the canvas has to encode it again.
        let format = stored.add_srgb_suffix();
        surface.configure(
            device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: stored,
                width,
                height,
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 1,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: vec![format],
            },
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Screen"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let corner = HashMap::from([
            ("left".to_owned(), f64::from(left)),
            ("top".to_owned(), f64::from(top)),
        ]);
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Screen"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("cover"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("show"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &corner,
                    ..Default::default()
                },
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Screen"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&paint.display_view()),
            }],
        });
        Self {
            surface,
            format,
            pipeline,
            bindings,
        }
    }

    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder) -> Result<(), String> {
        let frame = self
            .surface
            .get_current_texture()
            .map_err(|error| error.to_string())?;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.format),
            ..Default::default()
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.draw(0..3, 0..1);
        // The browser presents the frame by itself once the encoder is submitted.
        Ok(())
    }
}
