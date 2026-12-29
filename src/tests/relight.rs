use super::*;
use sha2::{Digest, Sha256};

/// Time complete, synchronized display passes without readback in the timed section.
#[test]
#[ignore = "DX12 timing probe, run alone"]
fn dx12_relight_benchmark() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(1024, 1024));
    rig.paint.lighting.enabled = true;
    let shade = [Command::Dab(Dab::operation(
        rig.paint.dims.canvas_bounds(),
        1,
    ))];
    for (scene, side) in [("sparse", 2), ("dense", 16)] {
        for y in 0..side {
            let mut row = Vec::new();
            for x in 0..side {
                for _ in 0..2 {
                    row.push(Command::Service(
                        Brush::Round,
                        BrushService::Load((x + y) % 8),
                    ));
                }
                row.push(Command::Dab(Dab::new(
                    egui::pos2((32 + x * 64) as f32, (32 + y * 64) as f32),
                    44.,
                    1.,
                    Surface::Canvas,
                    Brush::Round,
                    0.,
                )));
            }
            rig.canvas(&row);
        }
        let mut times = [vec![], vec![], vec![]];
        for i in 0..36 {
            for j in 0..3 {
                let mode = (i + j) % 3;
                rig.paint.neural_gloss = mode != 0;
                rig.paint.reflection_only = mode == 2;
                rig.paint.lighting.light_angle_deg = (i * 10) as f32;
                let start = std::time::Instant::now();
                let mut encoder = rig.device.create_command_encoder(&Default::default());
                rig.paint
                    .encode(&rig.device, &rig.queue, &mut encoder, &shade);
                rig.queue.submit([encoder.finish()]);
                let _ = rig.device.poll(wgpu::Maintain::Wait);
                if i >= 4 {
                    times[mode].push(start.elapsed().as_secs_f64() * 1000.);
                }
            }
        }
        for (mode, t) in times.iter_mut().enumerate() {
            t.sort_by(f64::total_cmp);
            rig.paint.neural_gloss = mode != 0;
            rig.paint.reflection_only = mode == 2;
            let image = rig.canvas(&shade);
            eprintln!(
                "{scene} mode={mode} median={:.3} p95={:.3} ms {:x}",
                (t[15] + t[16]) * 0.5,
                t[30],
                Sha256::digest(&image)
            );
            if let Some(dir) = std::env::var_os("PIGMENT_PROBE_DIR") {
                gpu::write_png_sized(
                    &std::path::PathBuf::from(dir).join(format!("{scene}-{mode}.png")),
                    &image,
                    rig.paint.dims,
                    true,
                )
                .unwrap();
            }
        }
    }
}

/// Compare the shipping WGSL to the original four-unit ReLU network at the
/// production input (combined film mass, zero separate dry channel).
#[test]
fn dx12_neural_gloss_reference() {
    let (device, queue, _) = pollster::block_on(gpu::device(&instance(), None)).unwrap();
    let source = String::from(pigment_engine::PAINT_WGSL)
        + r#"
@group(0) @binding(12) var<storage,read_write> probe: array<vec2<f32>>;
@compute @workgroup_size(8,8)
fn probe_gloss(@builtin(global_invocation_id) id: vec3<u32>) {
    probe[id.y*64u+id.x] = neural_gloss(f32(id.x)/32.0, 0.0, f32(id.y)/63.0);
}
"#;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Gloss calibration"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("probe_gloss"),
        compilation_options: Default::default(),
        cache: None,
    });
    use wgpu::BufferUsages as Usage;
    let size = 64 * 64 * 8;
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let output = buffer(Usage::STORAGE | Usage::COPY_SRC);
    let read = buffer(Usage::MAP_READ | Usage::COPY_DST);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 12,
            resource: output.as_entire_binding(),
        }],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(8, 8, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &read, 0, size);
    queue.submit([encoder.finish()]);
    let mut worst = 0.0f32;
    for (i, pair) in pixels(&read, &device).chunks_exact(8).enumerate() {
        let mass = ((i % 64) as f32 / 32.).min(1.);
        let slope = 1. - (i / 64) as f32 / 63.;
        let h = (mass - 0.25).max(0.);
        let reference = [
            0.85 * (2. * mass) - 0.3 * h,
            0.18 * (2. * mass) - 0.15 * (2. * slope) + 0.15 * h + 0.15,
        ];
        for (raw, expected) in pair.chunks_exact(4).zip(reference) {
            let value = f32::from_le_bytes(raw.try_into().unwrap());
            assert!(value.is_finite());
            worst = worst.max((value - expected).abs());
        }
    }
    eprintln!("4096 gloss inputs: max absolute error {worst}");
    assert!(worst < 1e-6);
}
