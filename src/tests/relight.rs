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
        let mut times = [vec![], vec![]];
        for i in 0..36 {
            for mode in [i % 2, 1 - i % 2] {
                rig.paint.neural_gloss = mode == 1;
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
            rig.paint.neural_gloss = mode == 1;
            let image = rig.canvas(&shade);
            eprintln!(
                "{scene} neural={mode} median={:.3} p95={:.3} ms {:x}",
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
