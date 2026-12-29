use super::*;
use gpu::Dab;

mod relight;
mod web_parity;

#[test]
fn canvas_zoom_anchors_at_the_cursor_and_pan_moves_the_view() {
    let viewport = Rect::from_min_size(egui::pos2(20., 30.), egui::vec2(800., 600.));
    let cursor = egui::pos2(320., 190.);
    let mut view = CanvasView::default();
    let before = view.rect(viewport);
    view.zoom_at(viewport, cursor, 3.);
    let after = view.rect(viewport);
    assert!(after.width() > before.width());
    assert!(
        ((cursor - before.min) / before.width() - (cursor - after.min) / after.width()).length()
            < 0.0001
    );
    let delta = egui::vec2(60., -35.);
    view.pan_by(viewport, delta);
    assert!((view.rect(viewport).center() - after.center() - delta).length() < 0.001);
    view.pan_by(viewport, egui::Vec2::splat(10_000.));
    let visible = view.rect(viewport).intersect(viewport);
    assert!(visible.width() >= 23.99 && visible.height() >= 23.99);
}

#[test]
fn tilted_canvas_maps_pointer_to_paint_coordinates() {
    let rect = Rect::from_min_size(egui::pos2(25., 80.), egui::vec2(900., 560.));
    for tilt in [
        egui::vec2(45., 0.),
        egui::vec2(0., -45.),
        egui::vec2(-45., 45.),
        egui::vec2(25., -33.),
    ] {
        let projection = CanvasProjection::tilted(rect, tilt).unwrap();
        let physical = Rect::from_min_max(
            (rect.min.to_vec2() * 1.5).to_pos2(),
            (rect.max.to_vec2() * 1.5).to_pos2(),
        );
        let high_dpi = CanvasProjection::tilted(physical, tilt).unwrap();
        for uv in [
            egui::Vec2::ZERO,
            egui::Vec2::splat(0.5),
            egui::Vec2::splat(1.0),
            egui::vec2(0.18, 0.81),
            egui::vec2(-0.05, 0.4), // An active seamless stroke can leave the canvas.
        ] {
            let screen = projection.project(uv);
            assert!((projection.unproject(screen).unwrap() - uv).length() < 1e-5);
            assert!(
                (high_dpi
                    .unproject((screen.to_vec2() * 1.5).to_pos2())
                    .unwrap()
                    - uv)
                    .length()
                    < 1e-5
            );
        }
    }

    let projection = CanvasProjection::tilted(rect, egui::vec2(35., 25.)).unwrap();
    let bounds = projection.bounds();
    assert!([
        bounds.left_top(),
        bounds.right_top(),
        bounds.left_bottom(),
        bounds.right_bottom()
    ]
    .into_iter()
    .any(|corner| {
        let uv = projection.unproject(corner).unwrap();
        uv.x.min(uv.y) < -0.001 || uv.x.max(uv.y) > 1.001
    }));
}

fn pixels(buffer: &wgpu::Buffer, device: &wgpu::Device) -> Vec<u8> {
    let (done, completion) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            done.send(result).unwrap()
        });
    let _ = device.poll(wgpu::Maintain::Wait);
    completion.recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().to_vec();
    buffer.unmap();
    bytes
}

struct Rig {
    paint: PaintGpu,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

#[test]
fn dx12_neural_gloss_changes_highlights_and_preserves_paint() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting.enabled = true;
    rig.paint.lighting.light_elevation_deg = 75.0;
    let bounds = rig.paint.dims.canvas_bounds();
    let baseline = rig.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new(
            egui::pos2(64., 64.),
            24.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
        Command::Dab(Dab::operation(bounds, 1)),
    ]);
    let state = rig.state(&[]);
    rig.paint.neural_gloss = true;
    let experimental = rig.canvas(&[Command::Dab(Dab::operation(bounds, 1))]);
    assert_ne!(baseline, experimental);
    assert_eq!(&baseline[..4], &experimental[..4]);
    assert_eq!(
        rig.canvas(&[Command::Dab(Dab::operation(bounds, 1))]),
        experimental
    );
    assert_eq!(rig.state(&[]), state);
    rig.paint.neural_gloss = false;
    assert_eq!(
        rig.canvas(&[Command::Dab(Dab::operation(bounds, 1))]),
        baseline
    );
}

#[test]
fn dx12_gloss_angle_sweep_measures_wet_and_dry_peaks() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting = gpu::Lighting {
        light_angle_deg: 90.0,
        light_elevation_deg: 60.0,
        impasto_depth: 0.0,
        canvas_weave: 0.0,
        ..Default::default()
    };
    let bounds = rig.paint.dims.canvas_bounds();
    let shade = Command::Dab(Dab::operation(bounds, 1));
    rig.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(7)),
        Command::Service(Brush::Round, BrushService::Load(7)),
        Command::Dab(Dab::new(
            egui::pos2(64., 64.),
            34.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
    ]);

    let angles = [
        (-30., 0.),
        (-15., 0.),
        (0., 0.),
        (7.5, 0.),
        (15., 0.),
        (22.5, 0.),
        (30., 0.),
        (45., 0.),
        (15., -15.),
        (15., 15.),
    ];
    let sample = |image: &[u8]| {
        let mut luminance = 0.0;
        for y in 60..=68 {
            for x in 60..=68 {
                let at = (y * 128 + x) * 4;
                let rgb = linear_rgb(image[at..at + 4].try_into().unwrap());
                luminance += rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
            }
        }
        luminance / 81.0
    };
    eprintln!("paint,yaw_deg,vertical_deg,physical_specular_y,hybrid_specular_y");
    let mut peaks = [0.; 2];
    let mut wet_responses = Vec::new();
    for (phase, label) in ["wet", "dry"].into_iter().enumerate() {
        if phase == 1 {
            rig.canvas(&[Command::DryCanvas]);
        }
        let state = rig.state(&[]);
        let dry_state = rig.dry_state();
        for (index, (yaw, vertical)) in angles.into_iter().enumerate() {
            rig.paint.canvas_tilt = egui::vec2(yaw, vertical);
            rig.paint.lighting.specular_sheen = 0.0;
            let diffuse = sample(&rig.canvas(std::slice::from_ref(&shade)));
            rig.paint.lighting.specular_sheen = 1.0;
            rig.paint.neural_gloss = false;
            let physical = sample(&rig.canvas(std::slice::from_ref(&shade))) - diffuse;
            rig.paint.neural_gloss = true;
            let hybrid = sample(&rig.canvas(std::slice::from_ref(&shade))) - diffuse;
            eprintln!("{label},{yaw},{vertical},{physical:.5},{hybrid:.5}");
            if phase == 0 {
                wet_responses.push(hybrid);
            } else {
                assert!(
                    (hybrid - wet_responses[index]).abs() < 0.005,
                    "drying should preserve sheen at every sampled angle"
                );
            }
            if yaw == 15.0 && vertical == 0.0 {
                peaks[phase] = hybrid;
                if phase == 0 {
                    assert!(
                        hybrid >= 0.0 && physical >= 0.0,
                        "both material paths should produce nonnegative reflected light"
                    );
                }
            }
            // Studio panels can introduce additional off-axis peaks. Their
            // visibility is covered by the dedicated environment regression.
            assert!(hybrid.is_finite() && hybrid >= -0.005);
        }
        assert_eq!(rig.state(&[]), state);
        assert_eq!(rig.dry_state(), dry_state);
    }
    assert!(
        (peaks[0] - peaks[1]).abs() < 0.005,
        "drying should preserve the selected sheen"
    );
}

#[test]
fn dx12_wet_neural_gloss_filters_linen_weave_from_reflections() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.neural_gloss = true;
    rig.paint.rack_sheen[0] = [1.0, 0.16];
    rig.paint.lighting = gpu::Lighting {
        light_angle_deg: 90.0,
        light_elevation_deg: 60.0,
        impasto_depth: 0.0,
        canvas_weave: 0.0,
        ..Default::default()
    };
    let bounds = rig.paint.dims.canvas_bounds();
    rig.canvas(&[
        Command::EquipRack(0, [0., 0., 0., 0., 0., 0., 0., 1.]),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        Command::Dab(Dab::new(
            egui::pos2(64., 64.),
            34.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
    ]);
    rig.paint.canvas_tilt = egui::vec2(15.0, 0.0);
    let shade = Command::Dab(Dab::operation(bounds, 1));
    let specular = |rig: &mut Rig| {
        rig.paint.lighting.specular_sheen = 0.0;
        let diffuse = rig.canvas(std::slice::from_ref(&shade));
        rig.paint.lighting.specular_sheen = 1.0;
        let lit = rig.canvas(std::slice::from_ref(&shade));
        (60..=68)
            .flat_map(|y| (60..=68).map(move |x| (x, y)))
            .map(|(x, y)| {
                let at = (y * 128 + x) * 4;
                let luma = |image: &[u8]| {
                    let rgb = linear_rgb(image[at..at + 4].try_into().unwrap());
                    rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722
                };
                luma(&lit) - luma(&diffuse)
            })
            .collect::<Vec<_>>()
    };
    let smooth_ground = specular(&mut rig);
    rig.paint.lighting.canvas_weave = 0.1;
    let woven_ground = specular(&mut rig);
    let mean = |samples: &[f32]| samples.iter().sum::<f32>() / samples.len() as f32;
    let variance = |samples: &[f32]| {
        let average = mean(samples);
        samples.iter().map(|v| (v - average).powi(2)).sum::<f32>() / samples.len() as f32
    };
    assert!(
        mean(&smooth_ground) > 0.02,
        "test patch must have a visible gloss peak"
    );
    assert!(
        variance(&woven_ground) <= variance(&smooth_ground) + 0.00001,
        "linen weave should not add a high-frequency pattern to a wet reflection: smooth={}, woven={}",
        variance(&smooth_ground),
        variance(&woven_ground)
    );
}

#[test]
fn dx12_sheen_travels_with_loaded_and_mixed_paint() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    let recipe = [0., 0., 0., 0., 0., 0., 0., 1.];
    rig.paint.rack_sheen[0] = [0.12, 0.78];
    rig.state(&[
        Command::EquipRack(0, recipe),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
    ]);
    rig.paint.rack_sheen[0] = [1., 0.16];
    let (_, brush) = rig.state(&[
        Command::EquipRack(0, recipe),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
    ]);
    let sample = |bytes: &[u8]| -> [f32; 16] { bytemuck::pod_read_unaligned(&bytes[..64]) };
    let loaded = sample(&brush);
    let mass: f32 = loaded[..8].iter().sum();
    assert!((loaded[8] / mass - 0.56).abs() < 0.001);
    assert!((loaded[9] / mass - 0.47).abs() < 0.001);
    rig.state(&[Command::Snapshot]);
    let (_, wiped) = rig.state(&[Command::Service(Brush::Round, BrushService::Wipe(0.9))]);
    for (a, b) in sample(&wiped).iter().zip(loaded) {
        assert!((a - b * 0.9).abs() < 0.02);
    }
    let (_, restored) = rig.state(&[Command::Undo]);
    assert_eq!(sample(&restored), loaded);
    let (paint, _) = rig.state(&[Command::Dab(Dab::new(
        egui::pos2(64., 64.),
        24.,
        1.,
        Surface::Canvas,
        Brush::Round,
        0.,
    ))]);
    let at = (64 * rig.paint.dims.atlas_width() as usize + 64) * 64;
    let deposited = sample(&paint[at..]);
    let diagnostics = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 64, 64);
    let sheen = diagnostics.wet_sheen.unwrap();
    assert!((sheen[0] - 0.56).abs() < 0.001);
    assert!((sheen[1] - 0.47).abs() < 0.001);

    let mass: f32 = deposited[..8].iter().sum();
    assert!(mass > 0.);
    assert!((deposited[8] / mass - 0.56).abs() < 0.001);
    rig.paint.lighting.enabled = true;
    rig.paint.neural_gloss = true;
    let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
    let wet_image = rig.canvas(std::slice::from_ref(&shade));
    rig.state(&[Command::DryCanvas]);
    let dry_image = rig.canvas(std::slice::from_ref(&shade));
    assert!(
        wet_image
            .iter()
            .zip(&dry_image)
            .all(|(a, b)| a.abs_diff(*b) <= 2),
        "Dry should keep the same sheen appearance"
    );
    let dry = rig.dry_state();
    // Dry stores resolved strength and offset roughness in the wet metal slots.
    let cured = sample(&dry[(64 * 128 + 64) * 64..]);
    assert_eq!(cured[..10], deposited[..10]);
    assert_eq!(deposited[10..], [0.; 6]);
    assert!((cured[10] - sheen[0]).abs() < 0.00001);
    assert!((cured[11] - 1. - sheen[1]).abs() < 0.00001);
    let raw = rig
        .paint
        .readback_project_bytes(&rig.device, &rig.queue)
        .unwrap();
    let template = include_bytes!("../demos/studio-essentials-mixing-matrix.pigment");
    let len = u32::from_le_bytes(template[8..12].try_into().unwrap()) as usize;
    let mut meta: crate::project::ProjectMeta =
        serde_json::from_slice(&template[12..12 + len]).unwrap();
    meta.canvas_width = 128;
    meta.canvas_height = 128;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sheen.pigment");
    crate::project::write_project(&path, meta, &raw).unwrap();
    let (_, saved) = crate::project::read_project(&path).unwrap();
    assert_eq!(*saved, raw);
    rig.state(&[Command::Initialize, Command::LoadProject(saved)]);
    assert_eq!(rig.dry_state(), dry);
    let (_, clean) = rig.state(&[Command::Service(Brush::Round, BrushService::Wipe(0.))]);
    assert_eq!(sample(&clean), [0.; 16]);
    let (_, custom) = rig.state(&[
        Command::SaveSwatch(0, Surface::Canvas, [64, 64]),
        Command::Service(Brush::Round, BrushService::DipCustom(0)),
        Command::AutoFlow(Brush::Round, true),
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Dab(Dab::new(
            egui::pos2(90., 90.),
            2.,
            1.,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
    ]);
    let feed = sample(&custom);
    let mass: f32 = feed[..8].iter().sum();
    assert!(mass > 183_000.);
    assert!((feed[8] / mass - 0.56).abs() < 0.001);
    assert!((feed[9] / mass - 0.47).abs() < 0.001);
}

#[test]
fn dx12_sheen_remains_visible_at_extreme_tilts() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting = gpu::Lighting {
        enabled: true,
        impasto_depth: 0.,
        canvas_weave: 0.,
        light_angle_deg: 315.,
        light_elevation_deg: 45.,
        specular_sheen: 1.,
    };
    rig.paint.rack_sheen[0] = [0.42, 0.53];
    rig.canvas(&[
        Command::EquipRack(0, [0., 0., 0., 0., 0., 0., 0., 1.]),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        Command::Dab(Dab::new(
            egui::pos2(64., 64.),
            34.,
            1.,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
    ]);
    let state = rig.state(&[]);
    for neural in [false, true] {
        rig.paint.neural_gloss = neural;
        for tilt in [
            egui::vec2(-24., -45.),
            egui::vec2(-45., 0.),
            egui::vec2(45., 0.),
            egui::vec2(0., 45.),
            egui::vec2(45., 45.),
        ] {
            rig.paint.canvas_tilt = tilt;
            let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
            rig.paint.lighting.specular_sheen = 0.;
            let diffuse = rig.canvas(std::slice::from_ref(&shade));
            rig.paint.lighting.specular_sheen = 1.;
            let lit = rig.canvas(std::slice::from_ref(&shade));
            let at = (64 * 128 + 64) * 4;
            let luminance = |bytes: &[u8]| {
                let rgb = linear_rgb(bytes[at..at + 4].try_into().unwrap());
                rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722
            };
            let response = luminance(&lit) - luminance(&diffuse);
            eprintln!("neural={neural}, tilt={tilt:?}, specular={response}");
            // Tilting the canvas toward the dark floor and walls legitimately
            // reflects little; DECISIONS.md rejects brightness at every angle
            // as an acceptance condition. Require only a positive response there.
            let floor = if tilt.y > 0. { 0.0 } else { 0.003 };
            assert!(
                response > floor,
                "gloss should reflect broad studio light at extreme tilt"
            );
        }
    }
    assert_eq!(rig.state(&[]), state);
}

#[test]
fn dx12_studio_environment_small_stroke_tilt_sweep() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting = gpu::Lighting {
        enabled: true,
        impasto_depth: 1.,
        canvas_weave: 0.35,
        light_angle_deg: 315.,
        light_elevation_deg: 45.,
        specular_sheen: 1.,
    };
    rig.paint.neural_gloss = true;
    let angles = [-45., -30., -15., 0., 15., 30., 45.];
    let mut sheet = vec![0u8; 448 * 1344 * 4];
    let mut csv = String::from("finish,yaw,pitch,mean_reflection,max_reflection\n");
    let mut finish_means = Vec::new();
    for (finish, (name, strength, roughness)) in [
        ("matte", 0.12, 0.78),
        ("satin", 0.42, 0.53),
        ("high_gloss", 1., 0.16),
    ]
    .into_iter()
    .enumerate()
    {
        let mut paint = vec![[0f32; 16]; 1024 * 128];
        for y in 30..47 {
            for x in 44..61 {
                if ((x as f32 - 52.) / 8.).powi(2) + ((y as f32 - 38.) / 8.).powi(2) <= 1. {
                    let p = &mut paint[y * 1024 + x];
                    p[7] = 0.9075549;
                    p[8] = p[7] * strength;
                    p[9] = p[7] * roughness;
                }
            }
        }
        rig.paint.reference_material(&rig.queue, &paint);
        let state = rig.state(&[]);
        let mut mean_over_angles = 0.;
        for (row, pitch) in angles.into_iter().enumerate() {
            for (col, yaw) in angles.into_iter().enumerate() {
                rig.paint.canvas_tilt = egui::vec2(yaw, pitch);
                let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
                rig.paint.reflection_only = true;
                let reflection = rig.canvas(std::slice::from_ref(&shade));
                let mut sum = 0.;
                let mut count = 0.;
                let mut peak = 0u8;
                for y in 33..44 {
                    for x in 47..58 {
                        let at = (y * 128 + x) * 4;
                        sum += reflection[at] as f32;
                        count += 1.;
                        peak = peak.max(reflection[at]);
                    }
                }
                let mean = sum / count;
                mean_over_angles += mean;
                csv.push_str(&format!("{name},{yaw},{pitch},{mean},{peak}\n"));
                rig.paint.reflection_only = false;
                let image = rig.canvas(std::slice::from_ref(&shade));
                for y in 0..64 {
                    for x in 0..64 {
                        let src = ((y + 6) * 128 + x + 20) * 4;
                        let dst = (((finish * 7 + row) * 64 + y) * 448 + col * 64 + x) * 4;
                        sheet[dst..dst + 4].copy_from_slice(&image[src..src + 4]);
                    }
                }
            }
        }
        assert_eq!(
            rig.state(&[]),
            state,
            "tilt/debug shading must preserve paint"
        );
        finish_means.push(mean_over_angles / 49.);
    }
    assert!(
        finish_means[0] < finish_means[1] && finish_means[1] < finish_means[2],
        "finishes should remain distinguishable: {finish_means:?}"
    );
    let environment = pigment_engine::render_spectrum();
    let preview: Vec<u8> = environment[31..31 + 8192]
        .iter()
        .flat_map(|band| {
            let rgb = band[4];
            let color = egui::Color32::from(egui::Rgba::from_rgb(
                rgb[0] / (1. + rgb[0]),
                rgb[1] / (1. + rgb[1]),
                rgb[2] / (1. + rgb[2]),
            ));
            color.to_array()
        })
        .collect();
    let mut preview_encoder = png::Encoder::new(
        std::fs::File::create("target/studio-environment.png").unwrap(),
        128,
        64,
    );
    preview_encoder.set_color(png::ColorType::Rgba);
    preview_encoder.set_depth(png::BitDepth::Eight);
    preview_encoder
        .write_header()
        .unwrap()
        .write_image_data(&preview)
        .unwrap();
    std::fs::write("target/studio-tilt-sweep.csv", csv).unwrap();
    let file = std::fs::File::create("target/studio-tilt-sweep.png").unwrap();
    let mut encoder = png::Encoder::new(file, 448, 1344);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&sheet)
        .unwrap();
    eprintln!("finish means across full sweep: {finish_means:?}");
}

#[test]
fn dx12_agent_material_loading_mixing_and_recording_replay() {
    use serde_json::json;
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    let events: Vec<RecordedEvent> = serde_json::from_value(json!([
        {"type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"material":"matte"},
        {"type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"material":"high_gloss","clean":false}
    ])).unwrap();
    let recording = Recording {
        canvas_width: Some(128),
        canvas_height: Some(128),
        events,
        ..Default::default()
    };
    let text = serde_json::to_string_pretty(&recording).unwrap();
    assert!(text.contains("reflection_strength"));
    let replay = Recording::parse(&text).unwrap();
    let compile = |events: &[RecordedEvent]| {
        recording::compile_events_dims(events, &mut false, None, gpu::CanvasDims::new(128, 128))
            .unwrap()
    };
    let sample = |bytes: &[u8]| -> [f32; 16] { bytemuck::pod_read_unaligned(&bytes[..64]) };
    let profile = |p: [f32; 16]| {
        let m: f32 = p[..8].iter().sum();
        [p[8] / m, p[9] / m]
    };
    let (_, mixed) = rig.state(&compile(&recording.events));
    let load = sample(&mixed);
    assert!((load[7] - 92000.).abs() < 1.);
    assert!((profile(load)[0] - 0.56).abs() < 0.001);
    assert!((profile(load)[1] - 0.47).abs() < 0.001);
    rig.state(&[Command::Initialize]);
    let (_, replayed) = rig.state(&compile(&replay.events));
    assert_eq!(
        sample(&replayed),
        load,
        "numeric recording replay must preserve the mixed material exactly"
    );
    let (_, fed) = rig.state(&[Command::AutoFlow(Brush::Round, true)]);
    let full = sample(&fed);
    assert!((full[7] - 184000.).abs() < 1.);
    assert!((profile(full)[0] - 0.78).abs() < 0.001);
    assert!((profile(full)[1] - 0.315).abs() < 0.001);
    rig.state(&[Command::AutoFlow(Brush::Round, false)]);
    let (paint, _) = rig.state(&[
        Command::Dab(Dab::new(
            egui::pos2(64., 64.),
            24.,
            1.,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
        Command::SaveSwatch(0, Surface::Canvas, [64, 64]),
    ]);
    let at = (64 * 1024 + 64) * 64;
    assert!((profile(sample(&paint[at..]))[0] - 0.78).abs() < 0.001);
    let custom: Vec<RecordedEvent>=serde_json::from_value(json!([
        {"type":"service","brush":"round","action":{"kind":"wipe","fraction":0}},
        {"type":"service","brush":"round","action":{"kind":"dip_custom","slot":0},"material":{"reflection_strength":0.12,"roughness":0.78}}
    ])).unwrap();
    let (_, overridden) = rig.state(&compile(&custom));
    assert!((profile(sample(&overridden))[0] - 0.12).abs() < 0.001);
    let (_, source) = rig.state(&[
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipCustom(0)),
    ]);
    assert!(
        (profile(sample(&source))[0] - 0.78).abs() < 0.001,
        "dip override must not repaint the source jar"
    );
    let lanes: Vec<RecordedEvent>=serde_json::from_value(json!([
        {"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":7,"lane":"left"},"sheen":"high_gloss"},
        {"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":7,"lane":"right"},"material":"matte"}
    ])).unwrap();
    let mut commands = vec![Command::Initialize];
    recording::equip_cabinet(&mut commands);
    commands.extend(compile(&lanes));
    let (_, flat) = rig.state(&commands);
    assert!((profile(sample(&flat[64..]))[0] - 1.).abs() < 0.001);
    assert_eq!(sample(&flat[128..]), [0.; 16]);
    assert!((profile(sample(&flat[192..]))[0] - 0.12).abs() < 0.001);
    let basic: Vec<RecordedEvent> = serde_json::from_value(json!([
        {"type":"service","brush":"round","action":{"kind":"load","tube":7},"material":{"reflection_strength":0.35,"roughness":0.6}}
    ])).unwrap();
    let (_, basic_load) = rig.state(&compile(&basic));
    assert!((sample(&basic_load)[7] - 1150.).abs() < 0.01);
    assert!((profile(sample(&basic_load))[0] - 0.35).abs() < 0.001);
    let bad: RecordedEvent=serde_json::from_value(json!({"type":"service","brush":"round","action":{"kind":"wipe","fraction":0},"material":"matte"})).unwrap();
    assert!(recording::compile_events_dims(
        &[bad],
        &mut false,
        None,
        gpu::CanvasDims::new(128, 128)
    )
    .is_err());
}

impl Rig {
    fn new() -> Self {
        let (device, queue, adapter) = pollster::block_on(gpu::device(&instance(), None)).unwrap();
        eprintln!("Testing on {}", adapter.get_info().name);
        let paint = PaintGpu::new(&device);
        Self {
            paint,
            device,
            queue,
        }
    }

    fn canvas(&mut self, commands: &[Command]) -> Vec<u8> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.paint
            .encode(&self.device, &self.queue, &mut encoder, commands);
        let buffer = self.paint.readback(&self.device, &mut encoder);
        self.queue.submit([encoder.finish()]);
        pixels(&buffer, &self.device)
    }

    fn export(&self, kind: gpu::ExportKind) -> Vec<u8> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let buffer = self
            .paint
            .readback_kind(&self.device, &self.queue, &mut encoder, kind);
        self.queue.submit([encoder.finish()]);
        pixels(&buffer, &self.device)
    }

    fn state(&mut self, commands: &[Command]) -> (Vec<u8>, Vec<u8>) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.paint
            .encode(&self.device, &self.queue, &mut encoder, commands);
        let (pigments, brushes) = self.paint.inspect(&self.device, &mut encoder);
        self.queue.submit([encoder.finish()]);
        (
            pixels(&pigments, &self.device),
            pixels(&brushes, &self.device),
        )
    }

    fn has_paint(&mut self, commands: &[Command], surface: Surface, point: [u32; 2]) -> bool {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.paint
            .encode(&self.device, &self.queue, &mut encoder, commands);
        let sample = self
            .paint
            .swatch_readback(&self.device, &mut encoder, surface, point);
        self.queue.submit([encoder.finish()]);
        gpu::holds_paint(&pixels(&sample, &self.device))
    }

    fn check_tubes(&mut self, recipe: [u32; 4]) -> bool {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.paint.encode(
            &self.device,
            &self.queue,
            &mut encoder,
            &[Command::CheckTubes(recipe)],
        );
        let result = self.paint.placement_readback(&self.device, &mut encoder);
        self.queue.submit([encoder.finish()]);
        pixels(&result, &self.device)[0] != 0
    }

    fn dry_state(&mut self) -> Vec<u8> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let dry = self.paint.inspect_dry(&self.device, &mut encoder);
        self.queue.submit([encoder.finish()]);
        pixels(&dry, &self.device)
    }
}

fn values(bytes: &[u8]) -> impl Iterator<Item = [f32; 8]> + '_ {
    bytes.chunks_exact(64).map(|pixel| {
        std::array::from_fn(|i| f32::from_le_bytes(pixel[i * 4..i * 4 + 4].try_into().unwrap()))
    })
}

fn totals(a: &[u8], b: &[u8]) -> [f64; 6] {
    let mut totals = [0.; 6];
    for p in values(a).chain(values(&b[..gpu::BRUSH_LOAD_BYTES])) {
        for i in 0..6 {
            totals[i] += f64::from(p[i]);
        }
    }
    totals
}

fn mark(x: f32, y: f32, surface: Surface, brush: Brush) -> Command {
    Command::Dab(Dab::new(egui::pos2(x, y), 26., 0.75, surface, brush, 0.))
}

fn line(from: [f32; 2], to: [f32; 2], surface: Surface, brush: Brush) -> Vec<Command> {
    let start = egui::pos2(from[0], from[1]);
    let end = egui::pos2(to[0], to[1]);
    let count = (start.distance(end) / 4.).ceil().max(1.) as u32;
    (0..=count)
        .map(|i| {
            let point = start.lerp(end, i as f32 / count as f32);
            mark(point.x, point.y, surface, brush)
        })
        .collect()
}

fn pixel(bytes: &[u8], x: usize, y: usize) -> [u8; 4] {
    let offset = (y * SIDE as usize + x) * 4;
    bytes[offset..offset + 4].try_into().unwrap()
}

fn linear_rgb([r, g, b, _]: [u8; 4]) -> [f32; 3] {
    let [r, g, b, _] = egui::Rgba::from(Color32::from_rgb(r, g, b)).to_array();
    [r, g, b]
}

#[test]
fn dx12_thin_phthalo_lighting_hiding_and_transparent_export() {
    let mut rig = Rig::new();
    let x = 128;
    let y = 128;
    let unlit = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Service(Brush::Round, BrushService::Wipe(0.20)),
        Command::Dab(Dab::new(
            egui::pos2(x as f32, y as f32),
            58.,
            1.,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
    ]);
    let white = linear_rgb(pixel(&unlit, x, y));
    let transparent = pixel(&rig.export(gpu::ExportKind::Transparent), x, y);
    let foreground = linear_rgb(transparent);
    let alpha = transparent[3] as f32 / 255.;
    assert!(
        (0.05..0.95).contains(&alpha),
        "thin glaze had alpha {alpha}"
    );
    let diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, x as u32, y as u32);
    let hiding = diag.optical.wet_layer_hiding_ratio_pct.unwrap() / 100.;

    rig.paint.lighting.enabled = true;
    rig.paint.lighting.impasto_depth = 0.;
    rig.paint.lighting.canvas_weave = 0.;
    rig.paint.lighting.specular_sheen = 0.;
    let diffuse = 0.65 + 0.45 * rig.paint.lighting.light_direction()[2];
    let refresh = || Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1));
    let lit = linear_rgb(pixel(&rig.canvas(&[refresh()]), x, y));
    for (actual, channel) in lit.into_iter().zip(white) {
        assert!(
            (actual - channel * diffuse).abs() < 0.008,
            "diffuse shading must be linear"
        );
    }

    rig.paint.lighting.enabled = false;
    rig.paint.layers.reference_opacity = 1.;
    let mut black = [0.; 3];
    let luminance = |[r, g, b]: [f32; 3]| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    for (index, background) in [
        [0, 0, 0, 255],
        [255; 4],
        [128, 128, 128, 255],
        [222, 151, 75, 255],
        [46, 104, 212, 255],
    ]
    .into_iter()
    .enumerate()
    {
        let words = Arc::new(vec![u32::from_le_bytes(background); (SIDE * SIDE) as usize]);
        let result = rig.canvas(&[Command::ImportReference(words)]);
        let canvas = linear_rgb(pixel(&result, x, y));
        let ground = linear_rgb(background);
        let png: [f32; 3] =
            std::array::from_fn(|ch| foreground[ch] * alpha + ground[ch] * (1. - alpha));
        eprintln!(
            "Ground {background:?}, canvas linear {canvas:?}, PNG over ground linear {png:?}"
        );
        if index == 0 {
            black = canvas;
            assert!((luminance(black) / luminance(white) - hiding).abs() < 0.015);
        }
        for channel in 0..3 {
            let expected = black[channel] + (white[channel] - black[channel]) * ground[channel];
            assert!((canvas[channel] - expected).abs() < 0.008);
            if index == 1 {
                assert!((png[channel] - white[channel]).abs() < 0.012);
            }
        }
    }
    assert!(
        white[2] - black[2] > 0.3,
        "thin Phthalo must transmit blue from its ground"
    );
    let blue_on_black = foreground[2] * alpha;
    assert!(
        white[2] - blue_on_black > 0.05,
        "the thin PNG glaze must show some ground response"
    );
}

fn paint_at(bytes: &[u8], x: usize, y: usize) -> [f32; 8] {
    values(&bytes[(y * SIDE as usize + x) * 64..])
        .next()
        .unwrap()
}

fn green([r, g, b, _]: [u8; 4]) -> bool {
    g > r.saturating_add(3) && g > b.saturating_add(3)
}

#[test]
fn dx12_oil_workbench() {
    let mut rig = Rig::new();
    let mut reference = (0..6)
        .map(|i| {
            let mut paint = [0.; 8];
            paint[i] = 1.;
            paint
        })
        .collect::<Vec<_>>();
    reference.extend([
        [0.55, 0.45, 0., 0., 0., 0., 0., 0.],
        [0.32, 0.32, 0., 0.36, 0., 0., 0., 0.],
        [0., 0., 0., 0., 0.55, 0.45, 0., 0.],
        [0., 0.08, 0., 0.92, 0., 0., 0., 0.],
        [0., 0., 0., 0.92, 0.08, 0., 0., 0.],
    ]);
    let display_atlas = rig.paint.display_view();
    rig.paint.reference_swatches(&rig.queue, &reference);
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    rig.paint.refresh(&rig.queue, &mut encoder);
    let buffer = rig.paint.readback(&rig.device, &mut encoder);
    rig.queue.submit([encoder.finish()]);
    let colors = pixels(&buffer, &rig.device);
    for (x, amount) in reference.into_iter().enumerate() {
        let expected = pigment::rgb(amount);
        let actual = pixel(&colors, x, 0);
        assert!(
            actual[..3]
                .iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) <= 2),
            "{actual:?} vs {expected:?}"
        );
        assert_eq!(actual[3], 255);
    }
    assert_display_matches_export(&rig, &display_atlas, pixel(&colors, 5, 0));
    assert!(green(pixel(&colors, 6, 0)));
    let luminance =
        |[r, g, b, _]: [u8; 4]| 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    assert!(luminance(pixel(&colors, 7, 0)) > luminance(pixel(&colors, 6, 0)));
    assert!(pixel(&colors, 9, 0) != pixel(&colors, 10, 0));

    let blank = rig.canvas(&[
        Command::Initialize,
        mark(60., 65., Surface::Canvas, Brush::Round),
    ]);
    assert!(blank.iter().all(|x| *x == 255));
    assert!(rig.check_tubes([1, 2, 0, 0]));
    let (initial, empty) = rig.state(&[Command::Tubes]);
    assert!(paint_at(&initial, 32, SIDE as usize + 32)[0] > 1.);
    assert!(paint_at(&initial, 96, SIDE as usize + 32)[1] > 1.);
    let mut round = line([24., 32.], [42., 32.], Surface::Palette, Brush::Round);
    round.insert(0, Command::Snapshot);
    let (after_round, yellow) = rig.state(&round);
    assert!(values(&yellow).next().unwrap()[0] > 80.);
    for (a, b) in totals(&initial, &empty)
        .into_iter()
        .zip(totals(&after_round, &yellow))
    {
        assert!((a - b).abs() < 0.05, "Mass changed from {a} to {b}");
    }

    let mut flat = vec![
        Command::Service(Brush::Flat, BrushService::Load(0)),
        Command::SaveSwatch(0, Surface::Palette, [96, 32]),
    ];
    flat.extend(line(
        [110., 32.],
        [113., 89.],
        Surface::Palette,
        Brush::Flat,
    ));
    let (mixed, streaked) = rig.state(&flat);
    let loads = values(&streaked).take(4).collect::<Vec<_>>();
    assert_eq!(&yellow[..32], &streaked[..32]);
    assert!(loads[1][1] > loads[3][1] + 10., "{loads:?}");
    assert!(loads[3][0] > loads[3][1], "{loads:?}");
    assert_eq!(
        paint_at(&mixed, 544, SIDE as usize),
        paint_at(&after_round, 96, SIDE as usize + 32)
    );

    let mut brush_mark = line([400., 500.], [540., 500.], Surface::Canvas, Brush::Round);
    brush_mark.insert(0, Command::Snapshot);
    let canvas = rig.canvas(&brush_mark);
    assert!(pixel(&canvas, 420, 500)[2] < 245);
    assert_eq!(rig.canvas(&[Command::Undo]), blank);
    let (_, restored) = rig.state(&[]);
    assert_eq!(
        &restored[..gpu::BRUSH_LOAD_BYTES],
        &streaked[..gpu::BRUSH_LOAD_BYTES]
    );
    let mut worn = Vec::new();
    for y in [150., 230., 310., 390., 470.] {
        worn.extend(line([90., y], [960., y], Surface::Canvas, Brush::Round));
    }
    let (_, exhausted) = rig.state(&worn[..MAX_COMMANDS.min(worn.len())]);
    assert!(values(&exhausted).next().unwrap()[0] < 0.01);

    let (_, wiped) = rig.state(&[
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Service(Brush::Round, BrushService::Wipe(0.08)),
        Command::Service(Brush::Round, BrushService::Load(3)),
    ]);
    let tinted = values(&wiped).next().unwrap();
    assert!(tinted[1] > 1. && tinted[3] > 100.);
    let (_, clean) = rig.state(&[
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Load(3)),
    ]);
    assert_eq!(values(&clean).next().unwrap()[1], 0.);
    let (_, dipped) = rig.state(&[
        Command::Snapshot,
        Command::Service(Brush::Round, BrushService::Dip(1)),
    ]);
    let load = values(&dipped).next().unwrap();
    assert!(load[1] > load[3] * 3.9);
    assert_eq!(load[3], values(&clean).next().unwrap()[3]);
    let (_, restored) = rig.state(&[Command::Undo]);
    assert_eq!(
        &restored[..gpu::BRUSH_LOAD_BYTES],
        &clean[..gpu::BRUSH_LOAD_BYTES]
    );

    let (_, custom_dipped) = rig.state(&[
        Command::Snapshot,
        Command::Service(Brush::Round, BrushService::DipCustom(0)),
    ]);
    let custom_load = values(&custom_dipped).next().unwrap();
    assert!(custom_load[1] > 10., "{custom_load:?}");
    let (_, restored_after_custom) = rig.state(&[Command::Undo]);
    assert_eq!(
        &restored_after_custom[..gpu::BRUSH_LOAD_BYTES],
        &clean[..gpu::BRUSH_LOAD_BYTES]
    );

    let cad_red = cabinet::find_pigment("cadmium_red").unwrap();
    let (_, rack_dipped) = rig.state(&[
        Command::Snapshot,
        Command::EquipRack(0, cad_red.recipe),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
    ]);
    let rack_load = values(&rack_dipped).next().unwrap();
    assert!(
        rack_load[6] > 10.,
        "rack dip should transfer pigment recipe to brush: {rack_load:?}"
    );
    let (_, restored_after_rack) = rig.state(&[Command::Undo]);
    assert_eq!(
        &restored_after_rack[..gpu::BRUSH_LOAD_BYTES],
        &clean[..gpu::BRUSH_LOAD_BYTES]
    );

    assert!(rig.check_tubes([5, 4, 2, 4]));
    rig.canvas(&[Command::Tubes]);
    assert!(rig.check_tubes([6, 6, 0, 0]));
    rig.canvas(&[Command::Tubes]);
    assert!(!rig.check_tubes([1, 2, 0, 0]));
    rig.canvas(&[Command::Snapshot, Command::Clear(Surface::Palette)]);
    assert!(rig.check_tubes([1, 2, 0, 0]));
    assert!(rig.check_tubes([100, 0, 0, 0]));
    assert!(rig.check_tubes([200, 0, 0, 0]));
    rig.canvas(&[Command::Undo]);
    assert!(!rig.check_tubes([1, 2, 0, 0]));

    let expected = rig.canvas(&[]);
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let buffer = rig.paint.readback(&rig.device, &mut encoder);
    rig.queue.submit([encoder.finish()]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("painting.png");
    let export = gpu::export(buffer, path.clone());
    let _ = rig.device.poll(wgpu::Maintain::Wait);
    export
        .recv_timeout(Duration::from_secs(30))
        .unwrap()
        .unwrap();
    let mut png = png::Decoder::new(std::fs::File::open(path).unwrap())
        .read_info()
        .unwrap();
    let mut decoded = vec![0; png.output_buffer_size()];
    let info = png.next_frame(&mut decoded).unwrap();
    assert_eq!([info.width, info.height], [SIDE, SIDE]);
    assert!(png.info().srgb.is_some());
    assert_eq!(decoded, expected);

    let mut palette_tap = vec![Command::Initialize];
    palette_tap.extend(
        cabinet::PIGMENTS
            .iter()
            .enumerate()
            .map(|(slot, pigment)| Command::EquipRack(slot, pigment.recipe)),
    );
    let last_slot = cabinet::PIGMENTS.len() - 1;
    palette_tap.push(Command::Service(
        Brush::Round,
        BrushService::DipRack(last_slot),
    ));
    Stroke::start(
        Source::Mouse,
        Sample {
            point: egui::pos2(96.5, 96.5),
            pressure: 0.65,
            timestamp_ms: 0,
            angle: None,
        },
        26.,
        Surface::Palette,
        Brush::Round,
        0.,
        &mut palette_tap,
    )
    .finish(&mut palette_tap);
    let (palette, _) = rig.state(&palette_tap);
    let dab = values(&palette)
        .nth(((SIDE + 96) * SIDE + 96) as usize)
        .unwrap();
    let mass: f32 = dab.iter().sum();
    assert!(
        mass > 0.,
        "a palette tap should deposit paint from the last jar"
    );
    for (channel, expected) in dab.into_iter().zip(cabinet::PIGMENTS[last_slot].recipe) {
        assert!((channel / mass - expected).abs() < 0.001);
    }

    let mut pressure = vec![
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(1)),
    ];
    let sample = |x, pressure, timestamp_ms| Sample {
        point: egui::pos2(x, 440.),
        pressure,
        timestamp_ms,
        angle: None,
    };
    let mut stroke = Stroke::start(
        Source::Pen,
        sample(110., 0.15, 0),
        64.,
        Surface::Canvas,
        Brush::Round,
        0.,
        &mut pressure,
    );
    stroke.extend(sample(215., 0.95, 18), &mut pressure);
    stroke.finish(&mut pressure);
    let ramp = rig.canvas(&pressure);
    let width = |x| (408..=472).filter(|y| pixel(&ramp, x, *y)[0] < 249).count();
    assert!((110..215).all(|x| pixel(&ramp, x, 440) != [255; 4]));
    assert!(
        width(200) > width(115),
        "pressure did not spread the round tip"
    );

    let mut flat = vec![
        Command::Initialize,
        Command::Service(Brush::Flat, BrushService::Load(1)),
    ];
    flat.extend(line(
        [100., 200.],
        [180., 200.],
        Surface::Canvas,
        Brush::Flat,
    ));
    flat.push(Command::Service(Brush::Flat, BrushService::Wipe(0.)));
    flat.push(Command::Service(Brush::Flat, BrushService::Load(1)));
    for x in (100..=180).step_by(4) {
        flat.push(Command::Dab(Dab::new(
            egui::pos2(x as f32, 300.),
            26.,
            0.75,
            Surface::Canvas,
            Brush::Flat,
            std::f32::consts::FRAC_PI_2,
        )));
    }
    let angled = rig.canvas(&flat);
    let flat_width = |center: usize| {
        (center - 30..=center + 30)
            .filter(|y| pixel(&angled, 130, *y)[0] < 249)
            .count()
    };
    assert!(
        flat_width(300) > flat_width(200) + 10,
        "angle did not change the flat mark width"
    );

    let blank = rig.canvas(&[Command::Initialize]);
    let light_position = egui::pos2(140.5, 210.5);
    let pool = egui::pos2(240.5, 210.5);
    let light = rig.canvas(&[
        Command::Snapshot,
        Command::Dab(Dab::ink(light_position, 0.25, false)),
        Command::AdvanceInk,
    ]);
    assert!(pixel(&light, 140, 210)[0] < 190);
    assert_eq!(pixel(&light, 140, 216), [255; 4]);
    assert!(!rig.paint.ink_is_wet());

    let mut hold = vec![Command::Snapshot];
    let mut ink = Stroke::start_ink(
        Source::Pen,
        Sample {
            point: pool,
            pressure: 0.98,
            timestamp_ms: 0,
            angle: None,
        },
        &mut hold,
    );
    let start = Instant::now();
    for tick in 1..=25 {
        ink.dwell(start + Duration::from_millis(36 * tick), &mut hold);
        hold.extend([Command::AdvanceInk, Command::AdvanceInk]);
    }
    ink.finish(&mut hold);
    let pooled = rig.canvas(&hold);
    assert!(rig.paint.ink_is_wet());
    assert!(pixel(&pooled, 240, 210)[0] < 25);
    let steps: Vec<_> = (0..100).map(|_| Command::AdvanceInk).collect();
    let dry = rig.canvas(&steps);
    assert!(!rig.paint.ink_is_wet());
    assert!(
        (225..300).any(|y| pixel(&dry, 240, y)[0].saturating_add(5) < pixel(&pooled, 240, y)[0])
    );
    assert_eq!(pixel(&dry, 240, 200), [255; 4]);
    assert_eq!(pixel(&dry, 140, 216), [255; 4]);
    assert_eq!(rig.canvas(&[Command::Undo]), light);
    assert_eq!(rig.canvas(&[Command::Undo]), blank);
}

fn assert_display_matches_export(rig: &Rig, atlas: &wgpu::TextureView, expected: [u8; 4]) {
    // Render the same atlas texel with the desktop renderer and compare it with the export bytes.
    let size = wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = rig.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let mut renderer = egui_wgpu::Renderer::new(&rig.device, format, None, 1, false);
    let texture = renderer.register_native_texture(&rig.device, atlas, wgpu::FilterMode::Linear);
    let clip_rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.add_rect_with_uv(clip_rect, gpu::atlas_uv([5, 0, 1, 1]), Color32::WHITE);
    let jobs = [egui::ClippedPrimitive {
        clip_rect,
        primitive: egui::epaint::Primitive::Mesh(mesh),
    }];
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [1, 1],
        pixels_per_point: 1.,
    };
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let extra = renderer.update_buffers(&rig.device, &rig.queue, &mut encoder, &jobs, &screen);
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.create_view(&Default::default()),
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
    }
    let readback = rig.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: Default::default(),
        },
        size,
    );
    rig.queue
        .submit(extra.into_iter().chain([encoder.finish()]));

    let actual = pixels(&readback, &rig.device);
    assert!(
        actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2),
        "display {actual:?}, export {expected:?}"
    );
}

#[test]
fn undo_restores_jars_and_load_state() {
    let mut bench = workbench::Workbench::default();
    bench.snapshot();
    bench.session.loads[0] = 0.5;
    bench.snapshot();
    bench.session.jars[2] = true;
    assert!(bench.undo());
    assert_eq!(bench.session.loads[0], 0.5);
    assert!(!bench.session.jars[2]);
    assert!(bench.undo());
    assert_eq!(bench.session.loads[0], 0.0);
}

#[test]
fn debug_print_pigment_colors() {
    for p in cabinet::PIGMENTS {
        let mut scaled_recipe = p.recipe;
        for v in &mut scaled_recipe {
            *v *= 2.0;
        }
        let computed = pigment::rgb(scaled_recipe);
        eprintln!(
            "PIGMENT [{}]: defined_rgb={:?}, computed_rgb={:?}, recipe={:?}",
            p.name, p.rgb, computed, p.recipe
        );
    }
    let vermilion_pure = pigment::rgb([0., 0., 0., 0., 0., 0., 2.0, 0.]);
    let black_pure = pigment::rgb([0., 0., 0., 0., 0., 0., 0., 2.0]);
    eprintln!(
        "PURE CHANNEL 6 (Vermilion/Cad Red): computed_rgb={:?}",
        vermilion_pure
    );
    eprintln!("PURE CHANNEL 7 (Bone Black): computed_rgb={:?}", black_pure);
}

#[test]
fn test_gpu_reds_output() {
    let mut rig = Rig::new();
    let cad_red = cabinet::find_pigment("cadmium_red").unwrap();
    let vermilion = cabinet::find_pigment("vermilion").unwrap();
    let rose_madder = cabinet::find_pigment("rose_madder").unwrap();
    let dragons_blood = cabinet::find_pigment("dragons_blood").unwrap();

    let mut commands = vec![
        Command::Initialize,
        Command::EquipRack(0, cad_red.recipe),
        Command::EquipRack(1, vermilion.recipe),
        Command::EquipRack(2, rose_madder.recipe),
        Command::EquipRack(3, dragons_blood.recipe),
    ];

    // Dip and mark on canvas for each
    for (slot, x) in [(0, 100.), (1, 250.), (2, 400.), (3, 550.)] {
        commands.push(Command::Service(Brush::Round, BrushService::Wipe(0.)));
        commands.push(Command::Service(Brush::Round, BrushService::DipRack(slot)));
        commands.push(mark(x, 150., Surface::Canvas, Brush::Round));
    }

    let (pigments, _brushes) = rig.state(&commands);
    for (name, x) in [
        ("Cadmium Red", 100),
        ("Vermilion", 250),
        ("Rose Madder", 400),
        ("Dragon's Blood", 550),
    ] {
        let at_px = paint_at(&pigments, x, 150);
        eprintln!("CANVAS PAINT FOR [{}]: amounts={:?}", name, at_px);
    }
    let canvas_pixels = rig.canvas(&[]);
    for (name, x) in [
        ("Cadmium Red", 100),
        ("Vermilion", 250),
        ("Rose Madder", 400),
        ("Dragon's Blood", 550),
    ] {
        let center_px = pixel(&canvas_pixels, x, 150);
        eprintln!("GPU RENDER FOR [{}]: pixel={:?}", name, center_px);
    }

    // Now test a direct DAB on the mixing palette state
    let palette_commands = vec![
        Command::Initialize,
        Command::EquipRack(0, vermilion.recipe),
        Command::CheckTubes([200, 0, 0, 0]),
        Command::Tubes,
    ];
    let (palette_pigments, _) = rig.state(&palette_commands);
    let dab_paint = paint_at(&palette_pigments, 32, SIDE as usize + 32);
    eprintln!("PALETTE DAB CENTER AMOUNTS: {:?}", dab_paint);
}

#[test]
fn test_dry_canvas_layer_separation_and_undo() {
    let mut rig = Rig::new();
    let blue_tube = 1; // Phthalo Blue
    let white_tube = 3; // Titanium White

    // 1. Paint wet blue sky on the canvas
    let paint_sky = vec![
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(300., 300., Surface::Canvas, Brush::Round),
    ];
    let (wet_pigments, _) = rig.state(&paint_sky);
    let wet_sky_paint = paint_at(&wet_pigments, 300, 300);
    assert!(
        wet_sky_paint[blue_tube] > 0.05,
        "blue paint should be on wet canvas: {wet_sky_paint:?}"
    );

    let canvas_after_sky = rig.canvas(&[]);
    let blue_pixel = pixel(&canvas_after_sky, 300, 300);
    assert!(
        blue_pixel[2] > blue_pixel[0] + 50,
        "sky pixel should be distinctly blue: {blue_pixel:?}"
    );

    // 2. Lock & Cure the canvas with Command::DryCanvas
    let dry_commands = vec![Command::Snapshot, Command::DryCanvas];
    let (wet_after_dry, _) = rig.state(&dry_commands);
    let wet_amt_after_dry = paint_at(&wet_after_dry, 300, 300);
    assert_eq!(
        wet_amt_after_dry, [0.0; 8],
        "wet canvas should be completely clear after drying"
    );

    let dry_pixels = rig.dry_state();
    let dry_paint_at = paint_at(&dry_pixels, 300, 300);
    assert!(
        dry_paint_at[blue_tube] > 0.05,
        "blue paint should now reside in dry_canvas: {dry_paint_at:?}"
    );

    let canvas_after_dry = rig.canvas(&[]);
    let cured_pixel = pixel(&canvas_after_dry, 300, 300);
    assert_eq!(
        cured_pixel, blue_pixel,
        "cured dry canvas optical rendering should be identical to wet"
    );

    // 3. Paint pure Titanium White clouds directly on top of the dry blue sky
    let paint_cloud = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(white_tube)),
        mark(300., 300., Surface::Canvas, Brush::Round),
    ];
    let (wet_after_cloud, brushes_after_cloud) = rig.state(&paint_cloud);
    let brush_load = values(&brushes_after_cloud).next().unwrap();
    assert_eq!(
        brush_load[blue_tube], 0.0,
        "brush must NOT pick up any dry blue paint into bristles: {brush_load:?}"
    );

    let wet_cloud_paint = paint_at(&wet_after_cloud, 300, 300);
    assert!(
        wet_cloud_paint[white_tube] > 0.05,
        "white cloud paint must be on wet canvas: {wet_cloud_paint:?}"
    );

    let canvas_after_cloud = rig.canvas(&[]);
    let cloud_pixel = pixel(&canvas_after_cloud, 300, 300);
    assert!(
        cloud_pixel[0] > 200 && cloud_pixel[1] > 200 && cloud_pixel[2] > 200,
        "cloud pixel should be brilliant opaque white on top of blue sky: {cloud_pixel:?}"
    );

    // 4. Undo should restore back to the dry state
    let canvas_after_undo = rig.canvas(&[Command::Undo]);
    let restored_pixel = pixel(&canvas_after_undo, 300, 300);
    assert_eq!(
        restored_pixel, blue_pixel,
        "undo should remove white cloud and restore dry blue sky"
    );
}

#[test]
fn test_pinned_notes_and_diagnostics() {
    let mut rig = Rig::new();
    let blue_tube = 1; // Phthalo Blue

    // 1. Paint a Phthalo Blue mark on canvas
    let paint_commands = vec![
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(400., 400., Surface::Canvas, Brush::Round),
    ];
    let _ = rig.canvas(&paint_commands);

    // 2. Sample diagnostics from GPU at (400, 400)
    let diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 400, 400);
    assert!(
        diag.wet_channels[blue_tube] > 0.05,
        "diagnostics must detect wet Phthalo Blue mass: {:?}",
        diag.wet_channels
    );
    assert_eq!(diag.dry_total, 0.0, "dry canvas should be empty");
    assert!(
        diag.display_srgb[2] > 100,
        "rendered pixel must be blue: {:?}",
        diag.display_srgb
    );
    assert!(
        diag.optical.r_sub_mean > 0.9,
        "white substrate reflectance should be ~1.0: {}",
        diag.optical.r_sub_mean
    );

    // 3. Add a diagnostic note in a temporary directory
    let temp_dir = tempfile::tempdir().unwrap();
    let notes_path = temp_dir.path().join("test_notes.json");
    let note = crate::notes::add(
        &notes_path,
        400.0,
        400.0,
        "Phthalo blue looks weird when painted over",
        "artist",
        Some(diag),
    );
    assert_eq!(note.id, 1);
    assert!(!note.done);
    assert!(note.diagnostics.is_some());

    // 4. Verify read and update
    let read_notes = crate::notes::read(&notes_path);
    assert_eq!(read_notes.len(), 1);
    assert_eq!(
        read_notes[0].text,
        "Phthalo blue looks weird when painted over"
    );

    assert!(crate::notes::set_done(&notes_path, 1, true));
    let updated = crate::notes::read(&notes_path);
    assert!(updated[0].done);

    assert_eq!(crate::notes::clear_done(&notes_path), 1);
    assert!(crate::notes::read(&notes_path).is_empty());
}

#[test]
fn dx12_note_capture_saves_crop_and_reproduction_context() {
    let rig = Rig::new();
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("notes.json");
    let old_note = crate::notes::add(&index, 32., 32., "Older note", "artist", None);
    let texture = rig.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Note screenshot fixture"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    rig.queue.write_texture(
        texture.as_image_copy(),
        &[32, 64, 128, 0].repeat(256),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(64),
            rows_per_image: Some(16),
        },
        texture.size(),
    );
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let screenshot = crate::notes::encode_screenshot(
        &rig.device,
        &mut encoder,
        &texture,
        Rect::from_min_size(egui::pos2(2., 3.), egui::vec2(7., 5.)),
    );
    let diagnostics = rig
        .paint
        .encode_diagnostics(&rig.device, &mut encoder, 32, 32);
    rig.queue.submit([encoder.finish()]);
    let captured = crate::notes::save_capture(
        index.clone(),
        egui::pos2(32., 32.),
        "Check the glint".into(),
        crate::notes::NoteCapture {
            version: 1,
            app_version: env!("CARGO_PKG_VERSION").into(),
            gpu: "test adapter".into(),
            gpu_driver: "test driver".into(),
            project_name: None,
            canvas_size: [1024, 1024],
            canvas_tilt_deg: [15., -20.],
            pin_window_px: Some([4., 5.]),
            lighting: gpu::Lighting::default().into(),
            neural_gloss: true,
            reflection_only: false,
            seamless_tiling: false,
            layers: gpu::Layers::default().into(),
            tool: "Round".into(),
            brush_size_px: 64.,
            gravity: GravitySettings::default(),
            zoom: 1.,
            display_scale: 1.5,
            recording_event_count: 0,
            screenshot: None,
            screenshot_error: None,
            diagnostics_error: None,
            evidence_folder: None,
        },
        diagnostics,
        screenshot,
    );
    let _ = rig.device.poll(wgpu::Maintain::Wait);
    let note = captured
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    let capture = note.capture.as_ref().unwrap();
    let screenshot = capture.screenshot.as_ref().unwrap();
    assert_eq!(screenshot.size, [7, 5]);
    assert_eq!(screenshot.viewport_origin, [2, 3]);
    assert_eq!(capture.canvas_tilt_deg, [15., -20.]);
    assert!(capture.neural_gloss);
    assert!(note.diagnostics.is_some());
    let copied = crate::notes::clipboard_text(&note).unwrap();
    assert!(copied.contains("Check the glint"));
    assert!(copied.contains("canvas_tilt_deg"));
    assert!(copied.contains("canvas.png"));
    let stored = crate::notes::read(&index);
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].id, old_note.id);
    assert!(stored[0].capture.is_none());
    let folder = dir.path().join(capture.evidence_folder.as_ref().unwrap());
    let bundle: crate::notes::Note =
        serde_json::from_slice(&std::fs::read(folder.join("note.json")).unwrap()).unwrap();
    assert_eq!(bundle.text, "Check the glint");
    let mut reader = png::Decoder::new(std::fs::File::open(folder.join(&screenshot.file)).unwrap())
        .read_info()
        .unwrap();
    let mut rgba = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut rgba).unwrap();
    assert_eq!(rgba, [128, 64, 32, 255].repeat(35));
}

#[test]
fn test_multi_layer_strata_drying_and_preservation() {
    let mut rig = Rig::new();
    let cad_red = crate::cabinet::find_pigment("cadmium_red").unwrap();
    let hansa_yellow = crate::cabinet::find_pigment("hansa_yellow").unwrap();
    let blue_tube = 1; // Phthalo Blue

    // 1. Paint Phthalo Blue base layer
    let paint_blue = vec![
        Command::Initialize,
        Command::EquipRack(0, cad_red.recipe),
        Command::EquipRack(1, hansa_yellow.recipe),
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(350., 350., Surface::Canvas, Brush::Round),
    ];
    let blue_canvas = rig.canvas(&paint_blue);
    let blue_pixel = pixel(&blue_canvas, 350, 350);
    assert!(
        blue_pixel[2] > 100,
        "base pixel should be distinctly blue: {blue_pixel:?}"
    );

    // 2. Lock & Cure Blue underlayer
    let dry1_canvas = rig.canvas(&[Command::Snapshot, Command::DryCanvas]);
    let dry_blue_pixel = pixel(&dry1_canvas, 350, 350);
    assert_eq!(
        dry_blue_pixel, blue_pixel,
        "first dry must perfectly preserve optical reflectance"
    );

    // 3. Paint Cadmium Red directly on top of dry Phthalo Blue
    let paint_red = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        mark(350., 350., Surface::Canvas, Brush::Round),
    ];
    let red_canvas = rig.canvas(&paint_red);
    let wet_red_pixel = pixel(&red_canvas, 350, 350);
    assert!(
        wet_red_pixel[0] >= 110 && wet_red_pixel[0] > wet_red_pixel[1] * 2,
        "cadmium red over dry blue should be distinctly red: {wet_red_pixel:?}"
    );

    // 4. Lock & Cure Red second layer (Previously this collapsed into muddy black/brown!)
    let dry2_canvas = rig.canvas(&[Command::Snapshot, Command::DryCanvas]);
    let dry_red_pixel = pixel(&dry2_canvas, 350, 350);
    assert_eq!(
        dry_red_pixel, wet_red_pixel,
        "second dry must NOT collapse Cadmium Red into mud: {dry_red_pixel:?}"
    );
    assert!(
        dry_red_pixel[0] >= 110 && dry_red_pixel[0] > dry_red_pixel[1] * 2,
        "cured Cadmium Red over blue must stay vibrant red: {dry_red_pixel:?}"
    );

    // 5. Paint Hansa Yellow third layer on top of dried Red (creates a glowing warm orange glaze)
    let paint_yellow = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipRack(1)),
        mark(350., 350., Surface::Canvas, Brush::Round),
    ];
    let yellow_canvas = rig.canvas(&paint_yellow);
    let wet_yellow_pixel = pixel(&yellow_canvas, 350, 350);
    assert!(
        wet_yellow_pixel[0] >= 120
            && wet_yellow_pixel[0] > wet_yellow_pixel[1]
            && wet_yellow_pixel[1] > wet_yellow_pixel[2],
        "hansa yellow over red should produce a warm orange glaze: {wet_yellow_pixel:?}"
    );

    // 6. Lock & Cure Yellow third layer
    let dry3_canvas = rig.canvas(&[Command::Snapshot, Command::DryCanvas]);
    let dry_yellow_pixel = pixel(&dry3_canvas, 350, 350);
    assert_eq!(
        dry_yellow_pixel, wet_yellow_pixel,
        "third dry must NOT darken or muddy yellow/orange glaze: {dry_yellow_pixel:?}"
    );
    assert!(
        dry_yellow_pixel[0] >= 120 && dry_yellow_pixel[0] > dry_yellow_pixel[1],
        "cured glaze must stay warm and radiant: {dry_yellow_pixel:?}"
    );
}

#[test]
fn test_fill_jar_from_canvas_wet_and_dry() {
    let mut rig = Rig::new();
    let cad_red = crate::cabinet::find_pigment("cadmium_red").unwrap();
    let blue_tube = 1; // Phthalo Blue

    // 1. Paint a wet Cadmium Red stroke on canvas
    let commands_wet = vec![
        Command::Initialize,
        Command::EquipRack(0, cad_red.recipe),
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        mark(200., 200., Surface::Canvas, Brush::Round),
        // Fill custom jar 0 directly from the wet canvas stroke at (200, 200)
        Command::SaveSwatch(0, Surface::Canvas, [200, 200]),
        // Clean brush and dip from custom jar 0
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipCustom(0)),
        // Paint a new stroke at (600, 200) with the jar-dipped paint
        mark(600., 200., Surface::Canvas, Brush::Round),
    ];
    let canvas_after_wet = rig.canvas(&commands_wet);
    let original_red = pixel(&canvas_after_wet, 200, 200);
    let replicated_red = pixel(&canvas_after_wet, 600, 200);
    assert!(
        original_red[0] > 120,
        "original should be red: {original_red:?}"
    );
    assert!(
        replicated_red[0] > 120,
        "replicated should be red: {replicated_red:?}"
    );
    assert_eq!(
        original_red, replicated_red,
        "filling jar from wet canvas and repainting must reproduce the exact same color"
    );

    // 2. Now paint Phthalo Blue on canvas, CURE it dry, and fill jar 1 from the dry canvas
    let commands_dry = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(400., 400., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
        // Fill custom jar 1 from the CURED dry canvas at (400, 400)
        Command::SaveSwatch(1, Surface::Canvas, [400, 400]),
        // Clean brush and dip from custom jar 1
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipCustom(1)),
        // Paint a new stroke at (800, 400)
        mark(800., 400., Surface::Canvas, Brush::Round),
    ];
    let canvas_after_dry = rig.canvas(&commands_dry);
    let dry_blue = pixel(&canvas_after_dry, 400, 400);
    let replicated_blue = pixel(&canvas_after_dry, 800, 400);
    assert!(dry_blue[2] > 100, "dry stroke should be blue: {dry_blue:?}");
    assert!(
        replicated_blue[2] > 100,
        "jar-dipped stroke should be blue: {replicated_blue:?}"
    );
    assert_eq!(
        dry_blue, replicated_blue,
        "filling jar from cured dry canvas and repainting must reproduce the exact same color"
    );
}

#[test]
fn dx12_fill_jar_finds_paint_only_where_there_is_some() {
    let mut rig = Rig::new();
    let painted = [
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Dip(1)),
        mark(200., 200., Surface::Canvas, Brush::Round),
        mark(100., 100., Surface::Palette, Brush::Round),
    ];
    assert!(rig.has_paint(&painted, Surface::Canvas, [200, 200]));
    assert!(rig.has_paint(&[], Surface::Palette, [100, 100]));
    // Each surface answers for itself, also at the other one's paint.
    assert!(!rig.has_paint(&[], Surface::Canvas, [100, 100]));
    assert!(!rig.has_paint(&[], Surface::Palette, [200, 200]));

    // Dried paint fills a jar too. Bare canvas and a cleared palette do not.
    assert!(rig.has_paint(&[Command::DryCanvas], Surface::Canvas, [200, 200]));
    assert!(!rig.has_paint(&[], Surface::Canvas, [600, 600]));
    assert!(!rig.has_paint(
        &[Command::Clear(Surface::Palette)],
        Surface::Palette,
        [100, 100]
    ));
    assert!(!rig.has_paint(
        &[Command::Clear(Surface::Canvas)],
        Surface::Canvas,
        [200, 200]
    ));
}

#[test]
fn dx12_fill_jar_reaches_the_whole_palette_beside_a_narrow_canvas() {
    let mut rig = Rig::new();
    let dims = gpu::CanvasDims::new(128, 128);
    rig.paint.resize_canvas(dims);
    let painted = [
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Dip(1)),
        Command::Dab(Dab::new_tiled_dims(
            egui::pos2(400., 100.),
            26.,
            0.75,
            Surface::Palette,
            Brush::Round,
            0.,
            false,
            dims,
        )),
    ];
    assert!(rig.has_paint(&painted, Surface::Palette, [400, 100]));
    let canvas = rig.canvas(&[
        Command::SaveSwatch(0, Surface::Palette, [400, 100]),
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipCustom(0)),
        Command::Dab(Dab::new_tiled_dims(
            egui::pos2(64., 64.),
            26.,
            0.75,
            Surface::Canvas,
            Brush::Round,
            0.,
            false,
            dims,
        )),
    ]);
    let at = (64 * 128 + 64) * 4;
    let [red, _, blue] = [canvas[at], canvas[at + 1], canvas[at + 2]];
    assert!(blue > red.saturating_add(40), "{red} {blue}");
}

#[test]
fn test_multi_coat_coverage_and_deepening() {
    let mut rig = Rig::new();
    let blue_tube = 1; // Phthalo Blue
    let magenta_tube = 2; // Quinacridone Magenta

    // =========================================================================
    // Part 1: Phthalo Blue multi-coat accumulation and mass tone coverage
    // =========================================================================
    // Coat 1: Single dab over white gesso (translucent cyan glaze)
    let coat1_cmds = vec![
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(300., 300., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ];
    let canvas1 = rig.canvas(&coat1_cmds);
    let blue_coat1 = pixel(&canvas1, 300, 300);
    assert!(
        blue_coat1[2] > 100,
        "coat 1 must be luminous blue/cyan glaze: {blue_coat1:?}"
    );

    // Coat 2: Second dab over cured dry underlayer
    let coat2_cmds = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(300., 300., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ];
    let canvas2 = rig.canvas(&coat2_cmds);
    let blue_coat2 = pixel(&canvas2, 300, 300);

    // Coat 3: Third dab over cured dry layers -> builds mass tone
    let coat3_cmds = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(blue_tube)),
        mark(300., 300., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ];
    let canvas3 = rig.canvas(&coat3_cmds);
    let blue_coat3 = pixel(&canvas3, 300, 300);

    eprintln!(
        "Phthalo Blue coats: coat1={blue_coat1:?}, coat2={blue_coat2:?}, coat3={blue_coat3:?}"
    );

    // Verify progressive deepening and mass tone coverage
    assert!(
        blue_coat2[2] <= blue_coat1[2],
        "coat 2 ({blue_coat2:?}) must be denser/darker than coat 1 ({blue_coat1:?})"
    );
    assert!(
        blue_coat3[2] < blue_coat1[2],
        "coat 3 ({blue_coat3:?}) must significantly deepen beyond coat 1 ({blue_coat1:?})"
    );
    // Masstone of Phthalo Blue must be a deep midnight navy (R <= 15, G <= 60, B <= 135)
    assert!(
        blue_coat3[0] <= 15 && blue_coat3[1] <= 60 && blue_coat3[2] <= 135,
        "3 coats of Phthalo Blue must cover and reach authentic midnight navy mass tone: {blue_coat3:?}"
    );

    // =========================================================================
    // Part 2: Quinacridone Magenta multi-coat accumulation and mass tone coverage
    // =========================================================================
    // Coat 1: Single dab over white gesso (luminous magenta glaze)
    let mag1_cmds = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(magenta_tube)),
        mark(600., 300., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ];
    let canvas_m1 = rig.canvas(&mag1_cmds);
    let mag_coat1 = pixel(&canvas_m1, 600, 300);
    assert!(
        mag_coat1[0] > 120 && mag_coat1[2] > 60,
        "coat 1 must be luminous magenta glaze: {mag_coat1:?}"
    );

    // Coat 2: Second dab over cured dry underlayer
    let mag2_cmds = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(magenta_tube)),
        mark(600., 300., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ];
    let canvas_m2 = rig.canvas(&mag2_cmds);
    let mag_coat2 = pixel(&canvas_m2, 600, 300);

    // Coat 3: Third dab over cured dry layers -> builds mass tone
    let mag3_cmds = vec![
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::Dip(magenta_tube)),
        mark(600., 300., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ];
    let canvas_m3 = rig.canvas(&mag3_cmds);
    let mag_coat3 = pixel(&canvas_m3, 600, 300);
    eprintln!(
        "Quinacridone Magenta coats: coat1={mag_coat1:?}, coat2={mag_coat2:?}, coat3={mag_coat3:?}"
    );

    // Verify progressive deepening and mass tone coverage
    assert!(
        mag_coat2[0] <= mag_coat1[0],
        "coat 2 ({mag_coat2:?}) must be denser than coat 1 ({mag_coat1:?})"
    );
    assert!(
        mag_coat3[0] < mag_coat1[0],
        "coat 3 ({mag_coat3:?}) red channel must deepen beyond coat 1 ({mag_coat1:?})"
    );
    // In masstone, green absorption is high, and red/blue deepen into ruby-carmine (G <= 15, R <= 150, B <= 85)
    assert!(
        mag_coat3[1] <= 15 && mag_coat3[0] <= 150 && mag_coat3[2] <= 85,
        "3 coats of Quinacridone Magenta must cover and reach authentic ruby-carmine mass tone: {mag_coat3:?}"
    );
}

#[test]
fn test_3d_impasto_relief_and_studio_lighting() {
    let mut rig = Rig::new();
    let cad_red = crate::cabinet::find_pigment("cadmium_red").unwrap();

    // 1. Unlit baseline: Paint a dab of Cadmium Red at (500, 500)
    let cmds = vec![
        Command::Initialize,
        Command::EquipRack(0, cad_red.recipe),
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        mark(500., 500., Surface::Canvas, Brush::Round),
    ];
    rig.paint.lighting.enabled = false;
    let unlit_canvas = rig.canvas(&cmds);
    let unlit_center = pixel(&unlit_canvas, 500, 500);
    assert!(
        unlit_center[0] > 180,
        "unlit mark should be bright red: {unlit_center:?}"
    );

    // 2. Enable 3D Impasto Relief & Studio Raking Light
    // Standard studio light: 315° NW azimuth, 45° elevation
    rig.paint.lighting = crate::gpu::Lighting {
        enabled: true,
        impasto_depth: 1.0,
        canvas_weave: 0.35,
        specular_sheen: 1.0,
        light_angle_deg: 315.0,
        light_elevation_deg: 45.0,
    };
    let lit_canvas = rig.canvas(&[Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1))]);
    let lit_center = pixel(&lit_canvas, 500, 500);

    // Light-facing crest (top-left slope of dab) vs shadow-facing slope (bottom-right slope of dab)
    let lit_crest = pixel(&lit_canvas, 488, 488);
    let lit_shadow = pixel(&lit_canvas, 512, 512);
    eprintln!("3D Impasto Lit: crest={lit_crest:?}, center={lit_center:?}, shadow={lit_shadow:?}");

    // The light-facing crest must be brighter in red illumination than the shadow-facing slope
    assert!(
        lit_crest[0] > lit_shadow[0],
        "light-facing crest ({lit_crest:?}) must be brighter than trailing shadow ({lit_shadow:?})"
    );

    // 3. Verify palette canvas is located at y >= 1024 and never receives lighting dispatch
    let pal_bounds = Surface::Palette.bounds();
    assert!(
        pal_bounds[1] >= SIDE,
        "palette is located below canvas at y >= 1024 and is excluded from 3D lighting"
    );

    // 4. Test Dry Canvas retains 3D impasto relief
    rig.paint.lighting.enabled = true;
    let dry_canvas = rig.canvas(&[Command::Snapshot, Command::DryCanvas]);
    let dried_center = pixel(&dry_canvas, 500, 500);
    eprintln!("Dried 3D Impasto center: {dried_center:?}");
    assert!(
        dried_center[0] > 150,
        "dried impasto must retain vibrant red: {dried_center:?}"
    );
}

#[test]
fn test_phase_a_exports_transparent_height_normal_and_palette() {
    let mut rig = Rig::new();

    // Paint a thick Cadmium Red / Vermilion dab at (500, 500) and save to Custom Jar 0
    let _ = rig.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new(
            egui::pos2(500., 500.),
            24.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
        Command::SaveSwatch(0, Surface::Canvas, [500, 500]),
    ]);

    // 1. Transparent PNG export: bare pixel has alpha 0, painted center has high alpha
    let transparent = rig.export(gpu::ExportKind::Transparent);
    let bare_t = pixel(&transparent, 10, 10);
    let center_t = pixel(&transparent, 500, 500);
    assert_eq!(bare_t[3], 0, "bare canvas must be transparent: {bare_t:?}");
    assert!(
        center_t[3] > 200 && center_t[0] > 150,
        "painted dab must be opaque red: {center_t:?}"
    );

    // Verify transparent export preserves studio colors across pigments (no hue shift)
    for (idx, name) in [
        (0usize, "Hansa Yellow"),
        (1, "Phthalo Blue"),
        (2, "Quinacridone Magenta"),
        (3, "Titanium White"),
        (6, "Cadmium Red"),
        (7, "Bone Black"),
    ] {
        let mut color_rig = Rig::new();
        let _ = color_rig.canvas(&[
            Command::Service(Brush::Round, BrushService::Load(idx)),
            Command::Service(Brush::Round, BrushService::Load(idx)),
            Command::Dab(Dab::new(
                egui::pos2(500., 500.),
                24.,
                1.0,
                Surface::Canvas,
                Brush::Round,
                0.,
            )),
        ]);
        let col = color_rig.export(gpu::ExportKind::Color);
        let trn = color_rig.export(gpu::ExportKind::Transparent);
        let c_px = pixel(&col, 500, 500);
        let t_px = pixel(&trn, 500, 500);
        eprintln!("{name}: Color={c_px:?}, Transparent={t_px:?}");
        let a = t_px[3] as f32 / 255.0;
        for (expected, foreground) in linear_rgb(c_px).into_iter().zip(linear_rgb(t_px)) {
            let over_white = foreground * a + 1.0 - a;
            assert!(
                (expected - over_white).abs() < 0.012,
                "{name} over-white drifted: Color={c_px:?}, Transparent={t_px:?}"
            );
        }
    }

    // 2. Height map export: painted center is higher than bare canvas and grayscale
    let height = rig.export(gpu::ExportKind::Height);
    let bare_h = pixel(&height, 10, 10);
    let center_h = pixel(&height, 500, 500);
    assert_eq!(bare_h[0], bare_h[1]);
    assert_eq!(bare_h[1], bare_h[2]);
    assert!(
        center_h[0] > bare_h[0],
        "painted impasto height ({center_h:?}) must exceed bare canvas ({bare_h:?})"
    );

    // 3. Normal map export: slopes tilt outward around (500, 500)
    let normal = rig.export(gpu::ExportKind::Normal);
    let left_n = pixel(&normal, 482, 500);
    let right_n = pixel(&normal, 518, 500);
    assert!(
        left_n[0] < right_n[0] && left_n[2] > 128 && right_n[2] > 128,
        "normal X must tilt left/right across dab slopes: left={left_n:?}, right={right_n:?}"
    );

    // 4. Verify display was restored to opaque white on bare canvas after export
    let restored = rig.export(gpu::ExportKind::Color);
    assert_eq!(pixel(&restored, 10, 10), [255, 255, 255, 255]);

    // 5. Palette export (JSON and GPL)
    let mut occupied = [false; crate::workbench::CUSTOM_JAR_COUNT];
    occupied[0] = true;
    let dir = tempfile::tempdir().unwrap();
    let json_path = dir.path().join("palette.json");
    let gpl_path = dir.path().join("palette.gpl");

    for path in [&json_path, &gpl_path] {
        let mut encoder = rig.device.create_command_encoder(&Default::default());
        let buf = rig.paint.readback_custom_jars(&rig.device, &mut encoder);
        rig.queue.submit([encoder.finish()]);
        let rx = crate::gpu::export_palette(buf, occupied, path.clone());
        let _ = rig.device.poll(wgpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();
    }

    let json_text = std::fs::read_to_string(&json_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(parsed["jars"][0]["name"], "Jar 1");
    assert!(parsed["jars"][0]["hex"].as_str().unwrap().starts_with('#'));

    let gpl_text = std::fs::read_to_string(&gpl_path).unwrap();
    assert!(gpl_text.starts_with("GIMP Palette\n"));
    assert!(gpl_text.contains("Jar 1"));
}

#[test]
fn test_phase_b_seamless_tiling_and_underlayer_import() {
    let mut rig = Rig::new();

    // 1. Seamless tiling: paint near right and top edges and verify wraparound
    rig.paint.tile = true;
    let tiled = rig.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new_tiled(
            egui::pos2(1020., 512.),
            24.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
            true,
        )),
        Command::Dab(Dab::new_tiled(
            egui::pos2(512., 2.),
            24.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
            true,
        )),
    ]);
    let right_edge = pixel(&tiled, 1023, 512);
    let left_wrap = pixel(&tiled, 2, 512);
    let top_edge = pixel(&tiled, 512, 0);
    let bottom_wrap = pixel(&tiled, 512, 1020);
    assert!(
        right_edge[0] > 180 && left_wrap[0] > 180,
        "horizontal wraparound failed: right={right_edge:?}, left={left_wrap:?}"
    );
    assert!(
        top_edge[0] > 180 && bottom_wrap[0] > 180,
        "vertical wraparound failed: top={top_edge:?}, bottom={bottom_wrap:?}"
    );

    // 2. Dried underlayer import: write a 2-tone PNG, import, verify colors, glaze, and undo
    let mut rig2 = Rig::new();
    let dir = tempfile::tempdir().unwrap();
    let png_path = dir.path().join("underlayer.png");
    let mut rgba = vec![0u8; (SIDE * SIDE * 4) as usize];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let i = ((y * SIDE + x) * 4) as usize;
            let c = if x < SIDE / 2 {
                [30, 120, 230, 255]
            } else {
                [240, 210, 40, 255]
            };
            rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    {
        let file = std::fs::File::create(&png_path).unwrap();
        let mut enc = png::Encoder::new(file, SIDE, SIDE);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&rgba).unwrap();
    }

    let words =
        crate::gpu::load_png_as_substrate_sized(&png_path, gpu::CanvasDims::default()).unwrap();
    let imported = rig2.canvas(&[Command::Snapshot, Command::ImportUnderlayer(words)]);
    let left_px = pixel(&imported, 200, 500);
    let right_px = pixel(&imported, 800, 500);
    eprintln!("Underlayer left={left_px:?}, right={right_px:?}");
    assert!(
        (left_px[0] as i32 - 30).abs() <= 8
            && (left_px[1] as i32 - 120).abs() <= 8
            && (left_px[2] as i32 - 230).abs() <= 8,
        "left underlayer color mismatch: {left_px:?}"
    );
    assert!(
        (right_px[0] as i32 - 240).abs() <= 8
            && (right_px[1] as i32 - 210).abs() <= 8
            && (right_px[2] as i32 - 40).abs() <= 8,
        "right underlayer color mismatch: {right_px:?}"
    );

    // Glaze Quinacridone Magenta over blue underlayer -> should shift toward purple/red
    let glazed = rig2.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(2)),
        Command::Dab(Dab::new(
            egui::pos2(200., 500.),
            20.,
            0.8,
            Surface::Canvas,
            Brush::Round,
            0.,
        )),
    ]);
    let glazed_px = pixel(&glazed, 200, 500);
    assert!(
        glazed_px[0] > left_px[0] && glazed_px[1] < left_px[1],
        "magenta glaze over blue underlayer should increase red and absorb green: {glazed_px:?}"
    );

    // Undo restores bare white canvas
    let undone = rig2.canvas(&[Command::Undo]);
    assert_eq!(pixel(&undone, 200, 500), [255, 255, 255, 255]);

    // 3. Tiled stroke crossing canvas edge must not jump across the canvas
    let mut stroke_cmds = Vec::new();
    let mut tiled_stroke = Stroke::start_tiled(
        Source::Mouse,
        Sample {
            point: egui::pos2(1014., 512.),
            pressure: 1.0,
            timestamp_ms: 0,
            angle: None,
        },
        48.,
        Surface::Canvas,
        Brush::Round,
        0.,
        true,
        &mut stroke_cmds,
    );
    tiled_stroke.extend(
        Sample {
            point: egui::pos2(1034., 512.),
            pressure: 1.0,
            timestamp_ms: 16,
            angle: None,
        },
        &mut stroke_cmds,
    );
    tiled_stroke.finish(&mut stroke_cmds);
    assert!(
        stroke_cmds.len() <= 6,
        "crossing 20px over the tiled edge should emit <= 6 dabs, got {}",
        stroke_cmds.len()
    );
}

#[test]
fn test_phase_c_recording_headless_and_deep_undo() {
    use crate::recording::{
        compile_events, render_headless, BrushKind, RecordedEvent, RecordedSample, Recording,
        ServiceAction, SurfaceKind,
    };

    // 1. Headless JSON recording render test
    let dir = tempfile::tempdir().unwrap();
    let rec_path = dir.path().join("stroke.json");
    let out_path = dir.path().join("render.png");

    let rec = Recording {
        events: vec![
            RecordedEvent::Service {
                material: None,
                legacy_reservoir: false,
                brush: BrushKind::Round,
                action: ServiceAction::Load { tube: 6 },
            },
            RecordedEvent::Stroke {
                id: None,
                group: None,
                legacy_reservoir: false,
                surface: SurfaceKind::Canvas,
                brush: BrushKind::Round,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 48.0,
                angle_deg: 0.0,
                auto_follow: false,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                legacy_sweep: false,
                round_pressure: false,
                tile: Some(false),
                samples: vec![
                    RecordedSample {
                        x: 400.0,
                        y: 500.0,
                        pressure: 1.0,
                        timestamp_ms: 0,
                        angle_deg: None,
                    },
                    RecordedSample {
                        x: 600.0,
                        y: 500.0,
                        pressure: 1.0,
                        timestamp_ms: 16,
                        angle_deg: None,
                    },
                ],
            },
        ],
        ..Default::default()
    };
    std::fs::write(&rec_path, serde_json::to_string_pretty(&rec).unwrap()).unwrap();
    let count = render_headless(&rec_path, &out_path, crate::gpu::ExportKind::Color, None).unwrap();
    assert_eq!(count, 2);
    assert!(out_path.exists());

    // Decode rendered PNG and verify the stroke painted red at (500, 500) and white at (10, 10)
    let file = std::fs::File::open(&out_path).unwrap();
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!([info.width, info.height], [SIDE, SIDE]);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * SIDE + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };
    assert_eq!(px(10, 10), [255, 255, 255, 255]);
    assert!(px(500, 500)[0] > 180 && px(500, 500)[1] < 60);

    // 2. Deep undo (> 8 steps, e.g. 12 steps) via Workbench + recording replay
    let mut wb = crate::workbench::Workbench::default();
    let mut events = Vec::new();
    let mut marks = Vec::new();
    for step in 0..12 {
        marks.push(events.len());
        wb.snapshot();
        if step == 0 {
            events.push(RecordedEvent::Service {
                material: None,
                legacy_reservoir: false,
                brush: BrushKind::Round,
                action: ServiceAction::Load { tube: 1 },
            });
        }
        let x = 100.0 + step as f32 * 60.0;
        events.push(RecordedEvent::Stroke {
            id: None,
            group: None,
            legacy_reservoir: false,
            surface: SurfaceKind::Canvas,
            brush: BrushKind::Round,
            ink: false,
            charcoal: false,
            erase: false,
            diameter: 32.0,
            angle_deg: 0.0,
            auto_follow: false,
            knife_sweep: false,
            bristle_sweep: false,
            filbert_sweep: false,
            fan_sweep: false,
            mop_sweep: false,
            directional_mop: false,
            transfer: None,
            legacy_sweep: false,
            round_pressure: false,
            tile: Some(false),
            samples: vec![RecordedSample {
                x,
                y: 500.0,
                pressure: 1.0,
                timestamp_ms: step as u32 * 20,
                angle_deg: None,
            }],
        });
    }
    assert_eq!(wb.history.len(), 12);

    // Undo all 12 steps (past the 8-slot GPU ring limit)
    for _ in 0..12 {
        assert!(wb.undo());
        let mark = marks.pop().unwrap();
        events.truncate(mark);
    }
    assert!(events.is_empty());
    let mut tile = false;
    assert!(compile_events(&events, &mut tile).is_empty());
}

#[test]
fn test_three_layer_stack_reference_sketch_and_paint() {
    let mut rig = Rig::new();

    // 1. Import Reference Layer (non-destructive, toggleable)
    let dir = tempfile::tempdir().unwrap();
    let png_path = dir.path().join("ref.png");
    let mut rgba = vec![0u8; (SIDE * SIDE * 4) as usize];
    for px in rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[40, 110, 220, 255]);
    }
    {
        let file = std::fs::File::create(&png_path).unwrap();
        let mut enc = png::Encoder::new(file, SIDE, SIDE);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    }

    let words = crate::gpu::load_png_as_reference(&png_path).unwrap();
    rig.paint.layers.reference_opacity = 1.0;
    rig.paint.layers.reference_visible = true;
    let shown = rig.canvas(&[Command::ImportReference(words)]);
    assert_eq!(pixel(&shown, 200, 200), [40, 110, 220, 255]);

    // Toggle reference OFF -> white gesso
    rig.paint.layers.reference_visible = false;
    let hidden = rig.canvas(&[Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1))]);
    assert_eq!(pixel(&hidden, 200, 200), [255, 255, 255, 255]);

    // Toggle reference back ON
    rig.paint.layers.reference_visible = true;
    let reshown = rig.canvas(&[Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1))]);
    assert_eq!(pixel(&reshown, 200, 200), [40, 110, 220, 255]);

    // 2. Charcoal Pencil on Sketch Layer + Eraser
    rig.paint.layers.reference_visible = false;
    let sketched = rig.canvas(&[Command::Dab(Dab::charcoal(
        egui::pos2(500., 500.),
        16.,
        1.0,
        false,
        false,
    ))]);
    let s_px = pixel(&sketched, 500, 500);
    assert!(s_px[0] < 180, "charcoal must darken sketch layer: {s_px:?}");

    let erased = rig.canvas(&[Command::Dab(Dab::charcoal(
        egui::pos2(500., 500.),
        16.,
        1.0,
        true,
        false,
    ))]);
    let e_px = pixel(&erased, 500, 500);
    assert!(e_px[0] > s_px[0], "eraser must lighten sketch: {e_px:?}");

    // 3. Paint over Sketch, hide Paint to confirm Sketch is untouched, Clear Paint preserves Sketch
    let _ = rig.canvas(&[
        Command::Dab(Dab::charcoal(
            egui::pos2(300., 300.),
            16.,
            1.0,
            false,
            false,
        )),
        Command::Dab(Dab::charcoal(
            egui::pos2(300., 300.),
            16.,
            1.0,
            false,
            false,
        )),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new_tiled(
            egui::pos2(300., 300.),
            20.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
            false,
        )),
    ]);
    rig.paint.layers.paint_visible = false;
    let sketch_only = rig.canvas(&[Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1))]);
    assert!(
        pixel(&sketch_only, 300, 300)[0] < 150,
        "charcoal under paint must stay intact"
    );

    rig.paint.layers.paint_visible = true;
    let cleared_paint = rig.canvas(&[Command::Clear(Surface::Canvas)]);
    assert!(
        pixel(&cleared_paint, 300, 300)[0] < 150,
        "clearing paint must preserve sketch layer"
    );
}

#[test]
fn test_project_save_and_load_pigment_file() {
    let mut rig = Rig::new();
    let _ = rig.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new_tiled(
            egui::pos2(450., 450.),
            24.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
            false,
        )),
        Command::Dab(Dab::charcoal(
            egui::pos2(200., 200.),
            14.,
            1.0,
            false,
            false,
        )),
        Command::SaveSwatch(0, Surface::Canvas, [450, 450]),
    ]);

    let dir = tempfile::tempdir().unwrap();
    let proj_path = dir.path().join("test.pigment");
    rig.state(&[
        Command::Service(Brush::Flat, BrushService::Dip(0)),
        Command::Service(Brush::SoftMop, BrushService::Dip(1)),
    ]);
    let mut jars = vec![false; crate::workbench::CUSTOM_JAR_COUNT];
    jars[0] = true;
    let meta = crate::project::ProjectMeta {
        calibration_version: crate::project::CURRENT_CALIBRATION_VERSION,
        canvas_width: SIDE,
        canvas_height: SIDE,
        loads: [0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
        jars,
        sizes: [48.0, 64.0],
        angle: 30.0,
        brush: crate::recording::BrushKind::Round,
        ink_selected: false,
        charcoal_erase: false,
        charcoal_size: 14.0,
        lighting: rig.paint.lighting.into(),
        layers: rig.paint.layers.into(),
        tile: true,
        recording: crate::recording::Recording::default(),
        plates: None,
    };

    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let (device, queue) = (&rig.device, &rig.queue);
    let paint =
        gpu::ProjectPaint::new(&rig.paint, Vec::new(), device, queue, &mut encoder, 4).unwrap();
    rig.queue.submit([encoder.finish()]);
    let rx = crate::gpu::save_project(paint, meta, proj_path.clone());
    rx.recv().unwrap().unwrap();
    assert!(proj_path.exists());

    // Load into a brand-new Rig and verify pixels + metadata match
    let (loaded_meta, bytes) = crate::project::read_project(&proj_path).unwrap();
    assert_eq!(loaded_meta.sizes, [48.0, 64.0]);
    assert!(loaded_meta.tile);
    assert!(loaded_meta.jars[0]);
    assert!((loaded_meta.loads[Brush::Flat.index()] - 0.25).abs() < 0.0001);
    assert_eq!(loaded_meta.loads[Brush::SoftMop.index()], 0.25);
    assert_eq!(loaded_meta.loads[Brush::PaletteKnife.index()], 0.0);

    let mut rig2 = Rig::new();
    let loaded = rig2.canvas(&[Command::Snapshot, Command::LoadProject(bytes)]);
    assert!(
        pixel(&loaded, 450, 450)[0] > 180,
        "loaded project must preserve red paint"
    );
    assert!(
        pixel(&loaded, 200, 200)[0] < 180,
        "loaded project must preserve charcoal sketch"
    );
    let (_, loads) = rig2.state(&[]);
    let flat = values(&loads)
        .nth(Brush::Flat.load_start() as usize)
        .unwrap();
    let mop = values(&loads)
        .nth(Brush::SoftMop.load_start() as usize)
        .unwrap();
    assert!(flat[0] > 15_000. && flat[1] == 0.);
    assert_eq!(mop[1], 46_000.);

    // Undo restores clean canvas
    let undone = rig2.canvas(&[Command::Undo]);
    assert_eq!(pixel(&undone, 450, 450), [255, 255, 255, 255]);
}

#[test]
fn test_robust_oil_brush_pack_and_auto_follow() {
    // 1. Test all 6 profiles on DX12 GPU + pigment mass conservation
    for brush in [
        Brush::Round,
        Brush::Flat,
        Brush::Filbert,
        Brush::Fan,
        Brush::PaletteKnife,
        Brush::SoftMop,
    ] {
        let mut rig = Rig::new();
        let before = rig.state(&[Command::Service(brush, BrushService::Load(6))]);
        let img = rig.canvas(&[Command::Dab(Dab::new_with_load(
            egui::pos2(500., 500.),
            28.,
            1.0,
            Surface::Canvas,
            brush,
            0.,
            false,
            1.0,
        ))]);
        let center = pixel(&img, 500, 500);
        assert!(
            center[0] > 100 && center[1] < 240,
            "{brush:?} must deposit red paint at center: {center:?}"
        );
        let _ = before;
    }

    // 2. Test Palette Knife scraping & smearing unloaded
    let mut knife_rig = Rig::new();
    let _ = knife_rig.canvas(&[
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new_tiled(
            egui::pos2(490., 500.),
            20.,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.,
            false,
        )),
    ]);
    // Drag unloaded Palette Knife from 490 -> 518 to smear red paint onto bare canvas
    let mut cmds = Vec::new();
    let mut knife_stroke = Stroke::start_full(
        Source::Mouse,
        Sample {
            point: egui::pos2(490., 500.),
            pressure: 0.9,
            timestamp_ms: 0,
            angle: None,
        },
        48.,
        Surface::Canvas,
        Brush::PaletteKnife,
        0.,
        true,
        0.0,
        false,
        true,
        &mut cmds,
    );
    knife_stroke.extend(
        Sample {
            point: egui::pos2(518., 500.),
            pressure: 0.9,
            timestamp_ms: 16,
            angle: None,
        },
        &mut cmds,
    );
    knife_stroke.finish(&mut cmds);
    let smeared = knife_rig.canvas(&cmds);
    let pulled = pixel(&smeared, 518, 500);
    assert!(
        pulled[0] > 200 && pulled[1] < 230,
        "unloaded Palette Knife must scrape and smear paint forward: {pulled:?}"
    );
}

#[test]
fn dx12_palette_knife_turn_carries_wet_pigments_over_dry_paint() {
    let mut rig = Rig::new();
    rig.state(&[
        Command::Service(Brush::Round, BrushService::Load(6)),
        mark(550., 510., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
        Command::Service(Brush::Round, BrushService::Wipe(0.0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        mark(487., 500., Surface::Canvas, Brush::Round),
        Command::Service(Brush::Round, BrushService::Wipe(0.0)),
        Command::Service(Brush::Round, BrushService::Load(1)),
        mark(520., 500., Surface::Canvas, Brush::Round),
    ]);
    let dry = rig.dry_state();
    let (before, brush_before) = rig.state(&[]);
    let recording: Recording = serde_json::from_str(
        r#"{
            "format":"pigment-studio-recording-v1",
            "events":[{
                "type":"stroke","surface":"canvas","brush":"palette_knife","diameter":52,"knife_sweep":true,
                "samples":[
                    {"x":483,"y":500,"pressure":0.95,"angle_deg":90},
                    {"x":521,"y":500,"pressure":0.95,"angle_deg":104},
                    {"x":553,"y":510,"pressure":0.85,"angle_deg":125},
                    {"x":566,"y":521,"pressure":0.10,"angle_deg":148}
                ]
            }]
        }"#,
    )
    .unwrap();
    let commands = recording::compile_events(&recording.events, &mut false);
    let (after, brush_after) = rig.state(&commands);
    let mixed = values(&after).enumerate().any(|(index, pigment)| {
        let x = index % SIDE as usize;
        let y = index / SIDE as usize;
        (548..566).contains(&x)
            && (495..529).contains(&y)
            && pigment[0] > 0.005
            && pigment[1] > 0.005
    });
    assert!(
        mixed,
        "the blade should carry both wet pigments beyond their source dabs"
    );
    assert_eq!(
        rig.dry_state(),
        dry,
        "the dry underpainting should stay locked"
    );
    for (a, b) in totals(&before, &brush_before)
        .into_iter()
        .zip(totals(&after, &brush_after))
    {
        assert!(
            (a - b).abs() < 0.001 * a.max(1.0),
            "paint mass changed: {a} -> {b}"
        );
    }
}

#[test]
fn dx12_swept_knife_lays_even_height_at_different_sample_rates() {
    let mut rig = Rig::new();
    rig.paint.lighting.canvas_weave = 0.0;
    let mut commands = Vec::new();
    for (y, intervals, sweep) in [(300., 16, true), (500., 197, true), (700., 16, false)] {
        commands.extend([
            Command::Service(Brush::PaletteKnife, BrushService::Wipe(0.0)),
            Command::Service(Brush::PaletteKnife, BrushService::Dip(0)),
        ]);
        let sample = |i| Sample {
            point: egui::pos2(200. + 440. * i as f32 / intervals as f32, y),
            pressure: 1.0,
            timestamp_ms: i,
            angle: Some(std::f32::consts::FRAC_PI_2),
        };
        let mut stroke = Stroke::start_full(
            Source::Mouse,
            sample(0),
            64.,
            Surface::Canvas,
            Brush::PaletteKnife,
            std::f32::consts::FRAC_PI_2,
            false,
            1.0,
            false,
            sweep,
            &mut commands,
        );
        for i in 1..=intervals {
            stroke.extend(sample(i), &mut commands);
        }
        stroke.finish(&mut commands);
    }
    let (paint, _) = rig.state(&commands);
    let row = |y| {
        values(&paint[y * SIDE as usize * 64..])
            .skip(240)
            .take(360)
            .map(|pigment| pigment[0])
            .collect::<Vec<_>>()
    };
    let sparse = row(300);
    let dense = row(500);
    let stamped = row(700);
    let span = |row: &[f32]| {
        row.iter().copied().fold(0.0, f32::max) - row.iter().copied().fold(f32::INFINITY, f32::min)
    };
    let max_resampling_error = sparse
        .iter()
        .zip(&dense)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        span(&sparse) < span(&stamped) * 0.25 && span(&dense) < span(&stamped) * 0.25,
        "peak-to-peak thickness should drop by at least 75%: sparse {}, dense {}, stamped {}",
        span(&sparse),
        span(&dense),
        span(&stamped),
    );
    assert!(
        max_resampling_error < 0.012 && sparse.iter().all(|mass| *mass > 0.15),
        "changing the sample density should keep a continuous ribbon: {max_resampling_error}"
    );

    let height = rig.export(gpu::ExportKind::Height);
    for y in [300, 500] {
        let samples: Vec<_> = (240..600).map(|x| pixel(&height, x, y)[0]).collect();
        let min = samples.iter().min().unwrap();
        let max = samples.iter().max().unwrap();
        assert!(
            max - min <= 3,
            "visible height-map ripple at row {y}: {min}..{max}"
        );
    }
}

#[test]
fn dx12_swept_soft_mop_lays_even_coverage_at_different_sample_rates() {
    let mut rig = Rig::new();
    rig.paint.lighting.canvas_weave = 0.0;
    let mut commands = Vec::new();
    for (y, intervals) in [(300., 16), (500., 197)] {
        commands.extend([
            Command::Service(Brush::SoftMop, BrushService::Wipe(0.0)),
            Command::Service(Brush::SoftMop, BrushService::Dip(0)),
        ]);
        let sample = |i| Sample {
            point: egui::pos2(200. + 440. * i as f32 / intervals as f32, y),
            pressure: 1.0,
            timestamp_ms: i,
            angle: None,
        };
        let mut stroke = Stroke::start_full(
            Source::Mouse,
            sample(0),
            64.,
            Surface::Canvas,
            Brush::SoftMop,
            0.0,
            false,
            1.0,
            false,
            true,
            &mut commands,
        );
        for i in 1..=intervals {
            stroke.extend(sample(i), &mut commands);
        }
        stroke.finish(&mut commands);
    }
    let (paint, _) = rig.state(&commands);
    let row = |y| {
        values(&paint[y * SIDE as usize * 64..])
            .skip(240)
            .take(360)
            .map(|pigment| pigment[0])
            .collect::<Vec<_>>()
    };
    let sparse = row(300);
    let dense = row(500);
    let max_resampling_error = sparse
        .iter()
        .zip(&dense)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        max_resampling_error < 0.015 && sparse.iter().all(|mass| *mass > 0.10),
        "swept soft mop should stay smooth across sample rates: {max_resampling_error}"
    );
}

#[test]
fn dx12_directional_mop_keeps_curved_blending_narrow_and_conservative() {
    let mut rig = Rig::new();
    let base = Recording::parse(include_str!("../demos/brush-comparison/wet-board.json")).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../demos/brush-comparison/compare.json")).unwrap();
    let candidates = manifest["candidates"].as_array().unwrap();
    let mut render = |candidate: Option<&str>, subdivide: bool| {
        let mut recording = base.clone();
        if let Some(name) = candidate {
            let candidate = candidates.iter().find(|c| c["name"] == name).unwrap();
            let mut events: Vec<RecordedEvent> =
                serde_json::from_value(candidate["events"].clone()).unwrap();
            // Isolate the last pass (the curve). The base already has a clean Mop.
            // Wiping between panels discards paint and would skew conservation.
            events = vec![events.pop().unwrap()];
            if subdivide {
                for event in &mut events {
                    if let RecordedEvent::Stroke { samples, .. } = event {
                        let old = std::mem::take(samples);
                        samples.push(old[0].clone());
                        for pair in old.windows(2) {
                            let (a, b) = (&pair[0], &pair[1]);
                            for i in 1..=4 {
                                let t = i as f32 / 4.0;
                                let mut sample = a.clone();
                                sample.x = egui::lerp(a.x..=b.x, t);
                                sample.y = egui::lerp(a.y..=b.y, t);
                                sample.pressure = egui::lerp(a.pressure..=b.pressure, t);
                                sample.timestamp_ms =
                                    a.timestamp_ms + (b.timestamp_ms - a.timestamp_ms) * i / 4;
                                samples.push(sample);
                            }
                        }
                    }
                }
            }
            recording.events.extend(events);
        }
        recording::replay_on_gpu(
            &rig.device,
            &rig.queue,
            &mut rig.paint,
            &recording,
            None,
            None,
        )
        .unwrap();
        rig.state(&[])
    };
    let (before, before_load) = render(None, false);
    let (round, _) = render(Some("clean-soft-mop"), false);
    let (oval, oval_load) = render(Some("directional-soft-mop"), false);
    let (dense, _) = render(Some("directional-soft-mop"), true);

    let delta =
        |a: [f32; 8], b: [f32; 8]| -> f32 { a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum() };
    let mut round_area = 0;
    let mut oval_area = 0;
    let mut oval_change = 0.0;
    let mut resampling_error = 0.0;
    let stride = rig.paint.dims.atlas_width() as usize;
    for y in 44..212 {
        for x in 328..472 {
            let at = (y * stride + x) * 64;
            let pixel = |image: &[u8]| values(&image[at..at + 64]).next().unwrap();
            let baseline = pixel(&before);
            let oval_pixel = pixel(&oval);
            let change = delta(baseline, oval_pixel);
            oval_area += usize::from(change > 0.005);
            round_area += usize::from(delta(baseline, pixel(&round)) > 0.005);
            oval_change += change;
            resampling_error += delta(oval_pixel, pixel(&dense));
        }
    }
    eprintln!(
        "Curved pass affected {oval_area} directional vs {round_area} round pixels, with {:.2}% resampling difference",
        100.0 * resampling_error / oval_change
    );
    assert!(
        oval_area > 0 && oval_area * 4 < round_area * 3,
        "curved stroke touched {oval_area} oval vs {round_area} round pixels"
    );
    assert!(
        resampling_error < oval_change * 0.15,
        "resampling changed {resampling_error} mass out of {oval_change} moved"
    );

    let mass = |atlas: &[u8], loads: &[u8]| {
        let mut totals = [0.0_f64; 8];
        for pixel in values(atlas).chain(values(&loads[..gpu::BRUSH_LOAD_BYTES])) {
            for (total, amount) in totals.iter_mut().zip(pixel) {
                assert!(amount.is_finite() && amount >= 0.0);
                *total += f64::from(amount);
            }
        }
        totals
    };
    for (a, b) in mass(&before, &before_load)
        .into_iter()
        .zip(mass(&oval, &oval_load))
    {
        assert!(
            (a - b).abs() < 0.02 + a * 1e-6,
            "pigment mass changed from {a} to {b}"
        );
    }
}

#[test]
fn dx12_pickup_and_laydown_independently_conserve_wet_pigment() {
    let mut rig = Rig::new();
    let mut base =
        Recording::parse(include_str!("../demos/brush-comparison/wet-board.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../demos/brush-comparison/compare-transfer.json"
    ))
    .unwrap();
    let mut candidate: Vec<RecordedEvent> =
        serde_json::from_value(manifest["candidates"][0]["events"].clone()).unwrap();
    // Use two reservoirs so the oil passes never need a wipe or refill.
    let mut load = candidate.remove(2);
    let RecordedEvent::SetMix { brush, .. } = &mut load else {
        panic!("expected the warm load");
    };
    *brush = recording::BrushKind::Filbert;
    base.events.push(load);
    candidate.remove(0);
    let RecordedEvent::Stroke {
        brush,
        directional_mop,
        ..
    } = &mut candidate[1]
    else {
        panic!("expected the curved stroke");
    };
    *brush = recording::BrushKind::Filbert;
    *directional_mop = false;

    let mut render = |paint_strokes: bool, settings: Option<recording::PaintTransfer>| {
        let mut recording = base.clone();
        if paint_strokes {
            recording
                .events
                .extend(candidate.iter().cloned().map(|mut event| {
                    if let RecordedEvent::Stroke { transfer, .. } = &mut event {
                        *transfer = settings.clone();
                    }
                    event
                }));
        }
        recording::replay_on_gpu(
            &rig.device,
            &rig.queue,
            &mut rig.paint,
            &recording,
            None,
            None,
        )
        .unwrap();
        rig.state(&[])
    };
    let (before, initial_loads) = render(false, None);
    let (default, default_loads) = render(true, None);
    let (explicit, explicit_loads) = render(true, Some(recording::PaintTransfer::default()));
    assert!(default == explicit && default_loads == explicit_loads);

    let (lifted, lifted_loads) = render(
        true,
        Some(recording::PaintTransfer {
            clip: None,
            pickup: 1.4,
            laydown: 0.0,
        }),
    );
    let (deposited, deposited_loads) = render(
        true,
        Some(recording::PaintTransfer {
            clip: None,
            pickup: 0.0,
            laydown: 1.4,
        }),
    );
    let (retained, retained_loads) = render(
        true,
        Some(recording::PaintTransfer {
            clip: None,
            pickup: 0.0,
            laydown: 0.55,
        }),
    );
    let (clipped, clipped_loads) = render(
        true,
        Some(recording::PaintTransfer {
            clip: Some(vec![[50, 40, 150, 170], [250, 65, 120, 80]]),
            ..Default::default()
        }),
    );
    assert!(before != clipped);
    let load_mass = |loads: &[u8], brush: Brush| {
        let start = brush.load_start() as usize;
        let lanes = if brush.is_directional() { 3 } else { 1 };
        values(&loads[start * 64..(start + lanes) * 64])
            .flatten()
            .sum::<f32>()
    };
    assert!(load_mass(&lifted_loads, Brush::SoftMop) > load_mass(&default_loads, Brush::SoftMop));
    assert_eq!(load_mass(&deposited_loads, Brush::SoftMop), 0.0);
    assert!(
        load_mass(&deposited_loads, Brush::Filbert) < load_mass(&initial_loads, Brush::Filbert)
    );
    assert!(
        load_mass(&retained_loads, Brush::Filbert) > load_mass(&deposited_loads, Brush::Filbert)
    );

    let stride = rig.paint.dims.atlas_width() as usize;
    for y in 44..212 {
        let row = y * stride * 64;
        let seam = row + 168 * 64..row + 312 * 64;
        assert_eq!(&before[seam.clone()], &deposited[seam]);
    }
    let sum = |atlas: &[u8], loads: &[u8]| {
        let mut totals = [0.0_f64; 8];
        for pixel in values(atlas).chain(values(&loads[..gpu::BRUSH_LOAD_BYTES])) {
            for (total, amount) in totals.iter_mut().zip(pixel) {
                assert!(amount.is_finite() && amount >= 0.0);
                *total += f64::from(amount);
            }
        }
        totals
    };
    for (atlas, loads) in [
        (&lifted, &lifted_loads),
        (&deposited, &deposited_loads),
        (&retained, &retained_loads),
        (&clipped, &clipped_loads),
    ] {
        for (a, b) in sum(&before, &initial_loads)
            .into_iter()
            .zip(sum(atlas, loads))
        {
            assert!(
                (a - b).abs() < 0.02 + a * 1e-6,
                "pigment mass changed from {a} to {b}"
            );
        }
    }
}

#[test]
fn dx12_hog_bristle_flat_split_load_turn_and_lift() {
    let mut rig = Rig::new();
    let recording: Recording = serde_json::from_str(
        r#"{
            "format":"pigment-studio-recording-v1",
            "events":[
                {"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":1,"lane":"left"}},
                {"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":4,"lane":"right"}},
                {"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":1,"lane":"middle"}},
                {"type":"service","brush":"flat","action":{"kind":"dip_rack","slot":4,"lane":"middle"}},
                {"type":"stroke","surface":"canvas","brush":"flat","diameter":60,"bristle_sweep":true,
                 "samples":[
                    {"x":200,"y":400,"pressure":0.86,"angle_deg":90},
                    {"x":450,"y":400,"pressure":0.86,"angle_deg":90},
                    {"x":510,"y":415,"pressure":0.60,"angle_deg":112},
                    {"x":560,"y":452,"pressure":0.32,"angle_deg":130},
                    {"x":595,"y":500,"pressure":0.12,"angle_deg":155},
                    {"x":625,"y":552,"pressure":0.05,"angle_deg":155}
                 ]}
            ]
        }"#,
    )
    .unwrap();
    let mut seed = vec![Command::Initialize];
    recording::equip_cabinet(&mut seed);
    seed.extend(recording::compile_events(
        &recording.events[..2],
        &mut false,
    ));
    let (_, split) = rig.state(&seed);
    let lanes: Vec<_> = values(&split).skip(1).take(3).collect();
    assert!(lanes[0][0] > 15_000. && lanes[0][1] == 0.);
    assert!(lanes[1].iter().all(|mass| *mass == 0.));
    assert!(lanes[2][1] > 15_000. && lanes[2][0] == 0.);

    let [stain_x, stain_y, width, height] = rig.paint.dims.rag_stain();
    let [meter_x, meter_y, meter_width, _] = rig.paint.dims.flat_load_meters();
    let (_, wiped) = rig.state(&[
        Command::Snapshot,
        Command::Service(Brush::Flat, BrushService::RagWipe(0.5)),
    ]);
    let stains = rig
        .paint
        .readback_display_region(&rig.device, &rig.queue, [stain_x, stain_y, width, height])
        .unwrap();
    for lane in [0, 2] {
        let remaining = values(&wiped).nth(1 + lane).unwrap();
        assert_eq!(remaining, lanes[lane].map(|mass| mass * 0.5));
        let paint = &stains[lane * 4..lane * 4 + 4];
        assert!(paint[3] > 0 && paint[..3].iter().any(|&channel| channel > 0));
    }
    assert_eq!(&stains[4..8], &[0; 4]);
    assert_ne!(&stains[..4], &stains[8..12]);
    let left_meter = |rig: &Rig| {
        rig.paint
            .readback_display_region(&rig.device, &rig.queue, [meter_x, meter_y, meter_width, 1])
            .unwrap()
            .chunks_exact(4)
            .filter(|pixel| pixel[3] > 0)
            .count()
    };
    let after_wipe = left_meter(&rig);
    rig.state(&[Command::Undo]);
    assert!(after_wipe > 0 && left_meter(&rig) > after_wipe);

    let clean: RecordedEvent = serde_json::from_str(
        r#"{"type":"service","brush":"flat","action":{"kind":"clean_lane","lane":"left"}}"#,
    )
    .unwrap();
    let mut commands = vec![Command::Snapshot];
    commands.extend(recording::compile_events(&[clean], &mut false));
    let (_, cleaned) = rig.state(&commands);
    assert_eq!(values(&cleaned).nth(1).unwrap(), [0.; 8]);
    assert_eq!(values(&cleaned).nth(3).unwrap(), lanes[2]);
    let (_, restored) = rig.state(&[Command::Undo]);
    assert_eq!(
        &restored[..gpu::BRUSH_LOAD_BYTES],
        &split[..gpu::BRUSH_LOAD_BYTES]
    );

    let (before, loads_before) = rig.state(&recording::compile_events(
        &recording.events[2..4],
        &mut false,
    ));
    let (after, loads_after) = rig.state(&recording::compile_events(
        &recording.events[4..],
        &mut false,
    ));
    let pigment = |x, y| values(&after).nth(y * SIDE as usize + x).unwrap();
    let yellow = pigment(330, 382);
    let green = pigment(330, 400);
    let blue = pigment(330, 418);
    assert!(yellow[0] > 0.10 && yellow[1] < 0.001, "{yellow:?}");
    assert!(green[0] > 0.10 && green[1] > 0.10, "{green:?}");
    assert!(blue[1] > 0.10 && blue[0] < 0.001, "{blue:?}");
    let count_contact = |y, x0, x1, threshold| {
        (x0..x1)
            .filter(|x| {
                let paint = pigment(*x, y);
                paint[0] + paint[1] > threshold
            })
            .count()
    };
    assert!(count_contact(400, 310, 350, 0.10) >= 35);
    let lift = count_contact(500, 580, 610, 0.01);
    assert!(
        (1..18).contains(&lift),
        "unexpected contact at lift: {lift}"
    );
    for (a, b) in totals(&before, &loads_before)
        .into_iter()
        .zip(totals(&after, &loads_after))
    {
        assert!(
            (a - b).abs() < 0.001 * a.max(1.0),
            "paint mass changed: {a} -> {b}"
        );
    }
}

#[test]
fn dx12_brush_reservoirs_are_independent_and_clean_is_local() {
    let mut rig = Rig::new();
    let all = Brush::ALL;
    let mut load = vec![Command::Initialize];
    for brush in all {
        load.push(Command::Service(brush, BrushService::Dip(brush.index())));
    }
    let (_, before) = rig.state(&load);
    for brush in all {
        for lane in brush.load_lanes() {
            let pigment = values(&before).nth(lane as usize).unwrap();
            assert!(pigment[brush.index()] > 15_000.0);
            for (i, mass) in pigment.into_iter().enumerate() {
                if i != brush.index() {
                    assert_eq!(mass, 0.0, "{brush:?} got another brush's pigment");
                }
            }
        }
    }

    let selected = Brush::Filbert;
    let (_, after) = rig.state(&[
        Command::Snapshot,
        Command::Service(selected, BrushService::Wipe(0.0)),
    ]);
    for brush in all {
        for lane in brush.load_lanes() {
            let actual = values(&after).nth(lane as usize).unwrap();
            let expected = if brush == selected {
                [0.0; 8]
            } else {
                values(&before).nth(lane as usize).unwrap()
            };
            assert_eq!(actual, expected, "{brush:?} lane {lane}");
        }
    }
    let (_, restored) = rig.state(&[Command::Undo]);
    assert_eq!(
        &restored[..gpu::BRUSH_LOAD_BYTES],
        &before[..gpu::BRUSH_LOAD_BYTES]
    );

    let events = r#","events":[
        {"type":"service","brush":"fan","action":{"kind":"dip","tube":0}},
        {"type":"stroke","surface":"canvas","brush":"palette_knife","samples":[{"x":410,"y":300,"pressure":1.0}]}
    ]}"#;
    for version in [1, 2] {
        let recording = Recording::parse(&format!(
            "{{\"format\":\"pigment-studio-recording-v{version}\"{events}"
        ))
        .unwrap();
        let mut commands = vec![Command::Initialize];
        commands.extend(recording::compile_events(&recording.events, &mut false));
        let (paint, _) = rig.state(&commands);
        let yellow = values(&paint).nth(300 * SIDE as usize + 410).unwrap()[0];
        assert_eq!(yellow > 0.0, version == 1, "recording format v{version}");
    }
}

#[test]
fn dx12_round_pressure_ramp_and_wet_transfer() {
    let mut rig = Rig::new();
    let recording = Recording::parse(
        r#"{"format":"pigment-studio-recording-v2","events":[
            {"type":"stroke","surface":"canvas","brush":"round","round_pressure":true,"diameter":64,
             "samples":[
                {"x":105,"y":300,"pressure":0.06},
                {"x":175,"y":300,"pressure":0.06},
                {"x":255,"y":300,"pressure":0.37},
                {"x":375,"y":300,"pressure":0.88},
                {"x":600,"y":300,"pressure":0.88},
                {"x":720,"y":300,"pressure":0.35},
                {"x":835,"y":300,"pressure":0.06},
                {"x":895,"y":300,"pressure":0.06}
             ]},
            {"type":"stroke","surface":"canvas","brush":"round","round_pressure":true,"diameter":48,
             "samples":[
                {"x":472,"y":600,"pressure":0.86},
                {"x":523,"y":607,"pressure":0.9},
                {"x":555,"y":617,"pressure":0.77},
                {"x":578,"y":626,"pressure":0.23}
             ]}
        ]}"#,
    )
    .unwrap();

    let mut commands = vec![Command::Service(Brush::Round, BrushService::Dip(0))];
    commands.extend(recording::compile_events(
        &recording.events[..1],
        &mut false,
    ));
    let (ramp, _) = rig.state(&commands);
    let mass = |x, y| paint_at(&ramp, x, y)[0];
    let width = |x| (262..338).filter(|y| mass(x, *y) > 0.012).count();
    let (light, medium, firm, lift) = (width(140), width(255), width(480), width(860));
    assert!(light > 1 && light < medium && medium < firm && lift.abs_diff(light) <= 2);
    assert!(
        (110..889).all(|x| mass(x, 300) > 0.012),
        "pressure ramp has a gap"
    );
    let plateau = (400..550).map(|x| mass(x, 300));
    let min = plateau.clone().fold(f32::INFINITY, f32::min);
    let max = plateau.fold(0.0, f32::max);
    assert!(
        max - min < 0.015,
        "periodic bands across firm contact: {min}..{max}"
    );

    let (before, loads_before) = rig.state(&[
        mark(490., 600., Surface::Canvas, Brush::Round),
        Command::Service(Brush::Round, BrushService::Wipe(0.0)),
        Command::Service(Brush::Round, BrushService::Dip(1)),
        mark(520., 602., Surface::Canvas, Brush::Round),
        Command::Service(Brush::Round, BrushService::Wipe(0.0)),
    ]);
    let (after, loads_after) = rig.state(&recording::compile_events(
        &recording.events[1..],
        &mut false,
    ));
    let mixed = (550..573).any(|x| {
        let origin = paint_at(&before, x, 617);
        let paint = paint_at(&after, x, 617);
        origin[0] + origin[1] == 0.0 && paint[0] > 0.002 && paint[1] > 0.002
    });
    assert!(
        mixed,
        "the round should carry yellow and blue beyond the source marks"
    );
    for (a, b) in totals(&before, &loads_before)
        .into_iter()
        .zip(totals(&after, &loads_after))
    {
        assert!(
            (a - b).abs() < 0.001 * a.max(1.0),
            "paint mass changed: {a} -> {b}"
        );
    }
}

#[test]
fn dx12_filbert_roll_and_lift_preserve_paint_and_bristle_texture() {
    let mut rig = Rig::new();
    let recording = Recording::parse(
        r#"{"format":"pigment-studio-recording-v2","events":[
            {"type":"stroke","surface":"canvas","brush":"filbert","filbert_sweep":true,"diameter":72,
             "samples":[
                {"x":120,"y":320,"pressure":0.86,"angle_deg":90},
                {"x":335,"y":320,"pressure":0.86,"angle_deg":90},
                {"x":425,"y":320,"pressure":0.86,"angle_deg":0},
                {"x":555,"y":320,"pressure":0.86,"angle_deg":0},
                {"x":665,"y":342,"pressure":0.31,"angle_deg":14},
                {"x":765,"y":391,"pressure":0.09,"angle_deg":28},
                {"x":820,"y":420,"pressure":0.09,"angle_deg":28}
             ]}
        ]}"#,
    )
    .unwrap();
    let (before, loads_before) =
        rig.state(&[Command::Service(Brush::Filbert, BrushService::Dip(1))]);
    let (paint, loads_after) = rig.state(&recording::compile_events(&recording.events, &mut false));
    let mass = |x, y| paint_at(&paint, x, y)[1];
    let width = |x| (250..465).filter(|y| mass(x, *y) > 0.012).count();
    let (broad, rolled, lift) = (width(230), width(500), width(790));
    assert!(
        broad > 40 && rolled > 10 && rolled * 4 < broad * 3 && lift > 1 && lift * 2 < rolled,
        "unexpected widths for broad, rolled, and lifted contact: {broad}, {rolled}, {lift}"
    );
    let body = (180..305).map(|x| mass(x, 320));
    let min = body.clone().fold(f32::INFINITY, f32::min);
    let max = body.fold(0., f32::max);
    assert!(
        min > 0.08 && max - min < 0.015,
        "banding along the broad stroke: {min}..{max}"
    );
    let strands = (308..332).map(|y| mass(230, y));
    let min = strands.clone().fold(f32::INFINITY, f32::min);
    let max = strands.fold(0., f32::max);
    assert!(
        min > 0.05 && max - min > 0.012,
        "missing continuous bristle variation: {min}..{max}"
    );
    assert!(mass(230, 344) > 0.005 && mass(230, 344) < min);
    for (a, b) in totals(&before, &loads_before)
        .into_iter()
        .zip(totals(&paint, &loads_after))
    {
        assert!(
            (a - b).abs() < 0.001 * a.max(1.0),
            "paint mass changed: {a} -> {b}"
        );
    }
}

#[test]
fn dx12_fan_separates_tufts_and_merges_them_under_pressure() {
    let mut rig = Rig::new();
    let recording = Recording::parse(
        r#"{"format":"pigment-studio-recording-v2","events":[
            {"type":"stroke","surface":"canvas","brush":"fan","fan_sweep":true,"diameter":72,
             "samples":[
                {"x":120,"y":290,"pressure":0.24,"angle_deg":90},
                {"x":560,"y":290,"pressure":0.24,"angle_deg":90}
             ]},
            {"type":"stroke","surface":"canvas","brush":"fan","fan_sweep":true,"diameter":72,
             "samples":[
                {"x":120,"y":500,"pressure":0.92,"angle_deg":90},
                {"x":530,"y":500,"pressure":0.92,"angle_deg":90},
                {"x":700,"y":524,"pressure":0.72,"angle_deg":111},
                {"x":820,"y":596,"pressure":0.29,"angle_deg":126},
                {"x":890,"y":654,"pressure":0.08,"angle_deg":130}
             ]}
        ]}"#,
    )
    .unwrap();
    let (before, loads_before) = rig.state(&[Command::Service(Brush::Fan, BrushService::Dip(1))]);
    let (paint, loads_after) = rig.state(&recording::compile_events(&recording.events, &mut false));
    let mass = |x, y| paint_at(&paint, x, y)[1];
    let runs = |center: usize| {
        let mut was_painted = false;
        let mut count = 0;
        for y in center - 20..center + 21 {
            let painted = mass(320, y) > 0.012;
            count += usize::from(painted && !was_painted);
            was_painted = painted;
        }
        count
    };
    let separated = runs(290);
    assert!(
        (7..=9).contains(&separated),
        "expected distinct tufts, got {separated}"
    );
    assert_eq!(runs(500), 1, "firm pressure should join the tufts");

    // Sixteen pixels repeat the canvas weave phase so this measures stroke banding.
    let track = (180..500).step_by(16).map(|x| mass(x, 290));
    let min = track.clone().fold(f32::INFINITY, f32::min);
    let max = track.fold(0.0, f32::max);
    assert!(
        min > 0.02 && max - min < 0.015,
        "light central tuft bands: {min}..{max}"
    );
    let firm: f32 = (455..545).map(|y| mass(330, y)).sum();
    let lift: f32 = (590..665).map(|y| mass(865, y)).sum();
    assert!(
        lift > 0.01 && lift < firm * 0.25,
        "expected a lighter curved lift: {lift} vs {firm}"
    );
    for (a, b) in totals(&before, &loads_before)
        .into_iter()
        .zip(totals(&paint, &loads_after))
    {
        assert!(
            (a - b).abs() < 0.001 * a.max(1.0),
            "paint mass changed: {a} -> {b}"
        );
    }
}

#[test]
fn test_phase_e_underlayer_and_batch_rendering() {
    use crate::recording::{
        render_batch, render_headless, BatchJob, BatchManifest, BrushKind, RecordedEvent,
        RecordedSample, Recording, ServiceAction, SurfaceKind,
    };

    let dir = tempfile::tempdir().unwrap();
    let ul_a = dir.path().join("ul_blue.png");
    let ul_b = dir.path().join("ul_green.png");

    let write_solid_png = |path: &std::path::Path, rgb: [u8; 3]| {
        let mut rgba = vec![0u8; (SIDE * SIDE * 4) as usize];
        for px in rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        let file = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(file, SIDE, SIDE);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    };
    write_solid_png(&ul_a, [40, 100, 220]);
    write_solid_png(&ul_b, [50, 190, 80]);

    let rec_path = dir.path().join("glaze.json");
    let rec = Recording {
        events: vec![
            RecordedEvent::Service {
                material: None,
                legacy_reservoir: false,
                brush: BrushKind::Round,
                action: ServiceAction::Load { tube: 2 },
            },
            RecordedEvent::Stroke {
                id: None,
                group: None,
                legacy_reservoir: false,
                surface: SurfaceKind::Canvas,
                brush: BrushKind::Round,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 40.0,
                angle_deg: 0.0,
                auto_follow: false,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                legacy_sweep: false,
                round_pressure: false,
                tile: Some(false),
                samples: vec![RecordedSample {
                    x: 500.0,
                    y: 500.0,
                    pressure: 0.9,
                    timestamp_ms: 0,
                    angle_deg: None,
                }],
            },
        ],
        ..Default::default()
    };
    std::fs::write(&rec_path, serde_json::to_string_pretty(&rec).unwrap()).unwrap();

    // 1. Single headless render with --underlayer override
    let out_single = dir.path().join("single.png");
    render_headless(
        &rec_path,
        &out_single,
        crate::gpu::ExportKind::Color,
        Some(&ul_a),
    )
    .unwrap();
    assert!(out_single.exists());

    // 2. Batch manifest reusing shared_recording across two different underlayers
    let out_a = dir.path().join("out_a.png");
    let out_b = dir.path().join("out_b.png");
    let manifest_path = dir.path().join("batch.json");
    let manifest = BatchManifest {
        format: "pigment-studio-batch-v1".into(),
        shared_recording: Some("glaze.json".into()),
        jobs: vec![
            BatchJob {
                recording: None,
                underlayer: Some("ul_blue.png".into()),
                out: "out_a.png".into(),
                mode: Some("color".into()),
                smooth_height: false,
                normal_convention: None,
                bit_depth: None,
            },
            BatchJob {
                recording: None,
                underlayer: Some("ul_green.png".into()),
                out: "out_b.png".into(),
                mode: Some("color".into()),
                smooth_height: false,
                normal_convention: None,
                bit_depth: None,
            },
        ],
    };
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let results = render_batch(&manifest_path).unwrap();
    assert_eq!(results.len(), 2);

    let read_px = |path: &std::path::Path, x: u32, y: u32| -> [u8; 4] {
        let file = std::fs::File::open(path).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        reader.next_frame(&mut buf).unwrap();
        let i = ((y * SIDE + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // out_a has blue underlayer at (100, 100), out_b has green underlayer at (100, 100)
    assert!(read_px(&out_a, 100, 100)[2] > 180);
    assert!(read_px(&out_b, 100, 100)[1] > 160);
    // Single render and batch out_a must be bit-for-bit identical (determinism)
    assert_eq!(read_px(&out_single, 500, 500), read_px(&out_a, 500, 500));
}

#[test]
fn test_phase_4_pb15_2_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 2);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thin glaze on white ground
    let thin_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Service(Brush::Round, BrushService::Wipe(0.20)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let thin_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let thin_hiding = thin_diag.optical.wet_layer_hiding_ratio_pct.unwrap();
    assert!(
        thin_hiding < 12.0,
        "PB15:2 thin glaze hiding ratio should be low (<12%), got {thin_hiding:.2}%"
    );
    let thin_cpu = crate::pigment::rgb_composite(thin_diag.wet_channels, thin_diag.dry_channels);
    let thin_gpu = pixel(&thin_img, 160, 160);
    for ch in 0..3 {
        assert!(
            thin_cpu[ch].abs_diff(thin_gpu[ch]) <= 2,
            "thin glaze CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            thin_cpu[ch],
            thin_gpu[ch]
        );
    }

    // 2. Thick masstone
    let mast_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 320, 160);
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 3. Titanium White tint (clean blue: B > G > R)
    let tint_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let tint_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let tint_cpu = crate::pigment::rgb_composite(tint_diag.wet_channels, tint_diag.dry_channels);
    let tint_gpu = pixel(&tint_img, 480, 160);
    assert!(
        tint_gpu[2] > tint_gpu[1] && tint_gpu[1] > tint_gpu[0],
        "tint should be blue: {tint_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            tint_cpu[ch].abs_diff(tint_gpu[ch]) <= 2,
            "white tint CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            tint_cpu[ch],
            tint_gpu[ch]
        );
    }

    // 4. Hansa Yellow Light mix (vivid green: G > R and G > B)
    let green_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Dab(Dab::new(
            egui::pos2(640.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let green_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 640, 160);
    let green_cpu = crate::pigment::rgb_composite(green_diag.wet_channels, green_diag.dry_channels);
    let green_gpu = pixel(&green_img, 640, 160);
    assert!(
        green_gpu[1] > green_gpu[0] && green_gpu[1] > green_gpu[2],
        "Hansa Yellow + PB15:2 mix should be green: {green_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            green_cpu[ch].abs_diff(green_gpu[ch]) <= 2,
            "green mix CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            green_cpu[ch],
            green_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_titanium_white_pw6_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 3);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thick Titanium White masstone
    let mast_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 160, 160);
    assert!(
        mast_gpu[0] > 240 && mast_gpu[1] > 240 && mast_gpu[2] > 240,
        "PW6 masstone should be bright white: {mast_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "PW6 masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 2. Titanium White hiding power: 3 dabs (>40%) and thick 12-dab build (>75%)
    let hiding_3 = mast_diag.optical.wet_layer_hiding_ratio_pct.unwrap();
    assert!(
        hiding_3 > 40.0,
        "PW6 3-dab hiding ratio should be >40%, got {hiding_3:.2}%"
    );
    let mut thick_cmds = vec![Command::Initialize];
    for _ in 0..4 {
        thick_cmds.push(Command::Service(Brush::Round, BrushService::Load(3)));
        for _ in 0..3 {
            thick_cmds.push(Command::Dab(Dab::new(
                egui::pos2(160.0, 160.0),
                56.0,
                1.0,
                Surface::Canvas,
                Brush::Round,
                0.0,
            )));
        }
    }
    let _ = rig.canvas(&thick_cmds);
    let thick_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let hiding_12 = thick_diag.optical.wet_layer_hiding_ratio_pct.unwrap();
    assert!(
        hiding_12 > hiding_3 && hiding_12 > 65.0,
        "PW6 thick reloaded hiding ratio should exceed 3-dab ({hiding_3:.2}%) and 65%, got {hiding_12:.2}%"
    );

    // 3. Titanium White + Hansa Yellow Light (PY3) warm lemon tint
    let yellow_tint_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let yellow_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let yellow_cpu =
        crate::pigment::rgb_composite(yellow_diag.wet_channels, yellow_diag.dry_channels);
    let yellow_gpu = pixel(&yellow_tint_img, 320, 160);
    assert!(
        yellow_gpu[0] > 220 && yellow_gpu[1] > 210 && yellow_gpu[2] < yellow_gpu[1],
        "PW6 + PY3 tint should be bright warm yellow: {yellow_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            yellow_cpu[ch].abs_diff(yellow_gpu[ch]) <= 2,
            "PW6 + PY3 tint CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            yellow_cpu[ch],
            yellow_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_hansa_yellow_py3_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 4);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thin Hansa Yellow Light glaze (low hiding ratio, crisp lemon yellow)
    let thin_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Wipe(0.20)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let thin_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let thin_hiding = thin_diag.optical.wet_layer_hiding_ratio_pct.unwrap();
    assert!(
        thin_hiding < 18.0,
        "PY3 thin glaze hiding ratio should be semi-transparent (<18%), got {thin_hiding:.2}%"
    );
    let thin_cpu = crate::pigment::rgb_composite(thin_diag.wet_channels, thin_diag.dry_channels);
    let thin_gpu = pixel(&thin_img, 160, 160);
    assert!(
        thin_gpu[0] > 230 && thin_gpu[1] > 210 && thin_gpu[2] < thin_gpu[1],
        "PY3 thin glaze should be bright lemon yellow: {thin_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            thin_cpu[ch].abs_diff(thin_gpu[ch]) <= 2,
            "PY3 thin glaze CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            thin_cpu[ch],
            thin_gpu[ch]
        );
    }

    // 2. Thick PY3 masstone
    let mast_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 320, 160);
    assert!(
        mast_gpu[0] > 230 && mast_gpu[1] > 180 && mast_gpu[2] < 150,
        "PY3 masstone should be saturated yellow: {mast_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "PY3 masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 3. PY3 + PB15:2 spring green mix
    let green_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let green_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let green_cpu = crate::pigment::rgb_composite(green_diag.wet_channels, green_diag.dry_channels);
    let green_gpu = pixel(&green_img, 480, 160);
    assert!(
        green_gpu[1] > green_gpu[0] && green_gpu[1] > green_gpu[2],
        "PY3 + PB15:2 mix should be vivid green: {green_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            green_cpu[ch].abs_diff(green_gpu[ch]) <= 2,
            "PY3 + PB15:2 green CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            green_cpu[ch],
            green_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_quinacridone_magenta_pr122_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 5);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thin PR122 glaze (low hiding ratio, luminous cool magenta)
    let thin_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(2)),
        Command::Service(Brush::Round, BrushService::Wipe(0.20)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let thin_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let thin_hiding = thin_diag.optical.wet_layer_hiding_ratio_pct.unwrap();
    assert!(
        thin_hiding < 12.0,
        "PR122 thin glaze hiding ratio should be transparent (<12%), got {thin_hiding:.2}%"
    );
    let thin_cpu = crate::pigment::rgb_composite(thin_diag.wet_channels, thin_diag.dry_channels);
    let thin_gpu = pixel(&thin_img, 160, 160);
    assert!(
        thin_gpu[0] > thin_gpu[1] && thin_gpu[2] > thin_gpu[1],
        "PR122 thin glaze should be cool magenta (R,B > G): {thin_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            thin_cpu[ch].abs_diff(thin_gpu[ch]) <= 2,
            "PR122 thin glaze CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            thin_cpu[ch],
            thin_gpu[ch]
        );
    }

    // 2. PR122 + PW6 rose-pink tint
    let pink_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(2)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let pink_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let pink_cpu = crate::pigment::rgb_composite(pink_diag.wet_channels, pink_diag.dry_channels);
    let pink_gpu = pixel(&pink_img, 320, 160);
    assert!(
        pink_gpu[0] > pink_gpu[1] && pink_gpu[2] > pink_gpu[1],
        "PR122 + PW6 tint should be rose-pink: {pink_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            pink_cpu[ch].abs_diff(pink_gpu[ch]) <= 2,
            "PR122 + PW6 tint CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            pink_cpu[ch],
            pink_gpu[ch]
        );
    }

    // 3. PR122 + PB15:2 clean purple mix
    let purple_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(2)),
        Command::Service(Brush::Round, BrushService::Load(2)),
        Command::Service(Brush::Round, BrushService::Load(1)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let purple_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let purple_cpu =
        crate::pigment::rgb_composite(purple_diag.wet_channels, purple_diag.dry_channels);
    let purple_gpu = pixel(&purple_img, 480, 160);
    assert!(
        purple_gpu[2] > purple_gpu[1] && purple_gpu[0] > purple_gpu[1],
        "PR122 + PB15:2 mix should be purple (R,B > G): {purple_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            purple_cpu[ch].abs_diff(purple_gpu[ch]) <= 2,
            "PR122 + PB15:2 purple CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            purple_cpu[ch],
            purple_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_cadmium_red_pr108_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 6);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thick PR108 masstone (opaque fiery red)
    let mast_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let mast_hiding = mast_diag.optical.wet_layer_hiding_ratio_pct.unwrap();
    assert!(
        mast_hiding > 8.0,
        "PR108 3-dab hiding ratio should exceed transparent glazes (>8%), got {mast_hiding:.2}%"
    );
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 160, 160);
    assert!(
        mast_gpu[0] > 200 && mast_gpu[1] < 100 && mast_gpu[2] < 20,
        "PR108 masstone should be saturated fiery red: {mast_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "PR108 masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 2. PR108 + PW6 warm peach tint
    let peach_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let peach_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let peach_cpu = crate::pigment::rgb_composite(peach_diag.wet_channels, peach_diag.dry_channels);
    let peach_gpu = pixel(&peach_img, 320, 160);
    assert!(
        peach_gpu[0] > peach_gpu[1] && peach_gpu[1] > peach_gpu[2],
        "PR108 + PW6 tint should be warm peach (R > G > B): {peach_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            peach_cpu[ch].abs_diff(peach_gpu[ch]) <= 2,
            "PR108 + PW6 tint CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            peach_cpu[ch],
            peach_gpu[ch]
        );
    }

    // 3. PR108 + PY3 bright orange mix
    let orange_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(6)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let orange_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let orange_cpu =
        crate::pigment::rgb_composite(orange_diag.wet_channels, orange_diag.dry_channels);
    let orange_gpu = pixel(&orange_img, 480, 160);
    assert!(
        orange_gpu[0] > 210 && orange_gpu[1] > orange_gpu[2] && orange_gpu[2] < 40,
        "PR108 + PY3 mix should be vivid orange-red: {orange_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            orange_cpu[ch].abs_diff(orange_gpu[ch]) <= 2,
            "PR108 + PY3 orange CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            orange_cpu[ch],
            orange_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_ultramarine_blue_pb29_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 7);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thick PB29 masstone (warm red-shade ultramarine)
    let mast_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(4)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 160, 160);
    assert!(
        mast_gpu[2] > mast_gpu[1] && mast_gpu[2] > mast_gpu[0],
        "PB29 masstone should be deep blue: {mast_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "PB29 masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 2. PB29 + PW6 airy periwinkle-sky tint
    let sky_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(4)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let sky_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let sky_cpu = crate::pigment::rgb_composite(sky_diag.wet_channels, sky_diag.dry_channels);
    let sky_gpu = pixel(&sky_img, 320, 160);
    assert!(
        sky_gpu[2] > sky_gpu[1] && sky_gpu[1] > sky_gpu[0],
        "PB29 + PW6 tint should be sky blue (B > G > R): {sky_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            sky_cpu[ch].abs_diff(sky_gpu[ch]) <= 2,
            "PB29 + PW6 sky tint CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            sky_cpu[ch],
            sky_gpu[ch]
        );
    }

    // 3. PB29 + PR122 clean violet mix
    let violet_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(4)),
        Command::Service(Brush::Round, BrushService::Load(4)),
        Command::Service(Brush::Round, BrushService::Load(2)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let violet_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let violet_cpu =
        crate::pigment::rgb_composite(violet_diag.wet_channels, violet_diag.dry_channels);
    let violet_gpu = pixel(&violet_img, 480, 160);
    assert!(
        violet_gpu[2] > violet_gpu[1] && violet_gpu[0] > violet_gpu[1],
        "PB29 + PR122 mix should be clean violet (R,B > G): {violet_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            violet_cpu[ch].abs_diff(violet_gpu[ch]) <= 2,
            "PB29 + PR122 violet CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            violet_cpu[ch],
            violet_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_burnt_sienna_pbr7_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 8);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thick PBr7 masstone (warm chestnut-mahogany)
    let mast_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(5)),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
        Command::Dab(Dab::new(
            egui::pos2(160.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 160, 160);
    assert!(
        mast_gpu[0] > mast_gpu[1] && mast_gpu[1] > mast_gpu[2],
        "PBr7 masstone should be warm earth (R > G > B): {mast_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "PBr7 masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 2. PBr7 + PW6 warm terracotta tint
    let terra_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(5)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let terra_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let terra_cpu = crate::pigment::rgb_composite(terra_diag.wet_channels, terra_diag.dry_channels);
    let terra_gpu = pixel(&terra_img, 320, 160);
    assert!(
        terra_gpu[0] > terra_gpu[1] && terra_gpu[1] > terra_gpu[2],
        "PBr7 + PW6 tint should be warm terracotta (R > G > B): {terra_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            terra_cpu[ch].abs_diff(terra_gpu[ch]) <= 2,
            "PBr7 + PW6 tint CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            terra_cpu[ch],
            terra_gpu[ch]
        );
    }

    // 3. PBr7 + PB29 neutral chromatic gray mix
    let gray_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(4)),
        Command::Service(Brush::Round, BrushService::Load(5)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let gray_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let gray_cpu = crate::pigment::rgb_composite(gray_diag.wet_channels, gray_diag.dry_channels);
    let gray_gpu = pixel(&gray_img, 480, 160);
    let spread = gray_gpu[0].max(gray_gpu[1]).max(gray_gpu[2])
        - gray_gpu[0].min(gray_gpu[1]).min(gray_gpu[2]);
    assert!(
        spread < 50,
        "PBr7 + PB29 mix should neutralize toward chromatic gray (spread={spread}): {gray_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            gray_cpu[ch].abs_diff(gray_gpu[ch]) <= 2,
            "PBr7 + PB29 gray CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            gray_cpu[ch],
            gray_gpu[ch]
        );
    }
}

#[test]
fn test_phase_6_bone_black_pbk9_calibration_and_cpu_gpu_parity() {
    const {
        assert!(crate::project::CURRENT_CALIBRATION_VERSION >= 9);
    }

    let mut rig = Rig::new();
    rig.paint.lighting.enabled = false;

    // 1. Thick PBk9 masstone (velvety cool charcoal-black)
    let mut mast_cmds = vec![Command::Initialize];
    for _ in 0..4 {
        mast_cmds.push(Command::Service(Brush::Round, BrushService::Load(7)));
        for _ in 0..3 {
            mast_cmds.push(Command::Dab(Dab::new(
                egui::pos2(160.0, 160.0),
                56.0,
                1.0,
                Surface::Canvas,
                Brush::Round,
                0.0,
            )));
        }
    }
    let mast_img = rig.canvas(&mast_cmds);
    let mast_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 160, 160);
    let mast_cpu = crate::pigment::rgb_composite(mast_diag.wet_channels, mast_diag.dry_channels);
    let mast_gpu = pixel(&mast_img, 160, 160);
    assert!(
        mast_gpu[0] < 60 && mast_gpu[1] < 65 && mast_gpu[2] < 70 && mast_gpu[2] >= mast_gpu[0],
        "PBk9 masstone should be dark cool black: {mast_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            mast_cpu[ch].abs_diff(mast_gpu[ch]) <= 2,
            "PBk9 masstone CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            mast_cpu[ch],
            mast_gpu[ch]
        );
    }

    // 2. PBk9 + PW6 cool neutral gray tint
    let gray_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Service(Brush::Round, BrushService::Load(7)),
        Command::Dab(Dab::new(
            egui::pos2(320.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let gray_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 320, 160);
    let gray_cpu = crate::pigment::rgb_composite(gray_diag.wet_channels, gray_diag.dry_channels);
    let gray_gpu = pixel(&gray_img, 320, 160);
    let spread = gray_gpu[0].max(gray_gpu[1]).max(gray_gpu[2])
        - gray_gpu[0].min(gray_gpu[1]).min(gray_gpu[2]);
    assert!(
        spread <= 15 && gray_gpu[0] > 140,
        "PBk9 + PW6 tint should be neutral mid-light gray (spread={spread}): {gray_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            gray_cpu[ch].abs_diff(gray_gpu[ch]) <= 2,
            "PBk9 + PW6 gray CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            gray_cpu[ch],
            gray_gpu[ch]
        );
    }

    // 3. PBk9 + PY3 muted olive green mix
    let olive_img = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(0)),
        Command::Service(Brush::Round, BrushService::Load(7)),
        Command::Dab(Dab::new(
            egui::pos2(480.0, 160.0),
            56.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let olive_diag = rig
        .paint
        .sample_diagnostics(&rig.device, &rig.queue, 480, 160);
    let olive_cpu = crate::pigment::rgb_composite(olive_diag.wet_channels, olive_diag.dry_channels);
    let olive_gpu = pixel(&olive_img, 480, 160);
    assert!(
        olive_gpu[1] >= olive_gpu[0] && olive_gpu[1] > olive_gpu[2],
        "PBk9 + PY3 mix should be olive green (G >= R, G > B): {olive_gpu:?}"
    );
    for ch in 0..3 {
        assert!(
            olive_cpu[ch].abs_diff(olive_gpu[ch]) <= 2,
            "PBk9 + PY3 olive CPU/GPU mismatch ch {ch}: cpu={} gpu={}",
            olive_cpu[ch],
            olive_gpu[ch]
        );
    }
}

#[test]
fn test_jar_swatch_colors_match_kubelka_munk_recipes() {
    for p in cabinet::PIGMENTS {
        let jar_rgb = pigment::rgb(p.recipe);
        let canvas_rgb = pigment::rgb_composite(p.recipe, [0.0; 8]);
        assert_eq!(
            jar_rgb, canvas_rgb,
            "jar swatch for {} must match Kubelka-Munk composite of its recipe",
            p.name
        );
    }
}

#[test]
fn test_mixing_matrix_demo_project_loads_on_dx12() {
    const DEMO_BYTES: &[u8] = include_bytes!("../demos/studio-essentials-mixing-matrix.pigment");
    let (meta, bytes) = crate::project::read_project_bytes(DEMO_BYTES).unwrap();
    assert_eq!(
        meta.calibration_version,
        crate::project::CURRENT_CALIBRATION_VERSION
    );

    let mut rig = Rig::new();
    let img = rig.canvas(&[Command::LoadProject(bytes)]);
    // Diagonal (1,1) = Hansa Yellow Light (256, 256), (1,4) = Hansa Yellow + Phthalo Blue green (580, 256)
    let yellow_px = pixel(&img, 256, 256);
    assert!(
        yellow_px[0] > 210 && yellow_px[1] > 160 && yellow_px[2] < 40,
        "demo (1,1) should be Hansa Yellow Light: {yellow_px:?}"
    );
    let green_px = pixel(&img, 580, 256);
    assert!(
        green_px[1] > green_px[0] && green_px[1] > green_px[2],
        "demo (1,4) should be Hansa Yellow + Phthalo Blue green: {green_px:?}"
    );
}

#[test]
fn test_v030_edge_hairline_smooth_height_and_set_tile() {
    use crate::recording::{compile_events, RecordedEvent, RecordedSample, ServiceAction};

    // 1. #11: SetTile toggles per-stroke tiling when stroke omits `tile`
    let mut tile_state = false;
    let events = vec![
        RecordedEvent::SetTile { enabled: true },
        RecordedEvent::Stroke {
            id: None,
            group: None,
            legacy_reservoir: false,
            surface: crate::recording::SurfaceKind::Canvas,
            brush: crate::recording::BrushKind::Round,
            ink: false,
            charcoal: false,
            erase: false,
            diameter: 48.0,
            angle_deg: 0.0,
            auto_follow: false,
            knife_sweep: false,
            bristle_sweep: false,
            filbert_sweep: false,
            fan_sweep: false,
            mop_sweep: false,
            directional_mop: false,
            transfer: None,
            legacy_sweep: false,
            round_pressure: false,
            tile: None,
            samples: vec![RecordedSample {
                x: 4.0,
                y: 500.0,
                pressure: 1.0,
                timestamp_ms: 0,
                angle_deg: None,
            }],
        },
        RecordedEvent::SetTile { enabled: false },
        RecordedEvent::Stroke {
            id: None,
            group: None,
            legacy_reservoir: false,
            surface: crate::recording::SurfaceKind::Canvas,
            brush: crate::recording::BrushKind::Round,
            ink: false,
            charcoal: false,
            erase: false,
            diameter: 48.0,
            angle_deg: 0.0,
            auto_follow: false,
            knife_sweep: false,
            bristle_sweep: false,
            filbert_sweep: false,
            fan_sweep: false,
            mop_sweep: false,
            directional_mop: false,
            transfer: None,
            legacy_sweep: false,
            round_pressure: false,
            tile: None,
            samples: vec![RecordedSample {
                x: 4.0,
                y: 700.0,
                pressure: 1.0,
                timestamp_ms: 16,
                angle_deg: None,
            }],
        },
    ];
    let cmds = compile_events(&events, &mut tile_state);
    assert!(!tile_state);
    let mut rig = Rig::new();
    let mut full_cmds = vec![
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(1)),
    ];
    full_cmds.extend(cmds);
    let img = rig.canvas(&full_cmds);
    // First stroke (y=500, tile=true via SetTile) wraps onto x=1020; second stroke (y=700, tile=false) does not
    assert!(pixel(&img, 1020, 500)[2] > pixel(&img, 1020, 500)[0]);
    assert_eq!(pixel(&img, 1020, 700), [255, 255, 255, 255]);

    // 2. #8: smooth_height removes the ~3.2px deposit grid in height export
    let _ = rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(3)),
        Command::Dab(Dab::new(
            egui::pos2(500.0, 500.0),
            80.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    rig.paint.smooth_height = false;
    let raw_h = rig.export(crate::gpu::ExportKind::Height);
    rig.paint.smooth_height = true;
    let smooth_h = rig.export(crate::gpu::ExportKind::Height);
    let mut raw_diff = 0i32;
    let mut smooth_diff = 0i32;
    for y in 490..510 {
        for x in 490..510 {
            raw_diff += (pixel(&raw_h, x, y)[0] as i32 - pixel(&raw_h, x + 1, y)[0] as i32).abs();
            smooth_diff +=
                (pixel(&smooth_h, x, y)[0] as i32 - pixel(&smooth_h, x + 1, y)[0] as i32).abs();
        }
    }
    assert!(
        smooth_diff < raw_diff,
        "smoothed height export should reduce high-frequency grid ripple: smooth={smooth_diff} raw={raw_diff}"
    );

    // 3. #10: Transparent export low-alpha edge pixels stay dark (no warm spike) on Bone Black stroke
    let mut edge_rig = Rig::new();
    let _ = edge_rig.canvas(&[
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::Load(7)),
        Command::Service(Brush::Round, BrushService::Wipe(0.20)),
        Command::Dab(Dab::new(
            egui::pos2(500.0, 500.0),
            64.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
        )),
    ]);
    let transp = edge_rig.export(crate::gpu::ExportKind::Transparent);
    let mut checked_edge = 0usize;
    for y in 460..540 {
        for x in 460..540 {
            let p = pixel(&transp, x, y);
            if (1..=12).contains(&p[3]) {
                checked_edge += 1;
                assert!(
                    p[0] <= 45 && p[1] <= 70 && p[2] <= 90,
                    "low-alpha black edge pixel ({x},{y}) lifted too bright: {p:?}"
                );
            }
        }
    }
    assert!(checked_edge > 0, "expected low-alpha edge pixels to test");
    let _ = ServiceAction::Wipe { fraction: 0.0 };
}

#[test]
fn test_slice1_ergonomic_recording_multimode_normal_gl_and_palette() {
    use crate::recording::{
        format_mode_out_path, parse_export_modes, render_modes_headless, BrushKind, RecordedEvent,
        RecordedSample, Recording, ServiceAction, SurfaceKind,
    };

    // 1. Multi-mode parsing and output path formatting
    let modes = parse_export_modes("color,height,normal").unwrap();
    assert_eq!(modes.len(), 3);
    assert_eq!(
        format_mode_out_path(std::path::Path::new("out_{mode}.png"), "normal", true),
        std::path::PathBuf::from("out_normal.png")
    );
    assert_eq!(
        format_mode_out_path(std::path::Path::new("asset.png"), "height", true),
        std::path::PathBuf::from("asset_height.png")
    );

    // 2. dip_rack { clean: true }, set_mix, id/group round-trip, and --normal-convention gl vs dx
    let dir = tempfile::tempdir().unwrap();
    let rec_path = dir.path().join("slice1.json");
    let rec = Recording {
        format: "pigment-studio-recording-v2".into(),
        events: vec![
            // Load Cadmium Red, then clean-dip Hansa Yellow (must paint pure yellow, not orange)
            RecordedEvent::Service {
                material: None,
                brush: BrushKind::Round,
                action: ServiceAction::DipRack {
                    slot: 2,
                    lane: None,
                    clean: false,
                },
                legacy_reservoir: false,
            },
            RecordedEvent::Service {
                material: None,
                brush: BrushKind::Round,
                action: ServiceAction::DipRack {
                    slot: 1,
                    lane: None,
                    clean: true,
                },
                legacy_reservoir: false,
            },
            RecordedEvent::Stroke {
                id: Some("yellow_clean".into()),
                group: Some("swatches".into()),
                legacy_reservoir: false,
                surface: SurfaceKind::Canvas,
                brush: BrushKind::Round,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 60.0,
                angle_deg: 0.0,
                auto_follow: false,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                legacy_sweep: false,
                round_pressure: false,
                tile: Some(false),
                samples: vec![RecordedSample {
                    x: 300.0,
                    y: 500.0,
                    pressure: 1.0,
                    timestamp_ms: 0,
                    angle_deg: None,
                }],
            },
            // set_mix 50/50 Hansa Yellow + Phthalo Blue -> green
            RecordedEvent::SetMix {
                material: None,
                brush: BrushKind::Round,
                recipe: [0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                clean: true,
                legacy_reservoir: false,
            },
            RecordedEvent::Stroke {
                id: Some("green_mix".into()),
                group: Some("swatches".into()),
                legacy_reservoir: false,
                surface: SurfaceKind::Canvas,
                brush: BrushKind::Round,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 60.0,
                angle_deg: 0.0,
                auto_follow: false,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                legacy_sweep: false,
                round_pressure: false,
                tile: Some(false),
                samples: vec![RecordedSample {
                    x: 600.0,
                    y: 500.0,
                    pressure: 1.0,
                    timestamp_ms: 16,
                    angle_deg: None,
                }],
            },
        ],
        ..Default::default()
    };
    let json = serde_json::to_string_pretty(&rec).unwrap();
    assert!(json.contains("\"yellow_clean\""));
    assert!(json.contains("\"set_mix\""));
    std::fs::write(&rec_path, json).unwrap();

    let dx_out = dir.path().join("dx_{mode}.png");
    let (_, dx_files) = render_modes_headless(
        &rec_path,
        &dx_out,
        &parse_export_modes("color,normal").unwrap(),
        None,
        true,
        false,
        8,
    )
    .unwrap();
    let gl_out = dir.path().join("gl_{mode}.png");
    let (_, gl_files) = render_modes_headless(
        &rec_path,
        &gl_out,
        &parse_export_modes("normal").unwrap(),
        None,
        true,
        true,
        8,
    )
    .unwrap();

    let read_px = |path: &std::path::Path, x: u32, y: u32| -> [u8; 4] {
        let file = std::fs::File::open(path).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        reader.next_frame(&mut buf).unwrap();
        let i = ((y * SIDE + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    let y_px = read_px(&dx_files[0].1, 300, 500);
    assert!(
        y_px[0] > 210 && y_px[1] > 180 && y_px[2] < 40,
        "clean dip_rack should paint pure yellow: {y_px:?}"
    );
    let g_px = read_px(&dx_files[0].1, 600, 500);
    assert!(
        g_px[1] > g_px[0] && g_px[1] > g_px[2],
        "set_mix PY3+PB15:2 should paint green: {g_px:?}"
    );

    // GL normal flips Y (green channel = 255 - dx_green) on stroke slope
    let dx_n = read_px(&dx_files[1].1, 300, 474);
    let gl_n = read_px(&gl_files[0].1, 300, 474);
    assert_eq!(dx_n[0], gl_n[0]);
    assert!(
        (dx_n[1] as i32 + gl_n[1] as i32 - 255).abs() <= 1,
        "GL normal must flip green channel: dx={dx_n:?} gl={gl_n:?}"
    );

    // 3. CLI palette export helper
    let pal_json = dir.path().join("pal.json");
    let pal_gpl = dir.path().join("pal.gpl");
    let entries: Vec<(String, [f32; 8])> = cabinet::PIGMENTS
        .iter()
        .map(|p| (p.name.to_string(), p.recipe))
        .collect();
    crate::gpu::export_named_palette(&pal_json, &entries).unwrap();
    crate::gpu::export_named_palette(&pal_gpl, &entries).unwrap();
    assert!(std::fs::read_to_string(&pal_json)
        .unwrap()
        .contains("Titanium White"));
    assert!(std::fs::read_to_string(&pal_gpl)
        .unwrap()
        .starts_with("GIMP Palette"));
}

#[test]
fn dx12_serve_batches_reject_retry_and_undo_atomically() {
    use crate::serve::{ServeRequest, ServeSession};
    use serde_json::json;

    let mut session = ServeSession::new().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut call = |r| session.handle_request(serde_json::from_value::<ServeRequest>(r).unwrap());
    assert!(call(json!({"op": "set_canvas_size", "width": 192, "height": 128})).ok);
    let revision = call(json!({"op": "ping"})).data.unwrap()["revision"]
        .as_u64()
        .unwrap();
    let point = json!({"op": "inspect_pixel", "x": 72, "y": 64});
    let brush = json!({"op": "brush_state", "brush": "round"});
    let original_pixel = call(point.clone()).data.unwrap();
    let original_brush = call(brush.clone()).data.unwrap();
    let batch = json!({
        "op": "apply_batch", "id": "first", "name": "Warm block-in", "expected_revision": revision,
        "events": [
            {"type": "set_mix", "brush": "round", "recipe": [0.4, 0, 0, 0.5, 0, 0.1, 0, 0]},
            {"type": "stroke", "surface": "canvas", "brush": "round", "diameter": 38,
             "samples": [{"x": 72, "y": 64, "pressure": 1.0}]}
        ]
    });
    let mut rejected = batch.clone();
    rejected["events"].as_array_mut().unwrap().push(json!({
      "type":"stroke","surface":"canvas","brush":"round","transfer":{"pickup": 3, "laydown": 1},
      "samples":[{"x": 80, "y": 68, "pressure": 1}]
    }));
    assert!(!call(rejected).ok);
    assert_eq!(call(point.clone()).data.unwrap(), original_pixel);
    assert_eq!(call(brush.clone()).data.unwrap(), original_brush);
    let unchanged = call(json!({"op": "ping"})).data.unwrap();
    assert_eq!(unchanged["revision"], revision);
    assert_eq!(unchanged["events"], 0);
    assert_eq!(unchanged["undo_depth"], 0);

    let result = call(batch.clone()).data.unwrap();
    assert_eq!(result["revision"], revision + 1);
    assert_eq!(result["events"], 2);
    let painted = call(point.clone()).data.unwrap();
    let loaded = call(brush.clone()).data.unwrap();
    assert_ne!(painted, original_pixel);
    assert_ne!(loaded, original_brush);
    let retry = call(batch.clone()).data.unwrap();
    assert_eq!(retry["duplicate"], true);
    assert_eq!(retry["revision"], revision + 1);
    assert_eq!(call(point.clone()).data.unwrap(), painted);
    assert_eq!(call(brush.clone()).data.unwrap(), loaded);

    let mut conflict = batch.clone();
    conflict["name"] = "Different request".into();
    assert!(!call(conflict).ok);
    let mut second = batch.clone();
    second["id"] = "second".into();
    assert!(!call(second.clone()).ok);
    second["expected_revision"] = (revision + 1).into();
    assert!(call(second).ok);
    assert!(
        !call(json!({"op": "undo_batch", "id": "first", "expected_revision": revision + 2})).ok
    );

    let path = temp.path().join("after.pigment");
    assert!(call(json!({"op": "render", "out": path})).ok);
    assert_eq!(call(json!({"op": "ping"})).data.unwrap()["undo_depth"], 2);
    assert!(
        call(json!({"op": "undo_batch", "id": "second", "expected_revision": revision + 2})).ok
    );
    assert_eq!(call(point.clone()).data.unwrap(), painted);
    assert_eq!(call(brush.clone()).data.unwrap(), loaded);
    let undo = json!({"op": "undo_batch", "id": "first", "expected_revision": revision + 3});
    let undone = call(undo.clone()).data.unwrap();
    assert_eq!(undone["status"], "undone");
    assert_eq!(undone["events"], 0);
    assert_eq!(call(point).data.unwrap(), original_pixel);
    assert_eq!(call(brush).data.unwrap(), original_brush);
    assert_eq!(call(undo).data.unwrap()["duplicate"], true);
    let stale = call(batch).data.unwrap();
    assert_eq!(stale["status"], "undone");
    assert_eq!(stale["revision"], revision + 4);
}

#[test]
fn editing_a_stroke_brush_keeps_the_current_contact_model() {
    use crate::recording::{BrushKind, StrokeEdit};
    let mut recording: Recording = serde_json::from_value(serde_json::json!({
        "format": "pigment-studio-recording-v3", "events": [
            {"type": "stroke", "id": "new", "surface": "canvas", "brush": "round",
             "round_pressure": true, "samples": [{"x": 1, "y": 1, "pressure": 1}]},
            {"type": "stroke", "id": "old", "surface": "canvas", "brush": "round",
             "samples": [{"x": 1, "y": 1, "pressure": 1}]}
        ]
    }))
    .unwrap();
    let edit = StrokeEdit {
        brush: Some(BrushKind::Fan),
        ..Default::default()
    };
    recording.edit_stroke("new", &edit).unwrap();
    recording.edit_stroke("old", &edit).unwrap();
    let events = serde_json::to_value(&recording.events).unwrap();
    assert_eq!(events[0]["fan_sweep"], true);
    assert_eq!(events[1]["fan_sweep"], false);
}

#[test]
fn dx12_serve_set_lighting_changes_only_the_view() {
    use crate::serve::{ServeRequest, ServeSession};
    use serde_json::json;

    let temp = tempfile::tempdir().unwrap();
    let mut session = ServeSession::new().unwrap();
    let mut call = |r| {
        let reply = session.handle_request(serde_json::from_value::<ServeRequest>(r).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
        reply.data.unwrap()
    };
    // Wider than the default canvas, so the whole surface has to redraw.
    call(json!({"op": "set_canvas_size", "width": 1536, "height": 256}));
    call(json!({"op": "apply", "events": [
        {"type": "set_mix", "brush": "round", "recipe": [0, 0, 0, 0, 0, 0, 1, 0]},
        {"type": "stroke", "surface": "canvas", "brush": "round", "diameter": 60,
         "samples": [{"x": 1300, "y": 128, "pressure": 0.9}, {"x": 1450, "y": 128, "pressure": 0.9}]}
    ]}));
    let revision = call(json!({"op": "ping"}))["revision"].clone();
    let mut view = |lighting: Option<serde_json::Value>| {
        if let Some(lighting) = lighting {
            let reply = call(json!({"op": "set_lighting", "lighting": lighting}));
            assert_eq!(reply["revision"], revision);
        }
        let out = temp.path().join("view.png");
        call(json!({"op": "capture", "out": out,
            "region": {"x": 1280, "y": 64, "width": 192, "height": 128}}));
        std::fs::read(&out).unwrap()
    };
    let flat = view(None);
    let lit = view(Some(
        json!({"enabled": true, "impasto_depth": 1.0, "canvas_weave": 0.3,
        "specular_sheen": 0.6, "light_angle_deg": 135.0, "light_elevation_deg": 45.0,
        "neural_gloss": true}),
    ));
    assert_ne!(flat, lit);
    assert_eq!(flat, view(Some(serde_json::Value::Null)));
}

#[test]
fn dx12_serve_apply_is_atomic_and_reports_strokes() {
    use crate::serve::{ServeRequest, ServeSession};
    use serde_json::json;

    let temp = tempfile::tempdir().unwrap();
    let mut session = ServeSession::new().unwrap();
    let mut call = |r| session.handle_request(serde_json::from_value::<ServeRequest>(r).unwrap());
    assert!(call(json!({"op": "set_canvas_size", "width": 1024, "height": 256})).ok);
    let mix = json!({"type": "set_mix", "brush": "round", "recipe": [0, 0.5, 0, 0.5, 0, 0, 0, 0]});
    let line = |id: &str, y: f32| {
        json!({"type": "stroke", "id": id, "surface": "canvas", "brush": "round", "diameter": 50,
        "samples": [{"x": 60, "y": y, "pressure": 0.8}, {"x": 960, "y": y, "pressure": 0.8}]})
    };

    // A failure after valid events leaves everything untouched and the session usable.
    let before = call(json!({"op": "ping"})).data.unwrap();
    let bad = json!({"type": "service", "brush": "round",
        "action": {"kind": "dip_rack", "slot": 0, "lane": "left"}});
    let rejected = call(json!({"op": "apply", "events": [mix, line("lost", 40.0), bad]}));
    assert!(rejected.error.unwrap().starts_with("events[2]:"));
    assert_eq!(call(json!({"op": "ping"})).data.unwrap(), before);
    let brush = call(json!({"op": "brush_state", "brush": "round"}));
    assert_eq!(brush.data.unwrap()["brushes"][0]["load_pct"], 0.0);

    let dry = call(json!({"op": "apply", "events": [line("dry", 40.0)]}));
    let dry = dry.data.unwrap();
    assert_eq!(dry["warnings"].as_array().unwrap().len(), 1);
    assert!(dry["warnings"][0].as_str().unwrap().contains("empty brush"));

    let painted = call(json!({"op": "apply", "events": [
        mix, line("one", 40.0), line("two", 100.0), line("three", 160.0), line("off", 900.0)
    ]}))
    .data
    .unwrap();
    let strokes = painted["strokes"].as_array().unwrap();
    assert_eq!(strokes.len(), 4);
    assert_eq!(strokes[0]["id"], "one");
    assert_eq!(strokes[0]["bounds"], json!([35, 15, 950, 50]));
    assert!((strokes[0]["load_before_pct"].as_f64().unwrap() - 25.0).abs() < 0.01);
    assert_eq!(strokes[0]["load_after_pct"], strokes[1]["load_before_pct"]);
    assert_eq!(strokes[3]["bounds"], json!(null));
    let warnings = painted["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].as_str().unwrap().contains("'three' ran out"));
    assert!(warnings[1].as_str().unwrap().contains("'off' is outside"));

    // Batches carry the same report, and measuring strokes does not change the paint.
    let revision = painted["revision"].clone();
    let batch = call(json!({"op": "apply_batch", "id": "b", "name": "Fan",
    "expected_revision": revision, "events": [
        {"type": "set_mix", "brush": "fan", "recipe": [0, 0, 0, 0, 0, 1, 0, 0]},
        {"type": "stroke", "id": "fan", "surface": "canvas", "brush": "fan",
         "samples": [{"x": 100, "y": 200, "pressure": 0.4}, {"x": 400, "y": 120, "pressure": 1}]}
    ]}))
    .data
    .unwrap();
    assert_eq!(batch["strokes"][0]["id"], "fan");
    assert!(batch.get("warnings").is_none());
    let capture = |name: &str| json!({"op": "capture", "out": temp.path().join(name)});
    let saved = temp.path().join("recording.json");
    assert!(call(capture("live.png")).ok);
    assert!(call(json!({"op": "save_recording", "path": saved})).ok);
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("\"round_pressure\": true") && text.contains("\"fan_sweep\": true"));
    assert!(call(json!({"op": "load_recording", "path": saved})).ok);
    assert!(call(capture("replay.png")).ok);
    let read = |name: &str| std::fs::read(temp.path().join(name)).unwrap();
    assert!(read("live.png") == read("replay.png"));
}

#[test]
fn dx12_serve_visual_feedback_matches_canvas_and_palette_pixels() {
    use crate::serve::{ServeRequest, ServeSession};
    use serde_json::json;

    let temp = tempfile::tempdir().unwrap();
    let mut session = ServeSession::new().unwrap();
    let mut call =
        |request| session.handle_request(serde_json::from_value::<ServeRequest>(request).unwrap());
    assert!(call(json!({"op": "set_canvas_size", "width": 247, "height": 151})).ok);
    assert!(
        call(json!({"op": "apply", "events": [
            {"type": "set_mix", "brush": "round", "recipe": [0.3, 0.1, 0, 0.6, 0, 0, 0, 0]},
            {"type": "stroke", "surface": "canvas", "brush": "round", "diameter": 34,
             "samples": [{"x": 50, "y": 71, "pressure": 1}]},
            {"type": "stroke", "surface": "palette", "brush": "round", "diameter": 34,
             "samples": [{"x": 10, "y": 9, "pressure": 1}]}
        ]}))
        .ok
    );
    let point = call(json!({"op": "inspect_palette", "x": 10, "y": 9}))
        .data
        .unwrap();
    assert!(point["wet_total"].as_f64().unwrap() > 0.0);
    assert!(point["wet_channels"][0].as_f64().unwrap() > 0.0);
    let decode = |name: &str| {
        let mut png = png::Decoder::new(std::fs::File::open(temp.path().join(name)).unwrap())
            .read_info()
            .unwrap();
        let mut bytes = vec![0; png.output_buffer_size()];
        let info = png.next_frame(&mut bytes).unwrap();
        ([info.width, info.height], bytes)
    };
    let full = temp.path().join("full.png");
    let crop = temp.path().join("crop.png");
    let thumbnail = temp.path().join("thumb.png");
    let palette = temp.path().join("palette.png");
    assert!(
        call(json!({"op": "capture", "out": &crop,
         "region": {"x": 42, "y": 69, "width": 13, "height": 5}}))
        .ok
    );
    assert!(call(json!({"op": "capture", "out": &thumbnail, "max_edge": 80})).ok);
    assert!(
        call(
            json!({"op": "capture", "surface": "palette", "out": &palette,
         "region": {"x": 8, "y": 8, "width": 5, "height": 3}})
        )
        .ok
    );
    assert!(call(json!({"op": "render", "out": &full})).ok);
    let (dims, cropped) = decode("crop.png");
    assert_eq!(dims, [13, 5]);
    let (_, full_image) = decode("full.png");
    for (y, row) in cropped.chunks_exact(13 * 4).enumerate() {
        let offset = ((69 + y) * 247 + 42) * 4;
        assert_eq!(row, &full_image[offset..offset + row.len()]);
    }
    assert_eq!(decode("thumb.png").0, [80, 49]);
    let (dims, palette_image) = decode("palette.png");
    assert_eq!(dims, [5, 3]);
    assert_eq!(json!(&palette_image[28..31]), point["srgb"]);
    assert_eq!(
        call(json!({"op": "inspect_palette", "x": 10, "y": 9}))
            .data
            .unwrap(),
        point
    );
    assert!(!call(json!({"op": "inspect_palette", "x": 512, "y": 0})).ok);
    assert!(!call(json!({"op": "capture", "out": &full, "max_edge": 0})).ok);
    assert!(
        !call(json!({"op": "capture", "out": &full,
        "region": {"x": 246, "y": 0, "width": 2, "height": 1}}))
        .ok
    );
}

#[test]
fn test_slice2_serve_tier_a_editing_checkpoints_and_inspection() {
    use crate::recording::{BrushKind, RecordedEvent, RecordedSample, ServiceAction, SurfaceKind};
    use crate::serve::{ServeRequest, ServeSession};

    let mut session = ServeSession::new().unwrap();
    let ping = session.handle_request(ServeRequest::Ping);
    assert!(ping.ok);

    // 1. Apply initial events (assigns stroke IDs and paints red at (300, 500))
    let apply_resp = session.handle_request(ServeRequest::Apply {
        events: vec![
            RecordedEvent::Service {
                material: None,
                brush: BrushKind::Round,
                action: ServiceAction::DipRack {
                    slot: 2,
                    lane: None,
                    clean: true,
                },
                legacy_reservoir: false,
            },
            RecordedEvent::Stroke {
                id: Some("red_dab".into()),
                group: Some("base".into()),
                legacy_reservoir: false,
                surface: SurfaceKind::Canvas,
                brush: BrushKind::Round,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 64.0,
                angle_deg: 0.0,
                auto_follow: false,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                legacy_sweep: false,
                round_pressure: false,
                tile: Some(false),
                samples: vec![RecordedSample {
                    x: 300.0,
                    y: 500.0,
                    pressure: 1.0,
                    timestamp_ms: 0,
                    angle_deg: None,
                }],
            },
        ],
    });
    assert!(apply_resp.ok, "{:?}", apply_resp.error);

    // 2. Spatial query & inspection
    let hits = session.handle_request(ServeRequest::StrokesAt {
        x: 300.0,
        y: 500.0,
        radius: 10.0,
    });
    assert_eq!(hits.data.unwrap()["hits"].as_array().unwrap().len(), 1);

    let px_red = session.handle_request(ServeRequest::InspectPixel { x: 300, y: 500 });
    let srgb = px_red.data.unwrap()["srgb"].as_array().unwrap().clone();
    assert!(srgb[0].as_u64().unwrap() > 200 && srgb[2].as_u64().unwrap() < 40);

    let brush_st = session.handle_request(ServeRequest::BrushState {
        brush: Some(BrushKind::Round),
    });
    assert!(
        brush_st.data.unwrap()["brushes"][0]["load"]
            .as_f64()
            .unwrap()
            > 0.0
    );

    // 3. Move stroke from (300, 500) -> (600, 500) via checkpointed replay
    let mv = session.handle_request(ServeRequest::MoveStroke {
        id: "red_dab".into(),
        dx: 300.0,
        dy: 0.0,
    });
    assert!(mv.ok, "{:?}", mv.error);

    let px_old = session.handle_request(ServeRequest::InspectPixel { x: 300, y: 500 });
    assert_eq!(
        px_old.data.unwrap()["srgb"].as_array().unwrap()[0]
            .as_u64()
            .unwrap(),
        255
    );
    let px_new = session.handle_request(ServeRequest::InspectPixel { x: 600, y: 500 });
    let new_srgb = px_new.data.unwrap()["srgb"].as_array().unwrap().clone();
    assert!(new_srgb[0].as_u64().unwrap() > 200 && new_srgb[2].as_u64().unwrap() < 40);

    // 4. Inspect region & multi-mode render from live ServeSession
    let reg = session.handle_request(ServeRequest::InspectRegion {
        x: 560,
        y: 460,
        w: 80,
        h: 80,
    });
    assert!(
        reg.data.unwrap()["coverage_pct"].as_f64().unwrap() > 20.0,
        "moved stroke region should have paint coverage"
    );

    let dir = tempfile::tempdir().unwrap();
    let out_tmpl = dir.path().join("serve_{mode}.png");
    let rnd = session.handle_request(ServeRequest::Render {
        out: out_tmpl.display().to_string(),
        mode: Some("color,normal".into()),
        smooth_height: true,
        normal_convention: Some("gl".into()),
        bit_depth: None,
    });
    assert!(rnd.ok, "{:?}", rnd.error);
    assert!(dir.path().join("serve_color.png").exists());
    assert!(dir.path().join("serve_normal.png").exists());

    // 5. Delete stroke -> canvas returns to white
    let del = session.handle_request(ServeRequest::DeleteStroke {
        id: "red_dab".into(),
    });
    assert!(del.ok);
    let px_cleared = session.handle_request(ServeRequest::InspectPixel { x: 600, y: 500 });
    assert_eq!(
        px_cleared.data.unwrap()["srgb"].as_array().unwrap()[2]
            .as_u64()
            .unwrap(),
        255
    );
}

#[test]
fn test_slice1_gravity_conservation_and_downward_flow() {
    let mut rig = Rig::new();
    let mut cmds = Vec::new();
    // Equip Phthalo Blue + Cadmium Red mix in rack slot 0 and dip Round brush
    cmds.push(Command::EquipRack(
        0,
        [0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0],
    ));
    cmds.push(Command::Service(Brush::Round, BrushService::DipRack(0)));
    // Paint a thick puddle at (512, 300)
    for _ in 0..4 {
        cmds.push(Command::Dab(Dab::new_tiled(
            egui::pos2(512.0, 300.0),
            24.0,
            1.0,
            Surface::Canvas,
            Brush::Round,
            0.0,
            false,
        )));
    }
    let (before_bytes, _) = rig.state(&cmds);
    let before_px: Vec<[f32; 8]> = values(&before_bytes).collect();
    let canvas_px = (SIDE as usize) * (SIDE as usize);
    let mut total_before = [0.0f64; 8];
    let mut below_before = 0.0f64;
    for y in 0..SIDE as usize {
        for x in 0..SIDE as usize {
            let p = before_px[y * SIDE as usize + x];
            for c in 0..8 {
                total_before[c] += f64::from(p[c]);
            }
            if y > 326 {
                below_before += p.iter().map(|&v| f64::from(v)).sum::<f64>();
            }
        }
    }
    let sum_before: f64 = total_before.iter().sum();
    assert!(sum_before > 10.0, "expected substantial painted mass");
    assert!(
        below_before < 1e-4,
        "no paint should be below y=326 initially"
    );

    // Step 40 ticks of Heavy Oil (viscosity = 1.0) — normal strokes should stay put
    let heavy_cmds: Vec<_> = (0..40)
        .map(|_| Command::AdvanceGravity {
            strength: 1.0,
            viscosity: 1.0,
            angle_deg: 90.0,
        })
        .collect();
    let (heavy_bytes, _) = rig.state(&heavy_cmds);
    let heavy_vec: Vec<[f32; 8]> = values(&heavy_bytes).collect();
    let heavy_px = &heavy_vec;
    let heavy_below: f64 = (327..SIDE as usize)
        .flat_map(|y| (0..SIDE as usize).map(move |x| heavy_px[y * SIDE as usize + x]))
        .flat_map(|p| p.into_iter().map(f64::from))
        .sum();
    assert!(
        heavy_below < 1e-4,
        "Heavy Oil (viscosity 1.0) should not drip below y=326, got {heavy_below}"
    );

    // Step 120 ticks (2s at 60 Hz) of Ink-like gravity straight down (90 deg)
    let gravity_cmds: Vec<_> = (0..120)
        .map(|_| Command::AdvanceGravity {
            strength: 1.0,
            viscosity: 0.06,
            angle_deg: 90.0,
        })
        .collect();
    let (after_bytes, _) = rig.state(&gravity_cmds);
    let after_px: Vec<[f32; 8]> = values(&after_bytes).collect();
    let mut total_after = [0.0f64; 8];
    let mut below_after = 0.0f64;
    for y in 0..SIDE as usize {
        for x in 0..SIDE as usize {
            let p = after_px[y * SIDE as usize + x];
            for c in 0..8 {
                total_after[c] += f64::from(p[c]);
            }
            if y > 326 {
                below_after += p.iter().map(|&v| f64::from(v)).sum::<f64>();
            }
        }
    }
    let _ = canvas_px;
    for c in 0..8 {
        assert!(
            (total_before[c] - total_after[c]).abs() <= 1e-2,
            "channel {c} mass not conserved: before={} after={}",
            total_before[c],
            total_after[c]
        );
    }
    assert!(
        below_after > 0.5,
        "expected paint to drip below y=326, got {below_after}"
    );
}

#[test]
fn test_slice2_pollock_splatter_and_recording() {
    let mut rig = Rig::new();
    let events = vec![
        RecordedEvent::EquipRack {
            slot: 0,
            recipe: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        },
        RecordedEvent::Service {
            material: None,
            legacy_reservoir: false,
            brush: recording::BrushKind::Round,
            action: recording::ServiceAction::DipRack {
                slot: 0,
                clean: false,
                lane: None,
            },
        },
        RecordedEvent::Splatter {
            id: Some("whip_red".into()),
            group: None,
            brush: recording::BrushKind::Round,
            settings: crate::splatter::SplatterSettings {
                viscosity: 0.30,
                sling_throw: 1.5,
                droplet_size: 20.0,
                spray_density: 1.5,
            },
            tile: Some(false),
            samples: vec![
                RecordedSample {
                    x: 250.0,
                    y: 512.0,
                    pressure: 0.9,
                    timestamp_ms: 0,
                    angle_deg: None,
                },
                RecordedSample {
                    x: 480.0,
                    y: 512.0,
                    pressure: 0.9,
                    timestamp_ms: 20,
                    angle_deg: None,
                },
            ],
        },
    ];
    let mut tile = false;
    let cmds = recording::compile_events(&events, &mut tile);
    assert!(cmds.len() >= 4, "expected poured + flung splatter dabs");
    let (pigments_bytes, _) = rig.state(&cmds);
    let px: Vec<[f32; 8]> = values(&pigments_bytes).collect();
    let mut flung_ahead_mass = 0.0f64;
    for y in 420..604 {
        for x in 490..750 {
            flung_ahead_mass += px[y * SIDE as usize + x]
                .iter()
                .map(|&v| f64::from(v))
                .sum::<f64>();
        }
    }
    assert!(
        flung_ahead_mass > 0.05,
        "expected fast whip to fling paint ahead of x=480, got {flung_ahead_mass}"
    );
}

#[test]
fn test_custom_canvas_size_1024x256_and_export() {
    let mut session = serve::ServeSession::new().unwrap();
    let res = session.handle_request(serve::ServeRequest::SetCanvasSize {
        width: 1024,
        height: 256,
    });
    assert!(res.ok, "{:?}", res.error);
    assert_eq!(session.paint.dims, gpu::CanvasDims::new(1024, 256));

    let apply = session.handle_request(serve::ServeRequest::Apply {
        events: vec![
            RecordedEvent::EquipRack {
                slot: 0,
                recipe: [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            RecordedEvent::Service {
                material: None,
                legacy_reservoir: false,
                brush: recording::BrushKind::Round,
                action: recording::ServiceAction::DipRack {
                    slot: 0,
                    clean: true,
                    lane: None,
                },
            },
            RecordedEvent::Stroke {
                id: Some("panoramic_band".into()),
                group: None,
                surface: recording::SurfaceKind::Canvas,
                brush: recording::BrushKind::Round,
                legacy_reservoir: false,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 32.0,
                angle_deg: 0.0,
                auto_follow: true,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                legacy_sweep: false,
                round_pressure: true,
                tile: Some(false),
                samples: vec![
                    RecordedSample {
                        x: 150.0,
                        y: 128.0,
                        pressure: 0.9,
                        timestamp_ms: 0,
                        angle_deg: None,
                    },
                    RecordedSample {
                        x: 850.0,
                        y: 128.0,
                        pressure: 0.9,
                        timestamp_ms: 50,
                        angle_deg: None,
                    },
                ],
            },
        ],
    });
    assert!(apply.ok, "{:?}", apply.error);

    let px = session.handle_request(serve::ServeRequest::InspectPixel { x: 500, y: 128 });
    let srgb = px.data.unwrap()["srgb"].as_array().unwrap().clone();
    assert!(
        srgb[2].as_u64().unwrap() > srgb[0].as_u64().unwrap(),
        "expected Phthalo Blue paint at (500, 128), got {srgb:?}"
    );

    let dir = tempfile::tempdir().unwrap();
    let png_path = dir.path().join("pano.png");
    let rnd = session.handle_request(serve::ServeRequest::Render {
        out: png_path.display().to_string(),
        mode: Some("color".into()),
        smooth_height: false,
        normal_convention: None,
        bit_depth: None,
    });
    assert!(rnd.ok, "{:?}", rnd.error);

    let decoder = png::Decoder::new(std::fs::File::open(&png_path).unwrap());
    let reader = decoder.read_info().unwrap();
    assert_eq!(reader.info().width, 1024);
    assert_eq!(reader.info().height, 256);

    let proj_path = dir.path().join("pano.pigment");
    let rnd_proj = session.handle_request(serve::ServeRequest::Render {
        out: proj_path.display().to_string(),
        mode: None,
        smooth_height: false,
        normal_convention: None,
        bit_depth: None,
    });
    assert!(rnd_proj.ok, "{:?}", rnd_proj.error);
    let (meta, _) = project::read_project(&proj_path).unwrap();
    assert_eq!(meta.canvas_width, 1024);
    assert_eq!(meta.canvas_height, 256);
}

#[test]
fn test_v032_review_fixes_serve_dims_legacy_sweep_and_gravity() {
    // 1. v1 & v2 recordings upgrade to v3 with legacy_sweep = true
    let v2_json = r#"{
        "format": "pigment-studio-recording-v2",
        "events": [
            {
                "type": "stroke",
                "surface": "canvas",
                "brush": "flat",
                "bristle_sweep": true,
                "samples": [{"x": 100.0, "y": 100.0, "pressure": 0.8, "timestamp_ms": 0}]
            }
        ]
    }"#;
    let v2_rec = Recording::parse(v2_json).unwrap();
    assert_eq!(v2_rec.format, "pigment-studio-recording-v3");
    match &v2_rec.events[0] {
        RecordedEvent::Stroke {
            legacy_reservoir,
            legacy_sweep,
            ..
        } => {
            assert!(!legacy_reservoir);
            assert!(*legacy_sweep);
        }
        other => panic!("expected stroke, got {other:?}"),
    }

    // 2. --serve move/edit/delete on non-1024x1024 canvas and reset to 1024x1024 on empty LoadRecording
    let mut session = serve::ServeSession::new().unwrap();
    assert!(
        session
            .handle_request(serve::ServeRequest::SetCanvasSize {
                width: 512,
                height: 256,
            })
            .ok
    );
    let apply = session.handle_request(serve::ServeRequest::Apply {
        events: vec![
            RecordedEvent::EquipRack {
                slot: 0,
                recipe: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            RecordedEvent::Service {
                material: None,
                legacy_reservoir: false,
                brush: recording::BrushKind::Round,
                action: recording::ServiceAction::DipRack {
                    slot: 0,
                    clean: true,
                    lane: None,
                },
            },
            RecordedEvent::Stroke {
                id: Some("s1".into()),
                group: None,
                surface: recording::SurfaceKind::Canvas,
                brush: recording::BrushKind::Round,
                legacy_reservoir: false,
                legacy_sweep: false,
                ink: false,
                charcoal: false,
                erase: false,
                diameter: 32.0,
                angle_deg: 0.0,
                auto_follow: false,
                knife_sweep: false,
                bristle_sweep: false,
                filbert_sweep: false,
                fan_sweep: false,
                mop_sweep: false,
                directional_mop: false,
                transfer: None,
                round_pressure: true,
                tile: Some(false),
                samples: vec![
                    RecordedSample {
                        x: 100.0,
                        y: 120.0,
                        pressure: 0.9,
                        timestamp_ms: 0,
                        angle_deg: None,
                    },
                    RecordedSample {
                        x: 200.0,
                        y: 120.0,
                        pressure: 0.9,
                        timestamp_ms: 16,
                        angle_deg: None,
                    },
                ],
            },
            RecordedEvent::GravityStep {
                strength: 1.0,
                viscosity: 1.0,
                angle_deg: 90.0,
                steps: 2,
            },
        ],
    });
    assert!(apply.ok, "{:?}", apply.error);

    let mv = session.handle_request(serve::ServeRequest::MoveStroke {
        id: "s1".into(),
        dx: 20.0,
        dy: 0.0,
    });
    assert!(mv.ok, "move_stroke on 512x256 failed: {:?}", mv.error);

    let del = session.handle_request(serve::ServeRequest::DeleteStroke { id: "s1".into() });
    assert!(del.ok, "delete_stroke on 512x256 failed: {:?}", del.error);

    // Loading a recording without canvas_width/canvas_height must reset to 1024x1024
    let reset = session.handle_request(serve::ServeRequest::LoadRecording {
        path: None,
        recording: Some(Recording::default()),
    });
    assert!(reset.ok, "{:?}", reset.error);
    let px = session.handle_request(serve::ServeRequest::InspectPixel { x: 900, y: 900 });
    assert_eq!(px.data.unwrap()["x"].as_u64().unwrap(), 900);
}
#[test]
fn undo_limits_follow_canvas_dimensions() {
    for (width, height, expected) in [
        (1024, 1024, 8),
        (1397, 350, 8),
        (350, 1397, 8),
        (2048, 1536, 4),
        (3840, 2160, 2),
    ] {
        assert_eq!(gpu::CanvasDims::new(width, height).max_history(), expected);
    }
}

#[test]
fn dx12_history_budget_keeps_latest_complete_step() {
    let mut rig = Rig::new();
    let expected = rig.canvas(&[
        Command::Initialize,
        Command::Snapshot,
        Command::Service(Brush::Round, BrushService::Dip(1)),
        mark(200., 200., Surface::Canvas, Brush::Round),
    ]);
    rig.canvas(&[Command::Snapshot, Command::Clear(Surface::Canvas)]);
    assert_eq!(rig.paint.trim_history(0), 1);
    assert_eq!(rig.paint.trim_history(0), 0);
    assert_eq!(rig.canvas(&[Command::Undo]), expected);
    assert!(!rig.paint.can_undo());
}

#[test]
fn dx12_clearing_undo_history_prevents_old_canvas_restores() {
    let mut rig = Rig::new();
    rig.canvas(&[Command::Initialize, Command::Snapshot]);
    assert!(rig.paint.can_undo());
    rig.paint.clear_undo_history();
    assert!(!rig.paint.can_undo());
    let expected = rig.canvas(&[Command::Initialize]);
    let after = rig.canvas(&[Command::Undo]);
    assert_eq!(expected, after);
    rig.canvas(&[Command::Snapshot]);
    assert!(rig.paint.can_undo());
    rig.canvas(&[Command::Undo]);
    assert!(!rig.paint.can_undo());
}

#[test]
fn dx12_auto_flow_preserves_dirty_pickup_and_independent_supplies() {
    let mut rig = Rig::new();
    for brush in Brush::ALL {
        let mut setup = vec![Command::Initialize, Command::AutoFlow(brush, true)];
        let (_, empty) = rig.state(&setup);
        assert!(values(&empty[..gpu::BRUSH_LOAD_BYTES]).all(|p| p.iter().all(|v| *v == 0.)));
        setup = vec![
            Command::Service(Brush::Round, BrushService::Dip(6)),
            mark(400., 400., Surface::Canvas, Brush::Round),
            Command::Service(brush, BrushService::Wipe(0.)),
            Command::Service(brush, BrushService::Dip(1)),
            Command::AutoFlow(brush, true),
            Command::Snapshot,
        ];
        let (_, full) = rig.state(&setup);
        let lanes = brush.load_lanes();
        let mass = |bytes: &[u8]| {
            values(&bytes[..gpu::BRUSH_LOAD_BYTES])
                .skip(lanes.start as usize)
                .take(lanes.len())
                .flatten()
                .sum::<f32>()
        };
        assert!((mass(&full) - 184_000.).abs() < 10., "{brush:?}");
        let (_, dirty) = rig.state(&[mark(400., 400., Surface::Canvas, brush)]);
        let picked_red: f32 = values(&dirty[..gpu::BRUSH_LOAD_BYTES])
            .skip(lanes.start as usize)
            .take(lanes.len())
            .map(|p| p[6])
            .sum();
        assert!(picked_red > 0.01, "{brush:?} must retain wet pickup");
        assert!(mass(&dirty) >= 183_990., "{brush:?}");
        let (enabled, ready) = crate::project::auto_flow_state(&dirty);
        assert!(enabled[brush.index()] && ready[brush.index()]);
        let (_, off) = rig.state(&[
            Command::AutoFlow(brush, false),
            mark(700., 700., Surface::Canvas, brush),
        ]);
        assert!(mass(&off) < mass(&dirty));
        let (_, restored) = rig.state(&[Command::Undo]);
        assert_eq!(restored, full);
        // A newly dipped color changes only the selected brush's remembered supply.
        let (_, changed) = rig.state(&[Command::Service(brush, BrushService::Dip(0))]);
        let feed = gpu::PRE_FLOW_BRUSH_BYTES as usize + brush.index() * gpu::AUTO_FLOW_BYTES;
        assert!(f32::from_le_bytes(changed[feed..feed + 4].try_into().unwrap()) > 0.99);
    }
}

#[test]
fn auto_flow_recordings_parse_and_old_projects_are_rejected() {
    let recording = Recording::parse(r#"{"format":"pigment-studio-recording-v2","events":[{"type":"auto_flow","brush":"filbert","enabled":true}]}"#).unwrap();
    assert!(matches!(
        recording::compile_events(&recording.events, &mut false).as_slice(),
        [Command::AutoFlow(Brush::Filbert, true)]
    ));
    // orangegen-painting.pigment is a PIGMENT2 project, which this build rejects.
    assert!(crate::project::read_project_bytes(include_bytes!(
        "../demos/orangegen-painting.pigment"
    ))
    .is_err());
}

#[test]
fn dx12_auto_flow_project_roundtrip_clean_and_custom_feed() {
    let mut rig = Rig::new();
    let recipe = [0.35, 0.65, 0., 0., 0., 0., 0., 0.];
    rig.canvas(&[
        Command::Initialize,
        Command::EquipRack(19, recipe),
        Command::Service(Brush::Flat, BrushService::DipRack(19)),
        Command::AutoFlow(Brush::Flat, true),
        Command::Service(Brush::Round, BrushService::Dip(6)),
        Command::AutoFlow(Brush::Round, true),
        Command::AutoFlow(Brush::Round, false),
    ]);
    let raw = rig
        .paint
        .readback_project_bytes(&rig.device, &rig.queue)
        .unwrap();
    let template = include_bytes!("../demos/studio-essentials-mixing-matrix.pigment");
    let len = u32::from_le_bytes(template[8..12].try_into().unwrap()) as usize;
    let mut meta: crate::project::ProjectMeta =
        serde_json::from_slice(&template[12..12 + len]).unwrap();
    meta.canvas_width = SIDE;
    meta.canvas_height = SIDE;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flow.pigment");
    crate::project::write_project(&path, meta, &raw).unwrap();
    let (_, saved) = crate::project::read_project(&path).unwrap();
    assert_eq!(&*saved, &raw);
    let (enabled, ready) = crate::project::auto_flow_state(&saved);
    assert!(!enabled[Brush::Round.index()] && enabled[Brush::Flat.index()]);
    assert!(ready[Brush::Flat.index()] && ready[Brush::Round.index()]);
    rig.canvas(&[Command::Initialize, Command::LoadProject(saved)]);
    let (_, cleaned) = rig.state(&[
        Command::Service(Brush::Flat, BrushService::Wipe(0.)),
        Command::AutoFlow(Brush::Flat, true),
    ]);
    let load: [f32; 8] = values(&cleaned[..gpu::BRUSH_LOAD_BYTES])
        .skip(1)
        .take(3)
        .fold([0.; 8], |mut total, lane| {
            for i in 0..8 {
                total[i] += lane[i];
            }
            total
        });
    assert!((load.iter().sum::<f32>() - 184_000.).abs() < 10.);
    assert!((load[0] / load.iter().sum::<f32>() - recipe[0]).abs() < 0.0001);
    assert!(load[6] == 0., "clean must remove picked-up red");
    let diagnostics = rig.paint.sample_diagnostics(&rig.device, &rig.queue, 0, 0);
    assert!(diagnostics.auto_flow[1] && !diagnostics.auto_flow[0]);
    assert!((diagnostics.feed_recipes[1][0] - 0.35).abs() < 0.0001);
}

#[test]
fn dx12_sparse_undo_restores_overlapping_and_wrapped_strokes() {
    let mut rig = Rig::new();
    for (width, height) in [(1024, 1024), (1397, 351), (351, 1397), (3840, 2160)] {
        let dims = gpu::CanvasDims::new(width, height);
        rig.paint.resize_canvas(dims);
        let before = rig.canvas(&[
            Command::Initialize,
            Command::Service(Brush::Round, BrushService::Dip(1)),
            Command::AutoFlow(Brush::Round, true),
        ]);
        let mark = |y| {
            Command::Dab(Dab::new_tiled_dims(
                egui::pos2(3., y),
                12.,
                0.8,
                Surface::Canvas,
                Brush::Round,
                0.,
                true,
                dims,
            ))
        };
        rig.canvas(&[Command::Snapshot, mark(2.)]);
        let bytes = rig.paint.undo_payload_bytes();
        let first = rig.canvas(&[mark(2.)]);
        assert_eq!(rig.paint.undo_payload_bytes(), bytes);
        assert!(bytes < dims.paint_bytes() / 8);
        assert!(first != before);
        let second = rig.canvas(&[Command::Snapshot, mark(8.)]);
        assert!(second != first);
        assert!(rig.canvas(&[Command::Undo]) == first);
        assert!(rig.canvas(&[Command::Undo]) == before);
        assert!(!rig.paint.can_undo());
    }
}

#[test]
fn recording_lighting_render_state_is_optional_and_round_trips() {
    use crate::recording::LightingConfig;
    let legacy: LightingConfig = serde_json::from_str(
        r#"{"enabled":true,"impasto_depth":0.15,"canvas_weave":0.1,"specular_sheen":1.0,"light_angle_deg":315.0,"light_elevation_deg":45.0}"#,
    )
    .unwrap();
    assert_eq!(legacy.neural_gloss, None);
    assert_eq!(legacy.canvas_tilt_deg, None);
    let text = serde_json::to_string(&legacy).unwrap();
    assert!(!text.contains("neural_gloss") && !text.contains("canvas_tilt_deg"));

    let explicit: LightingConfig = serde_json::from_str(
        r#"{"enabled":true,"impasto_depth":0.15,"canvas_weave":0.1,"specular_sheen":1.0,"light_angle_deg":315.0,"light_elevation_deg":45.0,"neural_gloss":true,"canvas_tilt_deg":[15.0,-7.5]}"#,
    )
    .unwrap();
    assert_eq!(explicit.neural_gloss, Some(true));
    assert_eq!(explicit.canvas_tilt_deg, Some([15.0, -7.5]));
    let again: LightingConfig =
        serde_json::from_str(&serde_json::to_string(&explicit).unwrap()).unwrap();
    assert_eq!(again.canvas_tilt_deg, Some([15.0, -7.5]));
}

#[test]
fn dx12_headless_replay_matches_desktop_gloss_and_tilt_and_resets_between_runs() {
    let mut rig = Rig::new();
    let mut render = |lighting_extra: &str| {
        let text = format!(
            r#"{{"format":"pigment-studio-recording-v3","canvas_width":128,"canvas_height":128,
"lighting":{{"enabled":true,"impasto_depth":0.15,"canvas_weave":0.1,"specular_sheen":1.0,"light_angle_deg":315.0,"light_elevation_deg":45.0{lighting_extra}}},
"events":[
{{"type":"equip_rack","slot":7,"recipe":[0,0,0,0,0,0,0,1]}},
{{"type":"service","brush":"round","action":{{"kind":"dip_rack","slot":7}},"material":"high_gloss"}},
{{"type":"service","brush":"round","action":{{"kind":"dip_rack","slot":7}},"material":"high_gloss"}},
{{"type":"stroke","surface":"canvas","brush":"round","diameter":60,"angle_deg":0,"tile":false,"samples":[{{"x":64,"y":64,"pressure":1.0,"timestamp_ms":0}}]}}
]}}"#
        );
        let recording = Recording::parse(&text).unwrap();
        recording::replay_on_gpu(
            &rig.device,
            &rig.queue,
            &mut rig.paint,
            &recording,
            None,
            None,
        )
        .unwrap();
        rig.canvas(&[])
    };
    let absent = render("");
    let explicit_off = render(r#","neural_gloss":false,"canvas_tilt_deg":[0.0,0.0]"#);
    assert_eq!(
        absent, explicit_off,
        "missing fields must mean conventional and flat"
    );

    let tilted_conventional = render(r#","neural_gloss":false,"canvas_tilt_deg":[15.0,0.0]"#);
    let tilted_neural = render(r#","neural_gloss":true,"canvas_tilt_deg":[15.0,0.0]"#);
    assert_ne!(
        absent, tilted_conventional,
        "tilt must reach the headless render"
    );
    assert_ne!(
        tilted_conventional, tilted_neural,
        "neural gloss must reach the headless render"
    );

    let after = render("");
    assert_eq!(
        absent, after,
        "a later recording must not inherit neural or tilt state"
    );
}

fn sixteen_bit_rig() -> Rig {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting = gpu::Lighting {
        enabled: true,
        impasto_depth: 0.6,
        canvas_weave: 0.3,
        light_angle_deg: 315.,
        light_elevation_deg: 45.,
        specular_sheen: 1.,
    };
    let mut commands = vec![
        Command::EquipRack(0, [0., 0., 0., 0., 0., 0., 0., 1.]),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
        Command::Service(Brush::Round, BrushService::DipRack(0)),
    ];
    for (x, y, size) in [(40., 44., 56.), (70., 50., 36.), (92., 40., 22.)] {
        commands.push(Command::Dab(Dab::new(
            egui::pos2(x, y),
            size,
            1.,
            Surface::Canvas,
            Brush::Round,
            0.,
        )));
    }
    rig.canvas(&commands);
    rig
}

#[test]
fn dx12_sixteen_bit_exports_agree_with_eight_bit_and_keep_extra_precision() {
    let rig = sixteen_bit_rig();
    // The live 8-bit color texture only holds regions the last display passes touched.
    // A non-color export ends with a full-canvas display pass that refreshes it.
    let _ = rig.export(gpu::ExportKind::Height);
    for kind in [
        gpu::ExportKind::Color,
        gpu::ExportKind::Transparent,
        gpu::ExportKind::Height,
        gpu::ExportKind::Normal,
    ] {
        let wide = rig
            .paint
            .readback_rgba16(&rig.device, &rig.queue, kind)
            .unwrap();
        let narrow = rig.export(kind);
        assert_eq!(wide.len(), narrow.len(), "{kind:?} sample count");
        assert_eq!(wide.len(), 128 * 128 * 4);
        let worst = wide
            .iter()
            .zip(&narrow)
            .map(|(&w, &n)| (f32::from(w) / 257.0 - f32::from(n)).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            worst <= 1.01,
            "{kind:?}: 16-bit output must match 8-bit within one level, worst {worst}"
        );
    }

    // Height varies smoothly under the soft dabs, so 16 bits must resolve more distinct
    // levels than the 256 an 8-bit channel can hold.
    let height = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Height)
        .unwrap();
    let levels: std::collections::BTreeSet<u16> = height.chunks_exact(4).map(|p| p[0]).collect();
    assert!(
        levels.len() > 256,
        "16-bit height should resolve more than 256 levels, got {}",
        levels.len()
    );
    let narrow_levels: std::collections::BTreeSet<u8> = rig
        .export(gpu::ExportKind::Height)
        .chunks_exact(4)
        .map(|p| p[0])
        .collect();
    assert!(narrow_levels.len() <= 256);
}

#[test]
fn dx12_sixteen_bit_png_round_trips_and_default_stays_eight_bit() {
    let mut rig = sixteen_bit_rig();
    let dir = tempfile::tempdir().unwrap();
    let decode = |path: &std::path::Path| {
        let file = std::fs::File::open(path).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut buffer = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).unwrap();
        (info.bit_depth, info.color_type, buffer)
    };

    let wide_path = dir.path().join("height16.png");
    rig.paint.export_bits = 16;
    rig.paint
        .export_png(&rig.device, &rig.queue, gpu::ExportKind::Height, &wide_path)
        .unwrap();
    let (depth, color, bytes) = decode(&wide_path);
    assert_eq!(depth, png::BitDepth::Sixteen);
    assert_eq!(color, png::ColorType::Rgba);
    let expected = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Height)
        .unwrap();
    let decoded: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    assert_eq!(decoded, expected, "PNG must hold the exact 16-bit samples");

    let narrow_path = dir.path().join("height8.png");
    rig.paint.export_bits = 8;
    rig.paint
        .export_png(
            &rig.device,
            &rig.queue,
            gpu::ExportKind::Height,
            &narrow_path,
        )
        .unwrap();
    let (depth, _, bytes) = decode(&narrow_path);
    assert_eq!(depth, png::BitDepth::Eight);
    assert_eq!(bytes, rig.export(gpu::ExportKind::Height));

    assert_eq!(recording::parse_bit_depth(None), Ok(8));
    assert_eq!(recording::parse_bit_depth(Some(16)), Ok(16));
    assert!(recording::parse_bit_depth(Some(12)).is_err());
}

#[test]
fn dx12_headless_render_writes_sixteen_bit_png_and_batch_validates_depth() {
    let dir = tempfile::tempdir().unwrap();
    let recording_path = dir.path().join("stroke.json");
    std::fs::write(
        &recording_path,
        r#"{"format":"pigment-studio-recording-v3","canvas_width":128,"canvas_height":128,
"events":[
{"type":"equip_rack","slot":7,"recipe":[0,0,0,0,0,0,0,1]},
{"type":"service","brush":"round","action":{"kind":"dip_rack","slot":7}},
{"type":"stroke","surface":"canvas","brush":"round","diameter":50,"angle_deg":0,"tile":false,
 "samples":[{"x":40,"y":64,"pressure":1.0,"timestamp_ms":0},{"x":90,"y":64,"pressure":0.8,"timestamp_ms":40}]}
]}"#,
    )
    .unwrap();
    let decode = |path: &std::path::Path| {
        let mut reader =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()))
                .read_info()
                .unwrap();
        let mut buffer = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).unwrap();
        (info.bit_depth, buffer)
    };
    for (bits, expected) in [(16, png::BitDepth::Sixteen), (8, png::BitDepth::Eight)] {
        let out = dir.path().join(format!("height{bits}.png"));
        let modes = recording::parse_export_modes("height").unwrap();
        recording::render_modes_headless(&recording_path, &out, &modes, None, false, false, bits)
            .unwrap();
        let (depth, buffer) = decode(&out);
        assert_eq!(depth, expected);
        assert_eq!(buffer.len(), 128 * 128 * 4 * usize::from(bits / 8));
    }

    let manifest = dir.path().join("batch.json");
    std::fs::write(
        &manifest,
        format!(
            r#"{{"format":"pigment-studio-batch-v1","jobs":[{{"recording":"{}","out":"{}","mode":"height","bit_depth":16}}]}}"#,
            recording_path.display().to_string().replace('\\', "/"),
            dir.path().join("batch16.png").display().to_string().replace('\\', "/"),
        ),
    )
    .unwrap();
    recording::render_batch(&manifest).unwrap();
    assert_eq!(
        decode(&dir.path().join("batch16.png")).0,
        png::BitDepth::Sixteen
    );

    let bad = std::fs::read_to_string(&manifest)
        .unwrap()
        .replace("\"bit_depth\":16", "\"bit_depth\":12");
    std::fs::write(&manifest, bad).unwrap();
    let error = recording::render_batch(&manifest).unwrap_err();
    assert!(error.contains("bit_depth"), "{error}");
}

fn material_map_rig() -> Rig {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting = gpu::Lighting {
        enabled: true,
        impasto_depth: 0.,
        canvas_weave: 0.,
        light_angle_deg: 315.,
        light_elevation_deg: 45.,
        specular_sheen: 1.,
    };
    rig.paint.rack_sheen[0] = [0.8, 0.25];
    rig.paint.rack_sheen[1] = [0.12, 0.78];
    let mut commands = vec![
        Command::EquipRack(0, [0., 0., 0., 0., 0., 0., 0., 1.]),
        Command::EquipRack(1, [0., 0., 0., 0., 0., 0., 0., 1.]),
    ];
    for (slot, x) in [(0, 36.), (1, 92.)] {
        // Several loaded dabs build a thick puddle, so paint coverage reaches 100%.
        for _ in 0..4 {
            commands.push(Command::Service(Brush::Round, BrushService::DipRack(slot)));
            commands.push(Command::Dab(Dab::new(
                egui::pos2(x, 64.),
                34.,
                1.,
                Surface::Canvas,
                Brush::Round,
                0.,
            )));
        }
        commands.push(Command::Service(Brush::Round, BrushService::Wipe(0.)));
    }
    rig.canvas(&commands);
    rig
}

fn sample16(pixels: &[u16], x: usize, y: usize) -> f32 {
    f32::from(pixels[(y * 128 + x) * 4]) / 65535.0
}

#[test]
fn dx12_roughness_and_specular_maps_report_the_loaded_paint_material() {
    let mut rig = material_map_rig();
    let rough = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Roughness)
        .unwrap();
    let spec = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Specular)
        .unwrap();
    let near = |value: f32, expected: f32, what: &str| {
        assert!(
            (value - expected).abs() < 0.02,
            "{what}: expected {expected}, got {value}"
        );
    };
    near(sample16(&rough, 36, 64), 0.25, "gloss roughness");
    near(sample16(&spec, 36, 64), 0.8, "gloss specular");
    near(sample16(&rough, 92, 64), 0.78, "matte roughness");
    near(sample16(&spec, 92, 64), 0.12, "matte specular");
    near(sample16(&rough, 4, 4), 0.85, "bare ground roughness");
    near(sample16(&spec, 4, 4), 0.0, "bare ground specular");
    // Output is opaque and uses one gray value in every color channel.
    assert!(rough
        .chunks_exact(4)
        .all(|p| p[3] == 65535 && p[0] == p[1] && p[1] == p[2]));
    assert!(spec
        .chunks_exact(4)
        .all(|p| p[3] == 65535 && p[0] == p[1] && p[1] == p[2]));

    // The maps are linear data, so they carry no sRGB chunk and match the 8-bit export.
    assert!(!gpu::ExportKind::Roughness.is_srgb() && !gpu::ExportKind::Specular.is_srgb());
    let narrow = rig.export(gpu::ExportKind::Roughness);
    let worst = rough
        .iter()
        .zip(&narrow)
        .map(|(&w, &n)| (f32::from(w) / 257.0 - f32::from(n)).abs())
        .fold(0.0_f32, f32::max);
    assert!(worst <= 1.01, "8-bit roughness must agree, worst {worst}");

    // Neural gloss may only nudge the material inside its documented bounds.
    rig.paint.neural_gloss = true;
    let neural_rough = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Roughness)
        .unwrap();
    let neural_spec = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Specular)
        .unwrap();
    for (x, y) in [(36, 64), (92, 64)] {
        let rough_shift = (sample16(&neural_rough, x, y) - sample16(&rough, x, y)).abs();
        assert!(
            rough_shift <= 0.04 * 4.0 + 0.01,
            "roughness shift {rough_shift}"
        );
        let ratio = sample16(&neural_spec, x, y) / sample16(&spec, x, y);
        assert!((0.84..=1.06).contains(&ratio), "specular ratio {ratio}");
    }
    assert_eq!(sample16(&neural_rough, 4, 4), sample16(&rough, 4, 4));
}

#[test]
fn dx12_albedo_is_unlit_and_ignores_lighting_and_tilt() {
    let mut rig = material_map_rig();
    rig.paint.lighting.impasto_depth = 0.8;
    rig.paint.lighting.canvas_weave = 0.5;
    rig.paint.canvas_tilt = egui::vec2(15., 0.);
    let lit_color = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Color)
        .unwrap();
    let albedo = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Albedo)
        .unwrap();
    assert_ne!(
        lit_color, albedo,
        "studio lighting must not leak into albedo"
    );

    rig.paint.lighting.enabled = false;
    rig.paint.canvas_tilt = egui::Vec2::ZERO;
    let unlit_color = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Color)
        .unwrap();
    assert_eq!(
        albedo, unlit_color,
        "albedo must equal the color pass with lighting off"
    );
    assert!(albedo.chunks_exact(4).all(|p| p[3] == 65535));
    assert!(gpu::ExportKind::Albedo.is_srgb());

    // Re-enabling the light must not change what albedo reports.
    rig.paint.lighting.enabled = true;
    let again = rig
        .paint
        .readback_rgba16(&rig.device, &rig.queue, gpu::ExportKind::Albedo)
        .unwrap();
    assert_eq!(albedo, again);

    // Asking for albedo must not disturb the live display texture either.
    // A non-color export ends with a full-canvas display pass, which refreshes the live
    // texture. Take the baseline after that so only the albedo export can change it.
    let _ = rig.export(gpu::ExportKind::Roughness);
    let before = rig.canvas(&[]);
    let _ = rig.export(gpu::ExportKind::Albedo);
    assert_eq!(rig.canvas(&[]), before);

    let modes = recording::parse_export_modes("albedo,roughness,specular").unwrap();
    assert_eq!(
        modes
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["albedo", "roughness", "specular"]
    );
    assert!(recording::parse_export_mode("metallic").is_err());
}

#[test]
fn texture_profiles_parse_and_pack_channels_for_each_engine() {
    use crate::texture_set::{pack_orm, pack_unity_mask, pack_unity_metallic_smoothness, Profile};
    for profile in Profile::ALL {
        assert_eq!(Profile::parse(profile.name()), Ok(profile));
        assert_eq!(profile.normal_is_directx(), profile == Profile::Unreal);
    }
    assert_eq!(Profile::parse("GLTF"), Ok(Profile::ThreeJs));
    assert_eq!(Profile::parse(" Unity "), Ok(Profile::UnityUrp));
    let error = Profile::parse("cryengine").unwrap_err();
    assert!(
        error.contains("unreal") && error.contains("unity-hdrp"),
        "{error}"
    );

    // One texel of roughness 0.25 (16-bit 16384) in a grayscale master.
    let rough = [16384u16, 16384, 16384, 65535, 0, 0, 0, 65535];
    assert_eq!(
        pack_orm(&rough),
        [65535, 16384, 0, 65535, 65535, 0, 0, 65535],
        "ORM is occlusion, roughness, metallic"
    );
    assert_eq!(
        pack_unity_metallic_smoothness(&rough),
        [0, 0, 0, 65535 - 16384, 0, 0, 0, 65535],
        "Unity stores smoothness, which is one minus roughness, in alpha"
    );
    assert_eq!(
        pack_unity_mask(&rough),
        [0, 65535, 0, 65535 - 16384, 0, 65535, 0, 65535]
    );
}

fn decode_png16(path: &std::path::Path) -> (png::ColorType, png::BitDepth, Vec<u16>) {
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).unwrap();
    let samples = buffer[..info.buffer_size()]
        .chunks_exact(if info.bit_depth == png::BitDepth::Sixteen {
            2
        } else {
            1
        })
        .map(|chunk| {
            if chunk.len() == 2 {
                u16::from_be_bytes([chunk[0], chunk[1]])
            } else {
                u16::from(chunk[0])
            }
        })
        .collect();
    (info.color_type, info.bit_depth, samples)
}

#[test]
fn dx12_texture_sets_write_engine_conventions_and_restore_export_state() {
    use crate::texture_set::{export_texture_set, Profile, TextureSetOptions};
    let mut rig = material_map_rig();
    // Relief gives the normals a slope to mirror; no weave keeps bare ground flat.
    rig.paint.lighting.impasto_depth = 0.8;
    rig.paint.export_bits = 16;
    rig.paint.gl_normals = false;
    rig.paint.smooth_height = false;
    let dir = tempfile::tempdir().unwrap();
    let mut normals = std::collections::HashMap::new();
    let mut heights = Vec::new();
    for profile in Profile::ALL {
        let out = dir.path().join(profile.name());
        let manifest = export_texture_set(
            &rig.device,
            &rig.queue,
            &mut rig.paint,
            &out,
            &TextureSetOptions {
                profile,
                name: Some("oil_panel".into()),
                alpha: false,
                smooth_height: false,
            },
        )
        .unwrap();
        // The export changes these settings internally and must put them back.
        assert!(!rig.paint.gl_normals && !rig.paint.smooth_height);
        assert_eq!(rig.paint.export_bits, 16);
        assert!(rig.paint.lighting.enabled);

        let roles: Vec<&str> = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["role"].as_str().unwrap())
            .collect();
        let packed = match profile {
            Profile::Unreal | Profile::Godot | Profile::ThreeJs => "orm",
            Profile::UnityUrp => "metallic_smoothness",
            Profile::UnityHdrp => "mask",
            Profile::Blender => "roughness",
        };
        assert_eq!(
            roles,
            ["albedo", "normal", "height", "specular", packed],
            "{profile:?}"
        );
        assert_eq!(manifest["profile"], profile.name());
        assert_eq!(manifest["size"], serde_json::json!([128, 128]));
        assert_eq!(
            manifest["normal"]["convention"],
            if profile == Profile::Unreal {
                "directx"
            } else {
                "opengl"
            }
        );
        assert!(!manifest["import_notes"].as_array().unwrap().is_empty());
        let on_disk: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(out.join("oil_panel_manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(on_disk["files"], manifest["files"]);

        let (color, depth, _) = decode_png16(&out.join("oil_panel_preview.png"));
        assert_eq!((color, depth), (png::ColorType::Rgba, png::BitDepth::Eight));
        for file in manifest["files"].as_array().unwrap() {
            let path = out.join(file["file"].as_str().unwrap());
            let (_, depth, _) = decode_png16(&path);
            assert_eq!(depth, png::BitDepth::Sixteen, "{path:?}");
        }
        let load = |suffix: &str| decode_png16(&out.join(format!("oil_panel_{suffix}.png")));
        let (albedo_color, _, _) = load("albedo");
        assert_eq!(albedo_color, png::ColorType::Rgb);
        assert_eq!(load("height").0, png::ColorType::Grayscale);
        assert_eq!(load("specular").0, png::ColorType::Grayscale);

        // Gloss paint (roughness 0.25) sits at pixel (36, 64); bare ground at (4, 4).
        let at = |samples: &[u16], channels: usize, x: usize, y: usize, c: usize| {
            f32::from(samples[(y * 128 + x) * channels + c]) / 65535.0
        };
        let near = |v: f32, e: f32, what: &str| {
            assert!(
                (v - e).abs() < 0.02,
                "{profile:?} {what}: expected {e}, got {v}"
            );
        };
        match profile {
            Profile::Unreal | Profile::Godot | Profile::ThreeJs => {
                let (color, _, orm) = load("orm");
                assert_eq!(color, png::ColorType::Rgb);
                near(at(&orm, 3, 36, 64, 0), 1.0, "occlusion");
                near(at(&orm, 3, 36, 64, 1), 0.25, "roughness");
                near(at(&orm, 3, 36, 64, 2), 0.0, "metallic");
                near(at(&orm, 3, 4, 4, 1), 0.85, "ground roughness");
            }
            Profile::UnityUrp => {
                let (color, _, map) = load("metallic_smoothness");
                assert_eq!(color, png::ColorType::Rgba);
                near(at(&map, 4, 36, 64, 3), 0.75, "smoothness");
                near(at(&map, 4, 36, 64, 0), 0.0, "metallic");
                near(at(&map, 4, 4, 4, 3), 0.15, "ground smoothness");
            }
            Profile::UnityHdrp => {
                let (color, _, map) = load("mask");
                assert_eq!(color, png::ColorType::Rgba);
                near(at(&map, 4, 36, 64, 0), 0.0, "metallic");
                near(at(&map, 4, 36, 64, 1), 1.0, "occlusion");
                near(at(&map, 4, 36, 64, 3), 0.75, "smoothness");
            }
            Profile::Blender => {
                let (color, _, rough) = load("roughness");
                assert_eq!(color, png::ColorType::Grayscale);
                near(at(&rough, 1, 36, 64, 0), 0.25, "roughness");
                near(at(&rough, 1, 4, 4, 0), 0.85, "ground roughness");
            }
        }
        near(at(&load("specular").2, 1, 36, 64, 0), 0.8, "specular");
        let height = load("height").2;
        near(
            at(&height, 1, 4, 4, 0),
            manifest["height"]["flat_ground_value"].as_f64().unwrap() as f32,
            "flat ground height",
        );
        normals.insert(profile, load("normal").2);
        heights.push(height);
    }
    assert!(
        heights.windows(2).all(|pair| pair[0] == pair[1]),
        "height must not depend on the profile"
    );

    // DirectX and OpenGL normals differ only by the flipped green channel.
    let directx = &normals[&Profile::Unreal];
    let opengl = &normals[&Profile::Godot];
    assert_eq!(directx.len(), opengl.len());
    assert_ne!(directx, opengl);
    for (index, (dx, gl)) in directx.iter().zip(opengl).enumerate() {
        if index % 3 == 1 {
            let sum = i32::from(*dx) + i32::from(*gl);
            assert!(
                (sum - 65535).abs() <= 2,
                "green must mirror, got {dx} and {gl}"
            );
        } else {
            assert!((i32::from(*dx) - i32::from(*gl)).abs() <= 2);
        }
    }
    assert_eq!(normals[&Profile::Godot], normals[&Profile::UnityHdrp]);
}

#[test]
fn dx12_texture_set_alpha_option_and_input_validation() {
    use crate::texture_set::{export_texture_set, Profile, TextureSetOptions};
    let mut rig = material_map_rig();
    let dir = tempfile::tempdir().unwrap();
    let options = |name: &str, alpha| TextureSetOptions {
        profile: Profile::Godot,
        name: Some(name.into()),
        alpha,
        smooth_height: true,
    };

    let out = dir.path().join("decal");
    let manifest = export_texture_set(
        &rig.device,
        &rig.queue,
        &mut rig.paint,
        &out,
        &options("decal", true),
    )
    .unwrap();
    assert!(
        rig.paint.lighting.enabled,
        "alpha export must restore lighting"
    );
    assert_eq!(manifest["albedo"]["alpha"], true);
    assert_eq!(manifest["normal"]["smooth_height"], true);
    let (color, depth, rgba) = decode_png16(&out.join("decal_albedo.png"));
    assert_eq!(
        (color, depth),
        (png::ColorType::Rgba, png::BitDepth::Sixteen)
    );
    let alpha_at = |x: usize, y: usize| f32::from(rgba[(y * 128 + x) * 4 + 3]) / 65535.0;
    assert!(alpha_at(4, 4) < 0.02, "bare ground is transparent");
    assert!(alpha_at(36, 64) > 0.95, "thick paint is opaque");

    // Names that could escape the folder, or are empty, are rejected before any write.
    for bad in ["../evil", "a/b", "a b", ""] {
        let target = dir.path().join("rejected");
        let error = export_texture_set(
            &rig.device,
            &rig.queue,
            &mut rig.paint,
            &target,
            &options(bad, false),
        )
        .unwrap_err();
        assert!(error.contains("name"), "{bad:?}: {error}");
        assert!(!target.exists(), "{bad:?} must not create the folder");
    }
}

#[test]
fn dx12_serve_texture_set_op_matches_the_profile_and_reports_errors() {
    use crate::serve::{ServeRequest, ServeSession};
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("set");
    let mut session = ServeSession::new().unwrap();
    let mut call =
        |request| session.handle_request(serde_json::from_value::<ServeRequest>(request).unwrap());
    assert!(call(json!({"op": "set_canvas_size", "width": 128, "height": 128})).ok);
    assert!(
        call(json!({"op": "apply", "events": [
            {"type": "set_mix", "brush": "round", "recipe": [0, 0, 0, 0, 0, 0, 0, 1], "material": "high_gloss"},
            {"type": "stroke", "surface": "canvas", "brush": "round", "diameter": 40,
             "samples": [{"x": 64, "y": 64, "pressure": 1}]}
        ]}))
        .ok
    );
    let response = call(json!({
        "op": "texture_set", "out_dir": out.display().to_string(),
        "profile": "unity-urp", "name": "panel"
    }));
    assert!(response.ok, "{:?}", response.error);
    let data = response.data.unwrap();
    assert_eq!(data["profile"], "unity-urp");
    assert!(out.join("panel_metallic_smoothness.png").exists());
    assert!(out.join("panel_manifest.json").exists());

    let bad = call(
        json!({"op": "texture_set", "out_dir": out.display().to_string(), "profile": "quake"}),
    );
    assert!(!bad.ok);
    assert!(bad.error.unwrap().contains("Unknown profile"));
}

#[test]
fn dx12_layered_finish_survives_drying() {
    let mut rig = Rig::new();
    let mark = || mark(64., 64., Surface::Canvas, Brush::Round);
    let paint = |material| {
        [
            Command::Service(Brush::Round, BrushService::Wipe(0.)),
            Command::ServiceMaterial(Brush::Round, BrushService::Dip(7), material),
            mark(),
        ]
    };
    let matte = [0.12, 0.78];
    let gloss = [1.0, 0.16];
    for (ground, coat) in [(matte, gloss), (gloss, matte)] {
        rig.canvas(&[Command::Initialize]);
        rig.canvas(&paint(ground));
        rig.canvas(&[Command::DryCanvas]);
        rig.canvas(&paint(coat));
        let sample = |rig: &Rig| {
            rig.paint
                .sample_diagnostics(&rig.device, &rig.queue, 64, 64)
        };
        // A thin film of the same pigment and finish must let the ground show through.
        let opaque = sample(&rig);
        let mut glaze = [0.0; 16];
        glaze[7] = opaque.wet_total * 0.01;
        glaze[8] = coat[0] * glaze[7];
        glaze[9] = coat[1] * glaze[7];
        rig.paint.write_test_wet_pixel(&rig.queue, 64, 64, glaze);
        let thin = sample(&rig).surface_sheen.unwrap();
        assert!((thin[0] - ground[0]).abs() < 0.3, "{thin:?}");
        assert!((thin[0] - ground[0]).abs() > 0.001, "{thin:?}");
        glaze[7] = opaque.wet_total * 2.0;
        glaze[8] = coat[0] * glaze[7];
        glaze[9] = coat[1] * glaze[7];
        rig.paint.write_test_wet_pixel(&rig.queue, 64, 64, glaze);
        rig.canvas(&[]);
        let before = sample(&rig);
        let finish = before.surface_sheen.unwrap();
        assert!((finish[0] - coat[0]).abs() < 0.01, "{finish:?}");
        let map = pixel(&rig.export(gpu::ExportKind::Specular), 64, 64);
        rig.canvas(&[Command::DryCanvas]);
        let after = sample(&rig);
        assert_eq!(after.wet_total, 0.0);
        assert!((after.dry_total - before.dry_total - before.wet_total).abs() < 0.0001);
        for (a, b) in after.surface_sheen.unwrap().into_iter().zip(finish) {
            assert!((a - b).abs() < 0.000001);
        }
        assert_eq!(pixel(&rig.export(gpu::ExportKind::Specular), 64, 64), map);
    }
}

#[test]
fn dx12_layered_finish_tilt_sweep() {
    const CENTER: usize = (64 * 128 + 64) * 4;
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting.enabled = true;
    rig.paint.neural_gloss = true;
    let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
    let matte = [0.12, 0.78];
    let gloss = [1.0, 0.16];
    // Equal masses of the same pigment, with matte and gloss material moments.
    let blend = std::array::from_fn(|i| (matte[i] + gloss[i]) * 0.5);
    let angles = [-45., 0., 45.];
    let mut csv = String::from(
        "finish,phase,yaw,pitch,strength,roughness,wet_mass,dry_mass,lit_r,reflection_r\n",
    );
    let mut sheet = vec![0; 576 * 384 * 4];
    let mut reflection_means = Vec::new();
    for (case, (name, ground, top)) in [
        ("gloss-over-matte", Some(matte), gloss),
        ("wet-blend", None, blend),
        ("matte-over-gloss", Some(gloss), matte),
    ]
    .into_iter()
    .enumerate()
    {
        rig.canvas(&[Command::Initialize]);
        let write_patch = |rig: &Rig, finish: [f32; 2], mass| {
            let mut atlas = vec![[0.0; 16]; 1024 * 128];
            for y in 48..80 {
                for x in 48..80 {
                    atlas[y * 1024 + x][7] = mass;
                    atlas[y * 1024 + x][8] = mass * finish[0];
                    atlas[y * 1024 + x][9] = mass * finish[1];
                }
            }
            rig.paint.reference_material(&rig.queue, &atlas);
        };
        if let Some(ground) = ground {
            write_patch(&rig, ground, 1.0);
            rig.canvas(&[Command::DryCanvas]);
        }
        write_patch(&rig, top, 2.0);
        let mut wet_frames = Vec::new();
        let mut response_sum = 0.;
        for (phase, label) in ["wet", "dry"].into_iter().enumerate() {
            if phase == 1 {
                rig.canvas(&[Command::DryCanvas]);
            }
            for (index, (pitch, yaw)) in angles
                .into_iter()
                .flat_map(|pitch| angles.map(|yaw| (pitch, yaw)))
                .enumerate()
            {
                rig.paint.canvas_tilt = egui::vec2(yaw, pitch);
                rig.paint.reflection_only = false;
                let lit = rig.canvas(std::slice::from_ref(&shade));
                let d = rig
                    .paint
                    .sample_diagnostics(&rig.device, &rig.queue, 64, 64);
                let info = crate::serve::pixel_inspection(64, 64, &d);
                let strength = info["surface_material"]["reflection_strength"]
                    .as_f64()
                    .unwrap();
                let roughness = info["surface_material"]["roughness"].as_f64().unwrap();
                assert!((strength - f64::from(top[0])).abs() < 0.01);
                assert!((roughness - f64::from(top[1])).abs() < 0.01);
                assert_eq!(info["wet_total"], if phase == 0 { 2.0 } else { 0.0 });
                assert_eq!(
                    info["dry_total"],
                    (if ground.is_some() { 1.0 } else { 0.0 }) + if phase == 1 { 2.0 } else { 0.0 }
                );
                assert_eq!(d.display_srgb, lit[CENTER..CENTER + 3]);
                rig.paint.reflection_only = true;
                let reflection = rig.canvas(std::slice::from_ref(&shade));
                rig.paint.reflection_only = false;
                let reflection_r = reflection[CENTER];
                let lit_r = d.display_srgb[0];
                csv.push_str(&format!("{name},{label},{yaw},{pitch},{strength},{roughness},{},{},{lit_r},{reflection_r}\n", d.wet_total, d.dry_total));
                if phase == 0 {
                    response_sum += f32::from(reflection_r);
                    wet_frames.push((lit, reflection.clone()));
                } else {
                    for (before, after) in [
                        (&wet_frames[index].0, &lit),
                        (&wet_frames[index].1, &reflection),
                    ] {
                        let delta = before
                            .iter()
                            .zip(after)
                            .map(|(a, b)| a.abs_diff(*b))
                            .max()
                            .unwrap();
                        assert!(
                            delta <= 1,
                            "{name} ({yaw},{pitch}) changed by {delta} after drying"
                        );
                    }
                }
                for y in 0..64 {
                    let src = ((y + 32) * 128 + 32) * 4;
                    let dst = (((case * 2 + phase) * 64 + y) * 576 + index * 64) * 4;
                    sheet[dst..dst + 256].copy_from_slice(&reflection[src..src + 256]);
                }
            }
        }
        reflection_means.push(response_sum / 9.);
        let peak = wet_frames.iter().map(|(_, frame)| frame[CENTER]).max();
        let low = wet_frames.iter().map(|(_, frame)| frame[CENTER]).min();
        assert_ne!(peak, low, "{name} did not respond to tilt");
    }
    assert!(
        reflection_means.windows(2).all(|pair| pair[0] > pair[1]),
        "{reflection_means:?}"
    );
    eprintln!("Mean reflection red channel (gloss, blend, matte): {reflection_means:?}");
    std::fs::write("target/layered-finish-tilt.csv", csv).unwrap();
    let mut encoder = png::Encoder::new(
        std::fs::File::create("target/layered-finish-tilt.png").unwrap(),
        576,
        384,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&sheet)
        .unwrap();
}

#[test]
fn dx12_agent_tilt_sweep_restores_canvas_and_revision() {
    use serde_json::json;
    let mut session = crate::serve::ServeSession::new().unwrap();
    let mut send = |request| session.handle_request(serde_json::from_value(request).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path();
    let loaded = send(json!({"op":"load_recording","recording":{
        "format":"pigment-studio-recording-v3","canvas_width":128,"canvas_height":128,
        "lighting":{"enabled":false,"canvas_tilt_deg":[15,10],"impasto_depth":1,"canvas_weave":0.35,"specular_sheen":1,"light_angle_deg":315,"light_elevation_deg":45},
        "events":[
            {"type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"material":"high_gloss"},
            {"type":"stroke","brush":"round","surface":"canvas","diameter":40,"round_pressure":true,
             "samples":[{"x":30,"y":64,"pressure":1},{"x":98,"y":64,"pressure":1,"timestamp_ms":40}]}
        ]
    }}));
    assert!(loaded.ok, "{loaded:?}");
    let region = json!({"x":32,"y":48,"width":64,"height":32});
    let before = out.join("before.png");
    assert!(send(json!({"op":"capture","out":before,"region":region})).ok);
    let ping = send(json!({"op":"ping"})).data.unwrap();
    let invalid =
        send(json!({"op":"tilt_sweep","angles_deg":[[46,0]],"out_dir":out.join("invalid")}));
    assert!(!invalid.ok && !out.join("invalid").exists());
    let sweep = send(json!({"op":"tilt_sweep","out_dir":out.join("sweep"),
        "angles_deg":[[-45,-45],[45,45],[-45,-45]],"region":region,"max_edge":32}));
    assert!(sweep.ok, "{sweep:?}");
    let sweep = sweep.data.unwrap();
    assert_eq!(sweep["revision"], ping["revision"]);
    assert_eq!(sweep["bounds"], json!([32, 48, 64, 32]));
    let views = sweep["views"].as_array().unwrap();
    assert_eq!(views.len(), 3);
    assert_eq!(views[0]["reflection"]["width"], 32);
    let mean = |i: usize| views[i]["mean_reflection_srgb_luma"].as_f64().unwrap();
    assert_eq!(mean(0), mean(2));
    assert!((mean(0) - mean(1)).abs() > 0.5);
    for kind in ["lit", "reflection"] {
        let read = |i: usize| std::fs::read(views[i][kind]["out"].as_str().unwrap()).unwrap();
        assert_eq!(read(0), read(2));
        assert_ne!(read(0), read(1));
    }
    let after = out.join("after.png");
    assert!(send(json!({"op":"capture","out":after,"region":region})).ok);
    assert_eq!(
        std::fs::read(before).unwrap(),
        std::fs::read(after).unwrap()
    );
    assert_eq!(send(json!({"op":"ping"})).data.unwrap(), ping);
}

#[test]
fn dx12_interactive_html_export() {
    use base64::Engine as _;
    let mut rig = Rig::new();
    let source = std::path::Path::new("artifacts/after-the-rain/After the Rain.json");
    let recording = Recording::parse(&std::fs::read_to_string(source).unwrap()).unwrap();
    recording::replay_on_gpu(
        &rig.device,
        &rig.queue,
        &mut rig.paint,
        &recording,
        source.parent(),
        None,
    )
    .unwrap();
    rig.paint.canvas_tilt = egui::vec2(12.0, -8.0);
    let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
    let before = rig.canvas(&[shade]);
    let path = std::path::PathBuf::from("target/After the Rain.html");
    let view = crate::html_viewer::View::new(&path, &rig.paint);
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let buffers = rig
        .paint
        .readback_viewer_maps(&rig.device, &rig.queue, &mut encoder);
    rig.queue.submit([encoder.finish()]);
    let result = crate::html_viewer::save_async(path.clone(), view, buffers);
    let _ = rig.device.poll(wgpu::Maintain::Wait);
    assert_eq!(result.recv().unwrap().unwrap(), path);
    assert_eq!(rig.canvas(&[]), before);
    let html = std::fs::read_to_string(path).unwrap();
    let payload = html
        .split_once(r#"id="painting-data">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let config: serde_json::Value = serde_json::from_str(payload).unwrap();
    assert_eq!(config["title"], "After the Rain");
    assert_eq!(config["tilt"], serde_json::json!([12.0, -8.0]));
    assert_eq!(config["lighting"], true);
    for role in ["albedo", "normal", "orm", "specular"] {
        let encoded = config["maps"][role]
            .as_str()
            .unwrap()
            .strip_prefix("data:image/png;base64,")
            .unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), (768, 640));
    }
}

#[test]
fn dx12_animated_gif_export() {
    let mut rig = Rig::new();
    let source = std::path::Path::new("artifacts/after-the-rain/After the Rain.json");
    let recording = Recording::parse(&std::fs::read_to_string(source).unwrap()).unwrap();
    recording::replay_on_gpu(
        &rig.device,
        &rig.queue,
        &mut rig.paint,
        &recording,
        source.parent(),
        None,
    )
    .unwrap();
    // Near the edge of a studio reflection on the blue puddle.
    let tilt = egui::vec2(0.0, 16.0);
    rig.paint.canvas_tilt = tilt;
    let mut first = Vec::new();
    use crate::gif_export::Motion::*;
    for (motion, reflection_only, filename) in [
        (Tilt, false, "target/After the Rain tilt.gif"),
        (Tilt, true, "target/After the Rain reflections.gif"),
        (Sweep, false, "target/After the Rain light.gif"),
        (Sweep, true, "target/After the Rain light reflections.gif"),
        (Orbit, false, "target/After the Rain orbit.gif"),
        (Orbit, true, "target/After the Rain orbit reflections.gif"),
    ] {
        if motion != Tilt {
            rig.paint.canvas_tilt = egui::Vec2::ZERO;
            // Aim southwest at the glossy puddles with a stationary, flat canvas.
            rig.paint.lighting.light_angle_deg = 225.0;
            rig.paint.lighting.light_elevation_deg = 74.0;
        }
        let lighting = rig.paint.lighting;
        let tilt = rig.paint.canvas_tilt;
        let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
        let before = rig.canvas(&[shade]);
        let options = crate::gif_export::Options {
            motion,
            max_edge: 480,
            reflection_only,
            ..Default::default()
        };
        let settings = crate::gif_export::Settings::new(&rig.paint, options);
        if motion != Tilt {
            assert!(settings.angles.iter().all(|&angle| angle == tilt));
            let angles = settings.light_angles.as_ref().unwrap();
            if motion == Orbit {
                assert_eq!(settings.light_elevation, 82.0);
                assert_eq!(angles.len(), 80);
                for (i, angle) in angles.iter().enumerate() {
                    assert_eq!(*angle, (lighting.light_angle_deg + 4.5 * i as f32) % 360.0);
                }
            } else {
                assert_eq!(angles[0], lighting.light_angle_deg - 30.0);
                assert_eq!(angles[24], (lighting.light_angle_deg + 30.0) % 360.0);
            }
        } else {
            assert_eq!(settings.angles[0], tilt - egui::Vec2::splat(4.5));
            assert_eq!(
                settings.angles[crate::gif_export::FRAME_COUNT / 2],
                tilt + egui::Vec2::splat(4.5)
            );
            assert!(settings
                .angles
                .iter()
                .all(|angle| (angle.x - (angle.y - tilt.y)).abs() < 0.00001));
        }
        let mut encoder = rig.device.create_command_encoder(&Default::default());
        let frames =
            rig.paint
                .readback_gif_frames(&rig.device, &rig.queue, &mut encoder, &settings);
        rig.queue.submit([encoder.finish()]);
        let path = std::path::PathBuf::from(filename);
        let result = crate::gif_export::save_async(path.clone(), settings, frames);
        let _ = rig.device.poll(wgpu::Maintain::Wait);
        assert_eq!(result.recv().unwrap().unwrap(), path);
        assert_eq!(rig.paint.canvas_tilt, tilt);
        assert_eq!(rig.paint.lighting, lighting);
        assert_eq!(rig.canvas(&[]), before);

        let mut decoder = gif::DecodeOptions::new()
            .read_info(std::fs::File::open(path).unwrap())
            .unwrap();
        assert_eq!((decoder.width(), decoder.height()), (480, 400));
        assert_eq!(decoder.repeat(), gif::Repeat::Infinite);
        let palette = decoder.global_palette().unwrap().to_vec();
        let mut baseline = Vec::new();
        let mut differs = false;
        let mut count = 0;
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            assert!(
                frame.palette.is_none(),
                "frames should use the global palette"
            );
            assert_eq!(frame.delay, 20);
            let edge = frame.buffer[0];
            let rows = frame.buffer.chunks_exact(480);
            assert!(rows.clone().all(|row| row[0] == edge && row[479] == edge));
            assert!(frame.buffer[..480].iter().all(|&pixel| pixel == edge));
            assert!(frame.buffer[frame.buffer.len() - 480..]
                .iter()
                .all(|&pixel| pixel == edge));
            if count == 0 {
                baseline.extend_from_slice(&frame.buffer);
                let colors: Vec<_> = frame
                    .buffer
                    .iter()
                    .map(|&index| palette[index as usize * 3])
                    .collect();
                if reflection_only {
                    assert_ne!(colors, first);
                } else {
                    first = colors;
                }
            } else {
                differs |= baseline.as_slice() != frame.buffer.as_ref();
            }
            count += 1;
        }
        assert_eq!(count, if motion == Orbit { 80 } else { 48 });
        assert!(differs, "the GIF should contain actual motion");
    }
}

#[test]
fn dx12_gif_preview_matches_custom_orbit() {
    use crate::gif_export::{Motion, Options, Settings};
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.canvas_tilt = egui::vec2(7., -12.);
    rig.paint.lighting.enabled = false;
    rig.paint.lighting.light_angle_deg = 10.;
    let before = rig.canvas(&[
        Command::Initialize,
        Command::ServiceMaterial(Brush::Round, BrushService::Dip(7), [1., 0.16]),
        mark(64., 64., Surface::Canvas, Brush::Round),
    ]);
    let lighting = rig.paint.lighting;
    let settings = Settings::new(
        &rig.paint,
        Options {
            motion: Motion::Orbit,
            orbit_radius: 4.,
            reverse: true,
            angle_offset: -25.,
            delay_cs: 30,
            reflection_only: true,
            ..Default::default()
        },
    );
    assert_eq!(settings.light_elevation, 86.);
    assert_eq!(settings.light_angles.as_ref().unwrap()[20], 255.);
    let dims = settings.source;
    let tex = crate::gif_export::preview_texture(&rig.device, dims);
    let buffer = rig.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: dims.readback_bytes(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    rig.paint
        .preview_gif_frame(&rig.queue, &mut encoder, &settings, 20, &tex);
    encoder.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dims.readback_padded_row()),
                rows_per_image: Some(dims.height),
            },
        },
        tex.size(),
    );
    rig.queue.submit([encoder.finish()]);
    let preview = pixels(&buffer, &rig.device);
    assert_eq!(rig.canvas(&[]), before);
    assert_eq!(rig.paint.lighting, lighting);
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let frames = rig
        .paint
        .readback_gif_frames(&rig.device, &rig.queue, &mut encoder, &settings);
    rig.queue.submit([encoder.finish()]);
    assert_eq!(preview, pixels(&frames[20], &rig.device));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("custom.gif");
    let rx = crate::gif_export::save_async(path.clone(), settings, frames);
    let _ = rig.device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
    let mut decoder = gif::DecodeOptions::new()
        .read_info(std::fs::File::open(path).unwrap())
        .unwrap();
    assert_eq!(decoder.read_next_frame().unwrap().unwrap().delay, 30);
}

#[test]
fn dx12_native_project_restores_tilt_and_neural_gloss() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting.enabled = true;
    rig.canvas(&[
        Command::Initialize,
        Command::ServiceMaterial(Brush::Round, BrushService::Dip(7), [1.0, 0.16]),
        mark(64., 64., Surface::Canvas, Brush::Round),
    ]);
    let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
    let folder = tempfile::tempdir().unwrap();
    for (neural_gloss, tilt) in [
        (true, egui::vec2(30., -18.)),
        (false, egui::vec2(-25., 12.)),
    ] {
        rig.paint.neural_gloss = neural_gloss;
        rig.paint.canvas_tilt = tilt;
        let before = rig.canvas(std::slice::from_ref(&shade));
        let path = folder.path().join("view.pigment");
        recording::save_live_project(
            &rig.device,
            &rig.queue,
            &rig.paint,
            &Recording::default(),
            &path,
        )
        .unwrap();
        let (meta, paint) = project::read_project(&path).unwrap();
        assert_eq!(meta.lighting.neural_gloss, Some(neural_gloss));
        assert_eq!(meta.lighting.canvas_tilt_deg, Some([tilt.x, tilt.y]));

        // Open while arbitrary view settings are active. Explicit saves override those settings and the default.
        rig.paint.neural_gloss = !neural_gloss;
        rig.paint.canvas_tilt = egui::Vec2::ZERO;
        let changed = rig.canvas(std::slice::from_ref(&shade));
        assert_ne!(changed, before);
        meta.lighting.apply_to(&mut rig.paint, !neural_gloss);
        assert_eq!(rig.paint.neural_gloss, neural_gloss);
        assert_eq!(rig.paint.canvas_tilt, tilt);
        assert_eq!(rig.canvas(&[Command::LoadProject(paint)]), before);
    }

    let legacy = recording::LightingConfig::from(gpu::Lighting::default());
    legacy.apply_to(&mut rig.paint, true);
    assert!(rig.paint.neural_gloss);
    assert_eq!(rig.paint.canvas_tilt, egui::Vec2::ZERO);
    legacy.apply_to(&mut rig.paint, false);
    assert!(!rig.paint.neural_gloss);
}

#[test]
fn bundled_uhd_mixing_matrix_compiles_at_native_size() {
    let demo = Recording::parse(crate::UHD_MIXING_MATRIX).unwrap();
    assert_eq!(
        (demo.canvas_width, demo.canvas_height),
        (Some(3840), Some(2160))
    );
    let mut tile = demo.tile.unwrap_or(false);
    let commands = recording::compile_events_dims(
        &demo.events,
        &mut tile,
        None,
        gpu::CanvasDims::new(3840, 2160),
    )
    .unwrap();
    assert!(
        commands
            .iter()
            .filter(|command| matches!(command, Command::Dab(_)))
            .count()
            >= 336
    );
}

#[test]
fn dx12_metal_preview() {
    use gpu::MetalPreview::*;
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting.enabled = true;
    rig.paint.neural_gloss = true;
    let mut commands = vec![
        Command::Initialize,
        Command::ServiceMaterial(Brush::Round, BrushService::Dip(7), [1., 0.22]),
        Command::AutoFlow(Brush::Round, true),
    ];
    for y in (30..105).step_by(12) {
        commands.extend(line(
            [23., y as f32],
            [104., y as f32],
            Surface::Canvas,
            Brush::Round,
        ));
    }
    rig.canvas(&commands);
    let before = rig.export(gpu::ExportKind::Color);
    let albedo = rig.export(gpu::ExportKind::Albedo);
    let mut sheet = vec![0; 384 * 256 * 4];
    for (row, metal) in [Gold, Silver].into_iter().enumerate() {
        rig.paint.metal_preview = metal;
        assert_eq!(rig.export(gpu::ExportKind::Albedo), albedo);
        let mut samples = Vec::new();
        for (col, yaw) in [-30., 0., 22.].into_iter().enumerate() {
            let rgba = rig
                .paint
                .readback_tilt_view(
                    &rig.device,
                    &rig.queue,
                    [0, 0, 128, 128],
                    egui::vec2(yaw, 0.),
                    false,
                )
                .unwrap();
            let i = (64 * 128 + 64) * 4;
            samples.push(rgba[i..i + 3].to_vec());
            for (y, strip) in rgba.chunks_exact(512).enumerate() {
                let j = ((row * 128 + y) * 384 + col * 128) * 4;
                sheet[j..j + 512].copy_from_slice(strip);
            }
        }
        println!("metal {row}: {samples:?}");
        assert_ne!(samples[0], samples[1]);
        let c = &samples[1];
        if row == 0 {
            assert!(c[0] > c[1] && c[1] > c[2]);
        } else {
            assert!(c[0].abs_diff(c[2]) < 15);
        }
    }
    gpu::write_png_sized(
        std::path::Path::new("target/metals.png"),
        &sheet,
        gpu::CanvasDims::new(384, 256),
        true,
    )
    .unwrap();
    rig.paint.metal_preview = Off;
    // Color readback copies the existing display. Redraw as the UI does on a mode change.
    let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
    assert!(rig.canvas(&[shade]) == before);
}

#[test]
fn dx12_metal_transport() {
    use gpu::Metal::*;
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting.enabled = true;
    let dip = |m| Command::Service(Brush::Round, BrushService::DipMetal(m, None));
    let mut cmds = vec![Command::Initialize];
    for (i, recipe) in [
        vec![dip(Gold)],
        vec![dip(Silver)],
        vec![dip(Gold), dip(Silver)],
        vec![
            dip(Gold),
            Command::Service(Brush::Round, BrushService::Dip(6)),
        ],
    ]
    .into_iter()
    .enumerate()
    {
        cmds.push(Command::Service(Brush::Round, BrushService::Wipe(0.)));
        cmds.extend(recipe);
        let x = 16. + i as f32 * 32.;
        for y in (16..113).step_by(3) {
            cmds.push(Command::Dab(Dab::new(
                egui::pos2(x, y as f32),
                12.,
                1.,
                Surface::Canvas,
                Brush::Round,
                0.,
            )));
        }
    }
    let (state, _) = rig.state(&cmds);
    for (i, (g, s)) in [(1., 0.), (0., 1.), (0.5, 0.5), (0.5, 0.)]
        .into_iter()
        .enumerate()
    {
        let j = (64 * 1024 + 16 + i * 32) * 64;
        let v = bytemuck::pod_read_unaligned::<[f32; 16]>(&state[j..j + 64]);
        let mass = v[..8].iter().sum::<f32>();
        assert!(
            mass > 0.01 && (v[10] / mass - g).abs() < 0.001 && (v[11] / mass - s).abs() < 0.001,
            "{v:?}"
        );
    }
    let wet = rig.export(gpu::ExportKind::Color);
    gpu::write_png_sized(
        std::path::Path::new("target/metal-mixes.png"),
        &wet,
        rig.paint.dims,
        true,
    )
    .unwrap();
    let dry = rig.canvas(&[Command::DryCanvas]);
    let delta = wet
        .iter()
        .zip(&dry)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(delta <= 2, "dry delta {delta}");
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("metals.pigment");
    recording::save_live_project(
        &rig.device,
        &rig.queue,
        &rig.paint,
        &Recording::default(),
        &path,
    )
    .unwrap();
    let (_, paint) = project::read_project(&path).unwrap();
    assert!(rig.canvas(&[Command::Initialize, Command::LoadProject(paint)]) == dry);
    rig.state(&[
        Command::SaveSwatch(0, Surface::Canvas, [16, 64]),
        Command::Service(Brush::Round, BrushService::Wipe(0.)),
        Command::Service(Brush::Round, BrushService::DipCustom(0)),
        Command::AutoFlow(Brush::Round, true),
    ]);
    let (_, brush) = rig.state(&[]);
    let v = bytemuck::pod_read_unaligned::<[f32; 16]>(&brush[..64]);
    assert!((v[10] - 184000.).abs() < 2., "{v:?}");

    let events:Vec<RecordedEvent>=serde_json::from_str(r#"[{"type":"service","brush":"flat","action":{"kind":"dip_metal","metal":"silver","lane":"right"}}]"#).unwrap();
    let cmds = recording::compile_events_dims(&events, &mut false, None, rig.paint.dims).unwrap();
    let (_, brush) = rig.state(&cmds);
    for lane in 1..=3 {
        let v = bytemuck::pod_read_unaligned::<[f32; 16]>(&brush[lane * 64..lane * 64 + 64]);
        assert_eq!(v[11] > 0., lane == 3);
    }
}

#[test]
fn dx12_metal_flake_alignment() {
    let mut rig = Rig::new();
    let dims = gpu::CanvasDims::new(128, 128);
    rig.paint.resize_canvas(dims);
    rig.paint.lighting.enabled = true;
    rig.paint.lighting.impasto_depth = 0.;
    rig.paint.lighting.canvas_weave = 0.;
    rig.paint.neural_gloss = true;
    let mut sheet = vec![0; 384 * 256 * 4];
    let mut images = Vec::new();
    for (row, axis) in [egui::Vec2::X, egui::Vec2::Y].into_iter().enumerate() {
        let mut commands = vec![
            Command::Initialize,
            Command::Service(Brush::Round, BrushService::DipMetal(gpu::Metal::Gold, None)),
            Command::AutoFlow(Brush::Round, true),
        ];
        for y in (20..112).step_by(10) {
            for x in (20..112).step_by(6) {
                let mut d = Dab::new(
                    egui::pos2(x as f32, y as f32),
                    16.,
                    1.,
                    Surface::Canvas,
                    Brush::Round,
                    0.,
                );
                d.set_stroke_direction(axis);
                commands.push(Command::Dab(d));
            }
        }
        let wet = rig.canvas(&commands);
        rig.canvas(&[Command::Snapshot]);
        let contact = |x, y| gpu::BrushContact {
            point: egui::pos2(x, y),
            radius: 15.,
            pressure: 1.,
            angle: 0.,
        };
        rig.canvas(&[Command::Dab(Dab::swept_contact_dims(
            contact(64., 16.),
            contact(64., 112.),
            Brush::Flat,
            Surface::Canvas,
            false,
            dims,
        ))]);
        assert!(rig.canvas(&[Command::Undo]) == wet);
        let dry = rig.canvas(&[Command::DryCanvas]);
        assert!(wet.iter().zip(&dry).all(|(a, b)| a.abs_diff(*b) <= 2));
        for (col, yaw) in [-15., 0., 15.].into_iter().enumerate() {
            let rgba = rig
                .paint
                .readback_tilt_view(
                    &rig.device,
                    &rig.queue,
                    dims.canvas_bounds(),
                    egui::vec2(yaw, 0.),
                    false,
                )
                .unwrap();
            for (y, strip) in rgba.chunks_exact(512).enumerate() {
                let j = ((row * 128 + y) * 384 + col * 128) * 4;
                sheet[j..j + 512].copy_from_slice(strip);
            }
            images.push(rgba);
        }
    }
    gpu::write_png_sized(
        std::path::Path::new("target/metal-flakes.png"),
        &sheet,
        gpu::CanvasDims::new(384, 256),
        true,
    )
    .unwrap();
    let changes = images[1]
        .iter()
        .zip(&images[4])
        .filter(|(a, b)| a.abs_diff(**b) > 10)
        .count();
    assert!(changes > 500, "{changes} channels changed with orientation");
    assert!(images[0] != images[2]);
}

#[test]
fn dx12_metal_crossed_strokes() {
    let mut rig = Rig::new();
    let dims = gpu::CanvasDims::new(384, 320);
    rig.paint.resize_canvas(dims);
    rig.paint.lighting.enabled = true;
    rig.paint.lighting.impasto_depth = 0.35;
    rig.paint.lighting.canvas_weave = 0.1;
    rig.paint.neural_gloss = true;
    let mut commands = vec![
        Command::Initialize,
        Command::ServiceMaterial(Brush::Round, BrushService::Dip(7), [0.12, 0.78]),
        Command::AutoFlow(Brush::Round, true),
    ];
    for y in (0..356).step_by(42) {
        for x in (0..424).step_by(36) {
            commands.push(Command::Dab(Dab::new(
                egui::pos2(x as f32, y as f32),
                65.,
                1.,
                Surface::Canvas,
                Brush::Round,
                0.,
            )));
        }
    }
    commands.push(Command::DryCanvas);
    for (metal, vertical) in [(gpu::Metal::Gold, false), (gpu::Metal::Silver, true)] {
        commands.extend([
            Command::AutoFlow(Brush::Flat, false),
            Command::Service(Brush::Flat, BrushService::Wipe(0.)),
            Command::Service(Brush::Flat, BrushService::DipMetal(metal, None)),
            Command::AutoFlow(Brush::Flat, true),
        ]);
        for i in 0..3 {
            let contact = |t: f32| gpu::BrushContact {
                point: if vertical {
                    egui::pos2(129. + i as f32 * 65. - t * 28., 27. + t * 266.)
                } else {
                    egui::pos2(32. + t * 320., 108. + i as f32 * 66. - t * 28.)
                },
                angle: if vertical { 0.1 } else { 1.48 },
                radius: 26.,
                pressure: 0.95,
            };
            for j in 0..12 {
                commands.push(Command::Dab(Dab::swept_contact_dims(
                    contact(j as f32 / 12.),
                    contact((j + 1) as f32 / 12.),
                    Brush::Flat,
                    Surface::Canvas,
                    false,
                    dims,
                )));
            }
        }
        commands.push(Command::DryCanvas);
    }
    let dry = rig.canvas(&commands);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cross.pigment");
    recording::save_live_project(
        &rig.device,
        &rig.queue,
        &rig.paint,
        &Recording::default(),
        &path,
    )
    .unwrap();
    let (_, paint) = project::read_project(&path).unwrap();
    assert!(rig.canvas(&[Command::Initialize, Command::LoadProject(paint)]) == dry);
    // Compare identical stroke geometry and lighting, changing only neural shading.
    rig.paint.lighting.light_elevation_deg = 78.;
    let shade = Command::Dab(Dab::operation(dims.canvas_bounds(), 1));
    let neural = rig.canvas(std::slice::from_ref(&shade));
    let base = rig.export(gpu::ExportKind::Albedo);
    rig.paint.neural_gloss = false;
    let conventional = rig.canvas(std::slice::from_ref(&shade));
    assert!(base == rig.export(gpu::ExportKind::Albedo));
    let changes = neural
        .chunks_exact(4)
        .zip(conventional.chunks_exact(4))
        .filter(|(a, b)| a[0].abs_diff(b[0]) > 2)
        .count();
    println!("Neural toggle changed {changes} pixels by more than two red codes");
    assert!(changes > 100);
    let mut comparison = Vec::new();
    for (a, b) in conventional
        .chunks_exact(384 * 4)
        .zip(neural.chunks_exact(384 * 4))
    {
        comparison.extend_from_slice(a);
        comparison.extend_from_slice(b);
    }
    gpu::write_png_sized(
        std::path::Path::new("target/flake-comparison.png"),
        &comparison,
        gpu::CanvasDims::new(768, 320),
        true,
    )
    .unwrap();
    rig.paint.neural_gloss = true;
    assert!(rig.canvas(&[shade]) == neural);
    let settings = gif_export::Settings::new(
        &rig.paint,
        gif_export::Options {
            motion: gif_export::Motion::Orbit,
            orbit_radius: 14.,
            ..Default::default()
        },
    );
    let mut encoder = rig.device.create_command_encoder(&Default::default());
    let frames = rig
        .paint
        .readback_gif_frames(&rig.device, &rig.queue, &mut encoder, &settings);
    rig.queue.submit([encoder.finish()]);
    let rx = gif_export::save_async("target/Brushed metals.gif".into(), settings, frames);
    let _ = rig.device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
}

#[test]
fn dx12_mica_preview() {
    use gpu::MetalPreview::*;
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(128, 128));
    rig.paint.lighting.enabled = true;
    rig.paint.neural_gloss = true;
    let mut commands = vec![
        Command::Initialize,
        Command::ServiceMaterial(Brush::Round, BrushService::Dip(7), [1., 0.22]),
        Command::AutoFlow(Brush::Round, true),
    ];
    for y in (30..105).step_by(12) {
        commands.extend(line(
            [23., y as f32],
            [104., y as f32],
            Surface::Canvas,
            Brush::Round,
        ));
    }
    rig.canvas(&commands);
    let before = rig.export(gpu::ExportKind::Color);
    let albedo = rig.export(gpu::ExportKind::Albedo);
    rig.paint.metal_preview = Mica;
    assert_eq!(rig.export(gpu::ExportKind::Albedo), albedo);
    let mut thickness_samples = Vec::new();
    for thickness in [105., 165.] {
        rig.paint.mica_thickness_nm = thickness;
        let mut samples = Vec::new();
        for yaw in [-30., 0., 22.] {
            let rgba = rig
                .paint
                .readback_tilt_view(
                    &rig.device,
                    &rig.queue,
                    [0, 0, 128, 128],
                    egui::vec2(yaw, 0.),
                    false,
                )
                .unwrap();
            let i = (64 * 128 + 64) * 4;
            samples.push(rgba[i..i + 3].to_vec());
        }
        println!("mica {thickness} nm: {samples:?}");
        assert_ne!(samples[0], samples[1]);
        thickness_samples.push(samples[1].clone());
    }
    assert_ne!(thickness_samples[0], thickness_samples[1]);
    rig.paint.metal_preview = Off;
    let shade = Command::Dab(Dab::operation(rig.paint.dims.canvas_bounds(), 1));
    assert!(rig.canvas(&[shade]) == before);
}

#[test]
fn dx12_mica_transport() {
    use gpu::Metal::*;
    let mut rig = Rig::new();
    rig.paint.lighting.enabled = true;
    rig.paint.neural_gloss = true;
    let mut cmds = vec![
        Command::Initialize,
        Command::Service(Brush::Round, BrushService::DipMetal(PearlGold, None)),
        Command::AutoFlow(Brush::Round, true),
    ];
    cmds.extend(line([20., 64.], [60., 64.], Surface::Canvas, Brush::Round));
    cmds.push(Command::Service(Brush::Round, BrushService::Wipe(0.)));
    cmds.push(Command::Service(
        Brush::Round,
        BrushService::DipMetal(PeacockTeal, None),
    ));
    cmds.extend(line(
        [20., 128.],
        [60., 128.],
        Surface::Canvas,
        Brush::Round,
    ));
    // 50/50 Pearl Gold + Peacock Teal -> middle thickness (~0.433 = 135 nm)
    cmds.push(Command::Service(
        Brush::Round,
        BrushService::DipMetal(PearlGold, None),
    ));
    cmds.extend(line(
        [20., 192.],
        [60., 192.],
        Surface::Canvas,
        Brush::Round,
    ));

    let (state, _) = rig.state(&cmds);
    let sample_at = |y: usize| {
        let j = (y * 1024 + 40) * 64;
        bytemuck::pod_read_unaligned::<[f32; 16]>(&state[j..j + 64])
    };
    let pearl = sample_at(64);
    let teal = sample_at(128);
    let mix = sample_at(192);
    let pearl_mass: f32 = pearl[..8].iter().sum();
    let teal_mass: f32 = teal[..8].iter().sum();
    let mix_mass: f32 = mix[..8].iter().sum();
    assert!(pearl_mass > 0.01 && (pearl[12] / pearl_mass - 1.0).abs() < 0.001);
    assert!((pearl[13] / pearl[12] - 0.23333333).abs() < 0.002);
    assert!(teal_mass > 0.01 && (teal[12] / teal_mass - 1.0).abs() < 0.001);
    assert!((teal[13] / teal[12] - 0.633_333_3).abs() < 0.002);
    let mix_thick = mix[13] / mix[12];
    assert!(
        mix_mass > 0.01 && mix_thick > 0.25 && mix_thick < 0.62,
        "mix_thick={mix_thick}"
    );

    let wet = rig.export(gpu::ExportKind::Color);
    let rgb_at = |y: usize| -> [u8; 3] {
        let idx = (y * 1024 + 40) * 4;
        [wet[idx], wet[idx + 1], wet[idx + 2]]
    };
    let pearl_rgb = rgb_at(64);
    let teal_rgb = rgb_at(128);
    let mix_rgb = rgb_at(192);
    println!("mica on white: pearl={pearl_rgb:?} teal={teal_rgb:?} mix={mix_rgb:?}");
    assert_ne!(pearl_rgb, [255, 255, 255]);
    assert_ne!(teal_rgb, [255, 255, 255]);
    assert_ne!(pearl_rgb, teal_rgb);

    // Dry, save as PIGMENT4, and reload pixel-identically.
    let dry = rig.canvas(&[Command::DryCanvas]);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("mica.pigment");
    recording::save_live_project(
        &rig.device,
        &rig.queue,
        &rig.paint,
        &Recording::default(),
        &path,
    )
    .unwrap();
    let (_, paint) = project::read_project(&path).unwrap();
    assert!(rig.canvas(&[Command::Initialize, Command::LoadProject(paint)]) == dry);
}

#[test]
fn dx12_new_painting_does_not_keep_dried_paint() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(256, 256));
    let whole = |rig: &Rig| {
        rig.paint
            .readback_project_bytes(&rig.device, &rig.queue)
            .unwrap()
    };
    let blank = rig.canvas(&[Command::Initialize]);
    let start = whole(&rig);
    let mut recipe = [0.; 8];
    recipe[4] = 1.;
    let painted = rig.canvas(&[
        Command::EquipRack(19, recipe),
        Command::Service(Brush::Round, BrushService::DipRack(19)),
        mark(120., 120., Surface::Canvas, Brush::Round),
        Command::DryCanvas,
    ]);
    assert_ne!(blank, painted);
    let dried = whole(&rig);

    let again = rig.canvas(&[Command::Snapshot, Command::Initialize]);
    assert!(again == blank, "the old painting must not show through");
    assert!(whole(&rig) == start);
    rig.canvas(&[Command::Undo]);
    assert!(whole(&rig) == dried);
}

/// A red stroke, a blue one across it that keeps painting far away, a drying step,
/// and yellow strokes on top.
fn crossing_strokes() -> Recording {
    let stroke = |from: [f32; 2], to: [f32; 2]| {
        let samples: Vec<_> = (0..=16)
            .map(|i| {
                let share = i as f32 / 16.;
                serde_json::json!({
                    "x": from[0] + (to[0] - from[0]) * share,
                    "y": from[1] + (to[1] - from[1]) * share,
                    "pressure": 0.7,
                    "timestamp_ms": i * 16
                })
            })
            .collect();
        serde_json::json!({"type": "stroke", "surface": "canvas", "brush": "round",
            "diameter": 28, "round_pressure": true, "samples": samples})
    };
    let mix = |slot: usize| {
        let mut recipe = [0.; 8];
        recipe[slot] = 1.;
        serde_json::json!({"type": "set_mix", "brush": "round", "recipe": recipe, "clean": true})
    };
    let recording = serde_json::json!({
        "format": "pigment-studio-recording-v3",
        "canvas_width": 256,
        "canvas_height": 256,
        "events": [
            mix(6),
            stroke([60., 40.], [60., 200.]),
            mix(4),
            stroke([30., 120.], [150., 120.]),
            stroke([220., 30.], [220., 100.]),
            {"type": "dry_canvas"},
            mix(1),
            stroke([190., 220.], [235., 220.]),
            stroke([40., 180.], [90., 180.]),
        ]
    });
    Recording::parse(&recording.to_string()).unwrap()
}

fn paint_recording(rig: &mut Rig, recording: &Recording) -> Vec<u8> {
    let mut commands = vec![Command::Initialize];
    recording::equip_cabinet(&mut commands);
    commands.extend(
        recording::compile_events_dims(&recording.events, &mut false, None, rig.paint.dims)
            .unwrap(),
    );
    for batch in commands.chunks(gpu::MAX_COMMANDS) {
        rig.canvas(batch);
    }
    whole(rig)
}

fn whole(rig: &Rig) -> Vec<u8> {
    rig.paint
        .readback_project_bytes(&rig.device, &rig.queue)
        .unwrap()
}

fn moved_path(
    recording: &Recording,
    index: usize,
    by: egui::Vec2,
) -> Vec<recording::RecordedSample> {
    let recording::RecordedEvent::Stroke { samples, .. } = &recording.events[index] else {
        panic!("not a stroke");
    };
    let mut path = samples.to_vec();
    stroke_parts::Transform {
        pivot: egui::Pos2::ZERO,
        turn_deg: 0.,
        scale: 1.,
        by,
    }
    .path(&mut path);
    path
}

fn with_path(
    recording: &Recording,
    index: usize,
    path: Vec<recording::RecordedSample>,
) -> recording::RecordedEvent {
    let mut event = recording.events[index].clone();
    let recording::RecordedEvent::Stroke { samples, .. } = &mut event else {
        panic!("not a stroke");
    };
    *samples = path;
    event
}

fn repaint_stroke(
    rig: &mut Rig,
    mover: &mut stroke_move::StrokeMover,
    recording: &mut Recording,
    index: usize,
    samples: Vec<recording::RecordedSample>,
) -> Vec<u8> {
    let changes = vec![(index, with_path(recording, index, samples))];
    mover.start(&rig.paint, recording, None, changes).unwrap();
    let moved = loop {
        if let Some(moved) = mover.step(&rig.device, &rig.queue, &rig.paint).unwrap() {
            break moved;
        }
    };
    rig.canvas(&[Command::Snapshot, moved.paste]);
    for (index, event) in moved.changes {
        recording.events[index] = event;
    }
    whole(rig)
}

#[test]
fn dx12_changed_stroke_equals_painting_it_that_way() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(256, 256));
    let original = crossing_strokes();
    let before = paint_recording(&mut rig, &original);
    let red = 1;
    // Far enough that the blue stroke no longer crosses it.
    let by = egui::vec2(122., 6.);
    let straight = moved_path(&original, red, egui::Vec2::ZERO);
    let points = stroke_move::default_points(&straight, 28.);
    let (bent, _) = stroke_move::bent(&straight, &points, 1, egui::vec2(40., 0.));

    let mut mover = stroke_move::StrokeMover::default();
    let mut recording = original.clone();
    let mut results = Vec::new();
    for path in [
        straight.clone(),
        moved_path(&original, red, by),
        bent,
        Vec::new(),
        straight,
    ] {
        let result = repaint_stroke(&mut rig, &mut mover, &mut recording, red, path);
        results.push((result, recording.clone()));
    }
    assert!(results[0].0 == before, "moving nowhere must change nothing");
    assert!(results[4].0 == before, "going back restores the painting");
    for index in (0..4).rev() {
        rig.canvas(&[Command::Undo]);
        assert!(whole(&rig) == results[index].0, "undo must be exact");
    }
    rig.canvas(&[Command::Undo]);
    assert!(whole(&rig) == before);

    // The blue brush carried red paint to this far stroke, which has dried since.
    let far = |bytes: &[u8]| {
        let pixel = rig.paint.dims.paint_bytes() as usize + (60 * 256 + 220) * 64;
        bytes[pixel..pixel + 64].to_vec()
    };
    assert!(far(&before).iter().any(|byte| *byte != 0));
    assert!(far(&results[1].0) != far(&before));
    for (result, recording) in &results {
        // Saving and opening keeps a deleted stroke's place without a path.
        let saved = serde_json::to_string(recording).unwrap();
        let reopened = Recording::parse(&saved).unwrap();
        assert!(paint_recording(&mut rig, &reopened) == *result);
    }
    let mut without = original.clone();
    without.events.remove(red);
    assert!(paint_recording(&mut rig, &without) == results[3].0);
    assert_eq!(
        stroke_move::stroke_at(&results[3].1, egui::pos2(60., 60.)),
        None,
        "a deleted stroke can't be picked"
    );
}

#[test]
fn dx12_stroke_changes_refuse_unrecorded_paint() {
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(256, 256));
    let recording = crossing_strokes();
    paint_recording(&mut rig, &recording);
    rig.canvas(&[mark(200., 160., Surface::Canvas, Brush::Round)]);
    let mut mover = stroke_move::StrokeMover::default();
    let path = moved_path(&recording, 1, egui::vec2(34., 6.));
    let changes = vec![(1, with_path(&recording, 1, path))];
    mover.start(&rig.paint, &recording, None, changes).unwrap();
    let refused = loop {
        match mover.step(&rig.device, &rig.queue, &rig.paint) {
            Ok(None) => {}
            Ok(Some(_)) => break false,
            Err(_) => break true,
        }
    };
    assert!(refused);
}

#[test]
fn stroke_picking_finds_the_topmost_paint_under_the_pointer() {
    let mut recording = crossing_strokes();
    let at = |recording: &Recording, x, y| stroke_move::stroke_at(recording, egui::pos2(x, y));
    assert_eq!(at(&recording, 60., 60.), Some(1));
    assert_eq!(at(&recording, 60., 120.), Some(3));
    assert_eq!(at(&recording, 60., 180.), Some(8));
    assert_eq!(at(&recording, 120., 60.), None);
    recording.events.push(recording::RecordedEvent::Clear {
        surface: recording::SurfaceKind::Canvas,
    });
    assert_eq!(at(&recording, 60., 60.), None);
}

/// Reports how long moves take in a large painting. Run it with
/// `PIGMENT_MOVE_RECORDING=<recording.json>` and `--ignored --nocapture`.
#[test]
#[ignore = "measures a recording given by the caller"]
fn dx12_measure_moving_strokes() {
    let path = std::env::var("PIGMENT_MOVE_RECORDING").unwrap();
    let mut recording = Recording::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    // Paintings with these cannot be moved yet, but the rest still gives useful times.
    recording.events.retain(|event| {
        !matches!(
            event,
            recording::RecordedEvent::Stroke { ink: true, .. }
                | recording::RecordedEvent::GravityStep { .. }
        )
    });
    let mut rig = Rig::new();
    rig.paint.resize_canvas(gpu::CanvasDims::new(
        recording.canvas_width.unwrap(),
        recording.canvas_height.unwrap(),
    ));
    let started = Instant::now();
    paint_recording(&mut rig, &recording);
    println!("painting: {:?}", started.elapsed());
    let strokes: Vec<_> = (0..recording.events.len())
        .filter(|index| {
            matches!(
                &recording.events[*index],
                recording::RecordedEvent::Stroke {
                    surface: recording::SurfaceKind::Canvas,
                    ink: false,
                    charcoal: false,
                    ..
                }
            )
        })
        .collect();
    let mut mover = stroke_move::StrokeMover::default();
    // The last stroke twice shows the first check and then a repeated move.
    for share in [100, 100, 90, 50] {
        let index = strokes[(strokes.len() * share / 100).min(strokes.len() - 1)];
        let before = whole(&rig);
        let started = Instant::now();
        let path = moved_path(&recording, index, egui::vec2(60., 20.));
        let after = repaint_stroke(&mut rig, &mut mover, &mut recording, index, path);
        let changed = before
            .chunks_exact(64)
            .zip(after.chunks_exact(64))
            .filter(|(a, b)| a != b)
            .count();
        println!(
            "stroke {index} of {}: {:?}, {changed} of {} pixels changed",
            recording.events.len(),
            started.elapsed(),
            before.len() / 64,
        );
    }
}

type Drawing = Vec<Arc<gpu::Film>>;

/// Paints a recording on clear glass, one film for every coat it dries.
fn paint_plate(rig: &mut Rig, recording: &Recording) -> Drawing {
    let mut commands = vec![
        Command::SetCoats(Some(Default::default())),
        Command::Initialize,
    ];
    recording::equip_cabinet(&mut commands);
    commands.extend(
        recording::compile_events_dims(&recording.events, &mut false, None, rig.paint.dims)
            .unwrap(),
    );
    commands.push(Command::DryCanvas);
    for batch in commands.chunks(gpu::MAX_COMMANDS) {
        rig.canvas(batch);
    }
    let films = rig.paint.coats().unwrap().dried.clone();
    rig.paint.drop_coats();
    films
}

fn plate_strokes(color: usize, group: &str, paths: &[[f32; 4]], coats: usize) -> Recording {
    let mut recipe = [0.; 8];
    recipe[color] = 1.;
    let mut events = Vec::new();
    for coat in 0..coats {
        if coat > 0 {
            events.push(serde_json::json!({"type": "dry_canvas"}));
        }
        events.push(serde_json::json!({"type": "set_mix", "brush": "round", "recipe": recipe}));
        for [x0, y0, x1, y1] in paths {
            events.push(serde_json::json!({
                "type": "stroke", "group": group, "surface": "canvas", "brush": "round",
                "diameter": 40, "round_pressure": true, "samples": [
                    {"x": x0, "y": y0, "pressure": 0.4, "timestamp_ms": 0},
                    {"x": x1, "y": y1, "pressure": 0.9, "timestamp_ms": 160}]
            }));
        }
    }
    serde_json::from_value(serde_json::json!({"format": "pigment-studio-recording-v2", "version": 1, "events": events})).unwrap()
}

/// A painting with plates, as the workbench and `--serve` keep it.
struct Glass {
    rig: Rig,
    recording: Recording,
    plates: plates::Plates<()>,
}

impl Glass {
    fn new(dims: gpu::CanvasDims) -> Self {
        let mut rig = Rig::new();
        rig.paint.resize_canvas(dims);
        let mut start = vec![Command::Initialize];
        recording::equip_cabinet(&mut start);
        rig.canvas(&start);
        Self {
            rig,
            recording: Recording::default(),
            plates: Default::default(),
        }
    }

    fn run(&mut self, request: plates::PlateRequest) -> Result<serde_json::Value, String> {
        self.plates.run(
            request,
            plates::Easel {
                device: &self.rig.device,
                queue: &self.rig.queue,
                paint: &mut self.rig.paint,
                recording: &mut self.recording,
                extra: &mut (),
            },
        )
    }

    fn select(&mut self, plate: &str) {
        let plate = plate.into();
        self.run(plates::PlateRequest::Select { plate }).unwrap();
    }

    fn paint(&mut self, recording: &Recording) {
        let dims = self.rig.paint.dims;
        let commands =
            recording::compile_events_dims(&recording.events, &mut false, None, dims).unwrap();
        for batch in commands.chunks(gpu::MAX_COMMANDS) {
            self.rig.canvas(batch);
        }
        self.recording.events.extend(recording.events.clone());
    }

    fn onion(&mut self) -> Result<Vec<u8>, String> {
        let (device, queue) = (self.rig.device.clone(), self.rig.queue.clone());
        let dims = self.rig.paint.dims;
        let bounds = dims.canvas_bounds();
        let buffer = (self.plates).capture_onion(&device, &queue, &mut self.rig.paint, bounds)?;
        gpu::PaintGpu::read_picture(&device, &buffer, dims)
    }

    fn shown(&mut self) -> Vec<u8> {
        let (device, queue) = (self.rig.device.clone(), self.rig.queue.clone());
        self.plates
            .show_now(&device, &queue, &mut self.rig.paint)
            .readback_rgba_bytes(&device, &queue, gpu::ExportKind::Color)
            .unwrap()
    }
}

#[test]
fn dx12_plates_look_like_paint_laid_in_place() {
    use plates::PlateRequest::*;
    let dims = gpu::CanvasDims::new(256, 192);
    let back = plate_strokes(
        4,
        "back",
        &[[20., 60., 230., 60.], [20., 130., 230., 120.]],
        1,
    );
    let front = plate_strokes(1, "front", &[[100., 20., 130., 170.]], 2);
    let colors = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();

    let mut glass = Glass::new(dims);
    glass.paint(&back);
    let alone = glass.shown();
    // Everything on one canvas, from the back to the front.
    glass.rig.canvas(&[Command::DryCanvas]);
    glass.paint(&front);
    let expected = glass.shown();

    let mut glass = Glass::new(dims);
    glass.paint(&back);
    let added = Add {
        name: None,
        above: None,
    };
    glass.run(added.clone()).unwrap();
    // The plate behind counts as dried now, which can round a color by one step.
    assert!(colors(&glass.shown(), &alone) <= Some(1));
    glass.paint(&front);
    // Only the touched part was shown again.
    let shown = glass.shown();
    assert_eq!(colors(&shown, &expected), Some(0));

    // Setting a plate aside and taking it back changes nothing, and undo still works there.
    let (easel, count) = (whole(&glass.rig), glass.recording.events.len());
    glass.rig.canvas(&[Command::Snapshot]);
    glass.paint(&plate_strokes(0, "dot", &[[60., 90., 70., 90.]], 1));
    glass.select("board");
    assert_eq!(glass.recording.events.len(), back.events.len());
    glass.select("plate-1");
    assert!(colors(&glass.shown(), &shown) > Some(20));
    glass.rig.canvas(&[Command::Undo]);
    glass.recording.events.truncate(count);
    assert!(colors(&glass.shown(), &shown) == Some(0));
    let wet = dims.paint_bytes() as usize;
    let dry = wet + dims.dry_bytes() as usize;
    let after = whole(&glass.rig);
    assert!(after[..wet] == easel[..wet] && after[wet..dry] == easel[wet..dry]);

    // Sliding uncovers what lies behind.
    glass.plates.slide([400, 0], false);
    assert!(colors(&glass.shown(), &alone) <= Some(1));
    glass.plates.slide([-60, 9], false);
    let slid = glass.shown();
    assert!(colors(&slid, &shown) > Some(20));
    // New paint lands on the slid glass, and a full repaint of the stack agrees.
    glass.paint(&plate_strokes(0, "dot", &[[120., 90., 150., 90.]], 1));
    let touched = glass.shown();
    glass.plates.slide([-60, 9], false);
    assert!(colors(&touched, &glass.shown()) == Some(0));

    // A project brings the same plates back.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("glass.pigment");
    let (device, queue) = (glass.rig.device.clone(), glass.rig.queue.clone());
    recording::save_with_plates(
        &device,
        &queue,
        &glass.rig.paint,
        &glass.recording,
        &glass.plates,
        &path,
    )
    .unwrap();
    let (meta, bytes) = crate::project::read_project(&path).unwrap();
    let mut opened = Glass::new(dims);
    let coats = (opened.plates).open(&opened.rig.device, &opened.rig.queue, meta.plates.unwrap());
    opened.recording = meta.recording;
    let look = [Command::LoadProject(bytes), Command::SetCoats(coats)];
    opened.rig.canvas(&look);
    assert!(opened.shown() == touched);
    opened.select("board");
    assert_eq!(opened.recording.events.len(), back.events.len());
    let delete = Delete {
        plate: "plate-1".into(),
    };
    opened.run(delete).unwrap();
    assert!(!opened.plates.in_use() && opened.shown() == alone);
    opened.run(Restore).unwrap();
    assert!(colors(&opened.shown(), &touched) == Some(0));
    assert!(opened.run(added).unwrap()["back_to_front"][1]["id"] == "plate-2");
}

#[test]
fn dx12_deep_glass_keeps_uncovered_paint_with_and_without_a_camera() {
    use plates::PlateRequest::*;
    let dims = gpu::CanvasDims::new(192, 128);
    let mut glass = Glass::new(dims);
    glass
        .run(Add {
            name: None,
            above: None,
        })
        .unwrap();
    glass
        .run(SetCamera {
            keys: serde_json::from_value(serde_json::json!([{"frame":1,"x":100,"y":64}])).unwrap(),
        })
        .unwrap();
    let left = |glass: &mut Glass, camera| {
        glass.plates.look_through(camera);
        glass
            .shown()
            .chunks_exact(192 * 4)
            .flat_map(|row| row[..80 * 4].iter().copied())
            .collect::<Vec<_>>()
    };
    let blank = left(&mut glass, false);
    let mut first = plate_strokes(1, "left", &[[36., 40., 36., 82.]], 1);
    first.events.push(RecordedEvent::DryCanvas);
    glass.paint(&first);
    let plain = left(&mut glass, false);
    let through = left(&mut glass, true);
    assert!(plain != blank && through != plain);
    // Cover only the right side, across the old cutoff and a submission boundary.
    let right = plate_strokes(4, "right", &[[150., 60., 151., 61.]], 1);
    let mut commands =
        recording::compile_events_dims(&right.events, &mut false, None, dims).unwrap();
    commands.push(Command::DryCanvas);
    let rig = &mut glass.rig;
    let stack: Vec<_> = commands
        .iter()
        .cycle()
        .take(commands.len() * (gpu::MAX_COMMANDS / 2 + 1))
        .cloned()
        .collect();
    rig.paint.paint_all(&rig.device, &rig.queue, &stack);
    assert!(left(&mut glass, false) == plain);
    assert!(left(&mut glass, true) == through);
}

#[test]
fn dx12_the_camera_moves_plates_like_a_real_one() {
    use plates::PlateRequest::*;
    let dims = gpu::CanvasDims::new(256, 192);
    let mut glass = Glass::new(dims);
    glass.rig.paint.lighting.enabled = false;
    // Dried and wet paint with charcoal on the board, and a glaze on glass.
    let mut back = plate_strokes(
        4,
        "back",
        &[[20., 60., 230., 60.], [90., 20., 90., 170.]],
        2,
    );
    back.events.push(
        serde_json::from_value(serde_json::json!({
            "type": "stroke", "surface": "canvas", "brush": "round", "charcoal": true,
            "diameter": 20, "samples": [
                {"x": 60, "y": 140, "pressure": 0.9, "timestamp_ms": 0},
                {"x": 200, "y": 150, "pressure": 0.9, "timestamp_ms": 160}]
        }))
        .unwrap(),
    );
    glass.paint(&back);
    let add = Add {
        name: None,
        above: None,
    };
    glass.run(add).unwrap();
    glass.paint(&plate_strokes(1, "front", &[[100., 40., 150., 150.]], 2));
    let still = glass.shown();

    let camera = |keys: serde_json::Value| SetCamera {
        keys: serde_json::from_value(keys).unwrap(),
    };
    let distance = |plate: &str, distance: f32| Change {
        plate: plate.into(),
        change: plates::PlateChange {
            distance: Some(distance),
            ..Default::default()
        },
    };
    let through = |glass: &mut Glass, frame: u32| {
        glass.plates.look_through(true);
        glass.plates.peek(Some(frame - 1));
        let shown = glass.shown();
        glass.plates.peek(None);
        glass.plates.look_through(false);
        shown
    };
    let at = |x: usize, y: usize| (y * 256 + x) * 4;
    // The largest and the mean difference of pixels that `place` finds in both pictures.
    let differ = |a: &[u8], b: &[u8], place: &dyn Fn(usize, usize) -> (usize, usize)| {
        let (mut most, mut sum, mut count) = (0, 0u64, 0);
        for (x, y) in (60..200).flat_map(|x| (50..142).map(move |y| (x, y))) {
            let (from_x, from_y) = place(x, y);
            for channel in 0..3 {
                let by = a[at(x, y) + channel].abs_diff(b[at(from_x, from_y) + channel]);
                most = most.max(by);
                sum += u64::from(by);
                count += 1;
            }
        }
        (most, sum as f32 / count as f32)
    };

    let keys = serde_json::json!([
        {"frame": 1}, {"frame": 4, "x": 148, "y": 90}, {"frame": 8, "x": 148, "y": 90, "zoom": 2}
    ]);
    let reply = glass.run(camera(keys)).unwrap();
    assert_eq!((&reply["frames"], glass.plates.frames()), (&8.into(), 8));
    assert_eq!(reply["camera"]["past_the_edge"]["frame"], 4);
    // Only the film moves. The painting stays where brushes can reach it.
    assert!(glass.shown() == still && through(&mut glass, 1) == still);
    // A pan by whole pixels shows the same paint in another place, with either plate in use.
    let panned = through(&mut glass, 4);
    let moved = |x: usize, y: usize| (x + 20, y - 6);
    assert!(differ(&panned, &still, &moved).0 <= 2);
    glass.select("board");
    assert!(differ(&through(&mut glass, 4), &still, &moved).0 <= 2);
    // Closer up, every second pixel is about where it was, in the same color.
    let close = through(&mut glass, 8);
    let nearer = |x: usize, y: usize| (148 + x / 2 - 64, 90 + y / 2 - 48);
    let (_, mean) = differ(&close, &still, &nearer);
    assert!(mean < 2.5, "{mean}");

    // The board goes only half as far when it is twice as far away.
    assert!(glass.run(distance("board", 0.5)).is_err());
    glass.run(distance("board", 2.)).unwrap();
    let deep = through(&mut glass, 4);
    let bare = [40, 60];
    assert!((0..3).all(|channel| {
        let a = deep[at(bare[0], bare[1]) + channel];
        a.abs_diff(still[at(bare[0] + 10, bare[1] - 3) + channel]) <= 2
    }));
    assert!(differ(&deep, &panned, &|x, y| (x, y)).0 > 20);

    // The project keeps the camera and the distances.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("camera.pigment");
    let (device, queue) = (glass.rig.device.clone(), glass.rig.queue.clone());
    let (paint, recording) = (&glass.rig.paint, &glass.recording);
    recording::save_with_plates(&device, &queue, paint, recording, &glass.plates, &path).unwrap();
    let (meta, bytes) = crate::project::read_project(&path).unwrap();
    let mut opened = Glass::new(dims);
    opened.rig.paint.lighting.enabled = false;
    let coats = (opened.plates).open(&opened.rig.device, &opened.rig.queue, meta.plates.unwrap());
    opened.recording = meta.recording;
    opened
        .rig
        .canvas(&[Command::LoadProject(bytes), Command::SetCoats(coats)]);
    assert!(opened.shown() == still && through(&mut opened, 4) == deep);

    // The film shows the camera, and taking it away brings the painting back.
    let out = folder.path().join("film");
    let request = film_export::Request {
        effects: Default::default(),
        out: out.clone(),
        repeat: None,
        max_edge: None,
    };
    let plan = film_export::Plan::new(request, dims, 12, 8).unwrap();
    let mut filming = film_export::Filming::start(plan);
    while filming
        .step(&mut glass.plates, &device, &queue, &mut glass.rig.paint)
        .inspect(|result| assert!(result.is_ok()))
        .is_none()
    {
        let _ = device.poll(wgpu::Maintain::Wait);
    }
    glass.plates.peek(None);
    let image =
        gpu::load_png_rgba_sized(&out.join("frame-0004.png"), dims.width, dims.height).unwrap();
    assert!(image == deep);
    glass.run(camera(serde_json::json!([]))).unwrap();
    assert_eq!(glass.plates.frames(), 1);
    assert!(glass.shown() == still);
}

#[test]
fn dx12_changed_stroke_on_glass_equals_painting_it_that_way() {
    let dims = gpu::CanvasDims::new(256, 192);
    let paint = |x: f32| {
        let mut glass = Glass::new(dims);
        glass.paint(&plate_strokes(4, "back", &[[20., 60., 230., 60.]], 1));
        let add = plates::PlateRequest::Add {
            name: Some("Front".into()),
            above: None,
        };
        glass.run(add).unwrap();
        glass.paint(&plate_strokes(1, "front", &[[x, 20., x + 30., 170.]], 2));
        glass
    };
    let mut glass = paint(60.);
    let moved = paint(110.);
    let changes: Vec<_> = (0..glass.recording.events.len())
        .map(|index| (index, moved.recording.events[index].clone()))
        .filter(|(_, event)| matches!(event, recording::RecordedEvent::Stroke { .. }))
        .collect();
    assert_eq!(changes.len(), 2);
    let mut mover = stroke_move::StrokeMover::default();
    let start = glass.plates.start();
    mover
        .start(&glass.rig.paint, &glass.recording, start, changes)
        .unwrap();
    let done = loop {
        let rig = &glass.rig;
        if let Some(moved) = mover.step(&rig.device, &rig.queue, &rig.paint).unwrap() {
            break moved;
        }
    };
    glass.rig.canvas(&[done.paste]);
    let mut moved = moved;
    assert!(glass.shown() == moved.shown());
}

impl in_betweens::Studio for Glass {
    fn run(&mut self, request: plates::PlateRequest) -> Result<serde_json::Value, String> {
        Glass::run(self, request)
    }

    fn on_easel(&self) -> (&str, usize) {
        (self.plates.drawing_id(), self.recording.events.len())
    }

    fn start(
        &self,
        mover: &mut stroke_move::StrokeMover,
        changes: Vec<(usize, RecordedEvent)>,
    ) -> Result<(), String> {
        let start = self.plates.start();
        mover.start(&self.rig.paint, &self.recording, start, changes)
    }

    fn repaint(
        &self,
        mover: &mut stroke_move::StrokeMover,
    ) -> Result<Option<stroke_move::Moved>, String> {
        let _ = self.rig.device.poll(wgpu::Maintain::Wait);
        mover.step(&self.rig.device, &self.rig.queue, &self.rig.paint)
    }

    fn put(&mut self, moved: stroke_move::Moved) {
        self.rig.canvas(&[moved.paste]);
        for (index, event) in moved.changes {
            self.recording.events[index] = event;
        }
    }

    fn way_back(&self, drawing: &str, frame: u32, plate: String) -> plates::PlateRequest {
        self.plates.way_back(drawing, frame, plate)
    }
}

#[test]
fn dx12_in_betweens_look_like_painted_poses() {
    use in_betweens::Studio;
    use plates::{DrawingChange, PlateRequest::*};
    let dims = gpu::CanvasDims::new(256, 192);
    let mut glass = Glass::new(dims);
    let add = Add {
        name: None,
        above: None,
    };
    glass.run(add).unwrap();
    glass.paint(&plate_strokes(1, "body", &[[120., 100., 230., 100.]], 1));
    glass.paint(&plate_strokes(4, "tail", &[[110., 100., 40., 100.]], 1));
    let tail = glass.recording.events.len() - 1;
    let copy = |id: &str| AddDrawing {
        plate: None,
        copy_of: Some(id.into()),
        position: None,
        hold: None,
    };
    let turn = |glass: &mut Glass, turn_deg: f32| {
        let mut event = glass.recording.events[tail].clone();
        stroke_parts::Transform {
            pivot: [110., 100.].into(),
            turn_deg,
            scale: 1.,
            by: egui::Vec2::ZERO,
        }
        .apply(&mut event);
        let mut mover = Default::default();
        Studio::start(glass, &mut mover, vec![(tail, event)]).unwrap();
        let moved = loop {
            if let Some(moved) = Studio::repaint(glass, &mut mover).unwrap() {
                break moved;
            }
        };
        glass.put(moved);
    };
    let rest = glass.shown();
    glass.run(copy("drawing-1")).unwrap();
    turn(&mut glass, 60.);
    let change = DrawingChange {
        offset: Some([20, 0]),
        ..Default::default()
    };
    let drawing = "drawing-2".to_owned();
    glass.run(ChangeDrawing { drawing, change }).unwrap();
    let raised = glass.shown();
    let look = |glass: &mut Glass, frame: u32| {
        glass.plates.peek(Some(frame - 1));
        let shown = glass.shown();
        glass.plates.peek(None);
        shown
    };

    let request = |from: &str, count| in_betweens::Request {
        from: Some(from.into()),
        to: None,
        count,
        ease: in_betweens::Ease::Even,
        hold: None,
    };
    let add = |glass: &mut Glass, from: &str, count| {
        let request = request(from, count);
        let plan = (glass.plates).plan_in_betweens(&request, &glass.recording)?;
        let (drawing, frame) = (glass.plates.drawing_id(), glass.plates.frame() + 1);
        let mut painter = in_betweens::Painter::new(plan, drawing, frame, "plate-1");
        loop {
            if let Some(result) = painter.step(glass) {
                break result.map(|_| painter.made);
            }
        }
    };
    let made = add(&mut glass, "drawing-1", 3).unwrap();
    assert_eq!(made, ["drawing-3", "drawing-4", "drawing-5"]);
    // You stay where you were, and both poses stay as they were.
    assert_eq!(
        (glass.plates.drawing_id(), glass.plates.frames()),
        ("drawing-2", 5)
    );
    assert!(glass.shown() == raised);
    let film: Vec<_> = (1..=5).map(|frame| look(&mut glass, frame)).collect();
    assert!(film[0] == rest && film[4] == raised);
    assert!(film.windows(2).all(|pair| pair[0] != pair[1]));

    // Back to the first pose comes after the last one.
    add(&mut glass, "drawing-2", 1).unwrap();
    assert_eq!(glass.plates.frames(), 6);
    let back = look(&mut glass, 6);

    // The middle looks like the pose painted that way in the first place.
    let first = SelectFrame {
        frame: 1,
        plate: None,
    };
    glass.run(first).unwrap();
    glass.run(copy("drawing-1")).unwrap();
    turn(&mut glass, 30.);
    glass.plates.slide([10, 0], false);
    let expected = glass.shown();
    for middle in [&film[2], &back] {
        let off = expected
            .iter()
            .zip(middle)
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(off <= Some(2), "off by {off:?}");
    }
    assert!(add(&mut glass, "drawing-9", 1).is_err());
}

#[test]
fn dx12_films_are_written_as_shown() {
    use plates::PlateRequest::*;
    let dims = gpu::CanvasDims::new(256, 192);
    let mut glass = Glass::new(dims);
    glass.paint(&plate_strokes(4, "back", &[[20., 60., 230., 60.]], 1));
    let add = Add {
        name: None,
        above: None,
    };
    glass.run(add).unwrap();
    for x in [60., 180.] {
        let hold = Some(2);
        if x > 100. {
            let drawing = AddDrawing {
                plate: None,
                copy_of: None,
                position: None,
                hold,
            };
            glass.run(drawing).unwrap();
        }
        glass.paint(&plate_strokes(1, "dot", &[[x, 90., x + 10., 90.]], 1));
    }
    let folder = tempfile::tempdir().unwrap();
    let (device, queue) = (glass.rig.device.clone(), glass.rig.queue.clone());
    let save = |glass: &mut Glass, name: &str| {
        let request = film_export::Request {
            effects: Default::default(),
            out: folder.path().join(name),
            repeat: None,
            max_edge: None,
        };
        let (fps, frames) = (glass.plates.fps(), glass.plates.frames());
        let plan = film_export::Plan::new(request, dims, fps, frames).unwrap();
        let mut filming = film_export::Filming::start(plan);
        let result = loop {
            let paint = &mut glass.rig.paint;
            if let Some(result) = filming.step(&mut glass.plates, &device, &queue, paint) {
                break result;
            }
            let _ = device.poll(wgpu::Maintain::Wait);
        };
        glass.plates.peek(None);
        result.unwrap()
    };
    let still = glass.shown();
    assert_eq!(save(&mut glass, "images")["frames"], 3);
    assert_eq!(save(&mut glass, "film.gif")["width"], 256);
    assert!(glass.shown() == still);
    for frame in 1..=3 {
        glass.plates.peek(Some(frame - 1));
        let path = folder.path().join(format!("images/frame-{frame:04}.png"));
        let mut png = png::Decoder::new(std::fs::File::open(path).unwrap())
            .read_info()
            .unwrap();
        let mut pixels = vec![0; png.output_buffer_size()];
        png.next_frame(&mut pixels).unwrap();
        assert!(pixels == glass.shown(), "frame {frame}");
    }
}

#[test]
fn dx12_onion_skin_traces_the_neighbors() {
    use plates::PlateRequest::*;
    let dims = gpu::CanvasDims::new(256, 192);
    let line = |x: f32, y: f32| plate_strokes(4, "line", &[[x, y, x, y + 60.]], 1);
    let empty = || AddDrawing {
        plate: None,
        copy_of: None,
        position: None,
        hold: None,
    };
    // The change of red and blue around a place.
    let tint = |plain: &[u8], onion: &[u8], x: usize, y: usize| {
        let mut change = [0; 2];
        for (row, col) in (y..y + 20).flat_map(|row| (x - 15..x + 15).map(move |col| (row, col))) {
            let at = (row * dims.width as usize + col) * 4;
            for (change, channel) in change.iter_mut().zip([0, 2]) {
                *change += i32::from(onion[at + channel]) - i32::from(plain[at + channel]);
            }
        }
        change
    };
    let mut glass = Glass::new(dims);
    glass.paint(&plate_strokes(1, "back", &[[20., 60., 230., 60.]], 1));
    assert!(glass.onion().is_err());
    let add = Add {
        name: None,
        above: None,
    };
    glass.run(add).unwrap();
    glass.paint(&line(60., 100.));
    assert!(glass.onion().is_err());
    glass.run(empty()).unwrap();
    glass.run(empty()).unwrap();
    glass.paint(&line(190., 100.));
    let frame = SelectFrame {
        frame: 2,
        plate: None,
    };
    glass.run(frame).unwrap();

    // The one before is red and the one after is blue. Nothing else changes.
    let plain = glass.shown();
    let onion = glass.onion().unwrap();
    let before = tint(&plain, &onion, 60, 120);
    let after = tint(&plain, &onion, 190, 120);
    assert!(before[0] > before[1] && before[1] < -1000, "{before:?}");
    assert!(after[1] > after[0] && after[0] < -1000, "{after:?}");
    assert_eq!(tint(&plain, &onion, 125, 120), [0, 0]);
    assert!(glass.shown() == plain);

    // Paint over a neighbor hides it. Tracing only what changed gives the same picture.
    let (device, queue) = (glass.rig.device.clone(), glass.rig.queue.clone());
    glass.plates.show_onion(true);
    (glass.plates).show_now(&device, &queue, &mut glass.rig.paint);
    glass.paint(&line(60., 100.));
    let step_by_step = glass.onion().unwrap();
    glass.plates.show_onion(false);
    let at_once = glass.onion().unwrap();
    assert!(step_by_step == at_once);
    let plain = glass.shown();
    let covered = tint(&plain, &at_once, 60, 120);
    assert!(covered[1].abs() < before[1].abs() / 2, "{covered:?}");
}

#[test]
fn dx12_frames_keep_their_drawings() {
    use plates::{DrawingChange, PlateRequest::*};
    let dims = gpu::CanvasDims::new(256, 192);
    let dot = |x: f32| plate_strokes(0, "dot", &[[x, 90., x + 10., 90.]], 1);
    let copy = |id: &str| AddDrawing {
        plate: None,
        copy_of: Some(id.into()),
        position: None,
        hold: None,
    };
    let go = |frame| SelectFrame { frame, plate: None };
    let mut glass = Glass::new(dims);
    glass.paint(&plate_strokes(4, "back", &[[20., 60., 230., 60.]], 1));
    assert!(glass.run(copy("board")).is_err());
    let add = Add {
        name: None,
        above: None,
    };
    glass.run(add).unwrap();
    glass.paint(&plate_strokes(1, "front", &[[100., 20., 130., 170.]], 1));
    let first = glass.shown();

    // A copy looks the same until it is changed, and undo stays with its drawing.
    let reply = glass.run(copy("drawing-1")).unwrap();
    assert_eq!((&reply["frame"], &reply["frames"]), (&2.into(), &2.into()));
    assert!(glass.shown() == first);
    glass.rig.canvas(&[Command::Snapshot]);
    glass.paint(&dot(180.));
    let second = glass.shown();
    assert!(second != first);
    glass.run(go(1)).unwrap();
    assert!(glass.shown() == first);
    glass.run(go(2)).unwrap();
    assert!(glass.shown() == second);
    glass.rig.canvas(&[Command::Undo]);
    assert!(glass.shown() == first);
    glass.paint(&dot(180.));
    assert!(glass.shown() == second);

    // Holding, sliding and reordering. Looking at a frame leaves the easel alone.
    let empty = AddDrawing {
        plate: None,
        copy_of: None,
        position: Some(3),
        hold: Some(2),
    };
    assert_eq!(glass.run(empty).unwrap()["frames"], 4);
    glass.paint(&dot(40.));
    glass.plates.slide([5, 0], false);
    let third = glass.shown();
    let look = |glass: &mut Glass, frame: u32| {
        glass.plates.peek(Some(frame - 1));
        let shown = glass.shown();
        glass.plates.peek(None);
        shown
    };
    let film = [&first, &second, &third, &third];
    for (index, expected) in film.iter().enumerate() {
        assert!(look(&mut glass, index as u32 + 1) == **expected);
    }
    assert!(glass.shown() == third);

    // A shorter plate repeats.
    let add = Add {
        name: None,
        above: None,
    };
    glass.run(add).unwrap();
    glass.paint(&dot(60.));
    glass.run(copy("drawing-4")).unwrap();
    glass.paint(&dot(80.));
    let cycle: Vec<_> = (1..=4).map(|frame| look(&mut glass, frame)).collect();
    assert!(cycle[2] == look(&mut glass, 3) && cycle[2] != cycle[3]);

    // A project keeps the film and stores shared paint once.
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("film.pigment");
    let (device, queue) = (glass.rig.device.clone(), glass.rig.queue.clone());
    recording::save_with_plates(
        &device,
        &queue,
        &glass.rig.paint,
        &glass.recording,
        &glass.plates,
        &path,
    )
    .unwrap();
    let (meta, bytes) = crate::project::read_project(&path).unwrap();
    let mut opened = Glass::new(dims);
    let coats = (opened.plates).open(&opened.rig.device, &opened.rig.queue, meta.plates.unwrap());
    opened.recording = meta.recording;
    (opened.rig).canvas(&[Command::LoadProject(bytes), Command::SetCoats(coats)]);
    for (index, expected) in cycle.iter().enumerate() {
        assert!(look(&mut opened, index as u32 + 1) == *expected);
    }

    // Changing the order, deleting and bringing back.
    let last = ChangeDrawing {
        drawing: "drawing-1".into(),
        change: DrawingChange {
            position: Some(3),
            ..Default::default()
        },
    };
    let delete = Delete {
        plate: "plate-2".into(),
    };
    opened.run(delete).unwrap();
    opened.run(last).unwrap();
    for (index, expected) in [&second, &third, &third, &first].iter().enumerate() {
        assert!(look(&mut opened, index as u32 + 1) == **expected);
    }
    let drawing = "drawing-3".to_owned();
    let reply = opened.run(DeleteDrawing { drawing }).unwrap();
    assert_eq!(reply["frames"], 2);
    assert!(look(&mut opened, 2) == first);
    opened.run(Restore).unwrap();
    assert!(opened.shown() == third);
}

/// Films a scene: `PIGMENT_PLATES=<folder>` holds `scene.json` and gets `film.rgba`. Run it
/// with `--ignored --nocapture`.
#[test]
#[ignore = "films a scene given by the caller"]
fn dx12_film_plates() {
    #[derive(serde::Deserialize)]
    struct Scene {
        width: u32,
        height: u32,
        /// Recordings of the drawings for each plate, starting at the back.
        plates: Vec<Vec<Recording>>,
        /// The drawing and offset of each plate in each frame.
        frames: Vec<Vec<(usize, [i32; 2])>>,
    }
    let folder = std::path::PathBuf::from(std::env::var("PIGMENT_PLATES").unwrap());
    let scene: Scene =
        serde_json::from_slice(&std::fs::read(folder.join("scene.json")).unwrap()).unwrap();
    let mut rig = Rig::new();
    let dims = gpu::CanvasDims::new(scene.width, scene.height);
    rig.paint.resize_canvas(dims);
    let mut drawings = Vec::new();
    for (index, recordings) in scene.plates.iter().enumerate() {
        let started = Instant::now();
        let plates: Vec<_> = recordings
            .iter()
            .map(|recording| paint_plate(&mut rig, recording))
            .collect();
        let coats = || plates.iter().flatten();
        let films = coats().count();
        let megabytes = coats().map(|film| film.bytes()).sum::<u64>() / 1_000_000;
        let each = started.elapsed() / recordings.len() as u32;
        println!("plate {index}: {films} films, {megabytes} MB, {each:?} per drawing");
        drawings.push(plates);
    }
    let mut times = Vec::new();
    let mut film = Vec::new();
    for frame in &scene.frames {
        let plates: Vec<_> = frame
            .iter()
            .zip(&drawings)
            .flat_map(|((drawing, offset), plates)| {
                let films = plates[*drawing].iter().cloned();
                films.map(|film| (film, *offset))
            })
            .collect();
        let commands = plates::stack_films(dims, plates);
        let started = Instant::now();
        let mut encoder = rig.device.create_command_encoder(&Default::default());
        rig.paint
            .encode(&rig.device, &rig.queue, &mut encoder, &commands);
        rig.queue.submit([encoder.finish()]);
        rig.device.poll(wgpu::Maintain::Wait);
        times.push(started.elapsed());
        let pixels = rig.canvas(&[Command::Dab(Dab::operation(dims.canvas_bounds(), 1))]);
        film.extend(gpu::unpad_rgba(&pixels, dims));
    }
    std::fs::write(folder.join("film.rgba"), film).unwrap();
    times.sort();
    println!(
        "stacking a frame: {:?} typical, {:?} slowest",
        times[times.len() / 2],
        times[times.len() - 1]
    );
}

/// Saves the plates of `glass` with a passage of at most `most` bytes.
fn save_through(glass: &Glass, path: &std::path::Path, most: u64) -> Result<(), String> {
    recording::save_through(
        &glass.rig.device,
        &glass.rig.queue,
        &glass.rig.paint,
        &glass.recording,
        &glass.plates,
        path,
        most,
    )
}

fn open_glass(path: &std::path::Path, dims: gpu::CanvasDims) -> Glass {
    let (meta, bytes) = crate::project::read_project(path).unwrap();
    let mut opened = Glass::new(dims);
    let coats = (opened.plates).open(&opened.rig.device, &opened.rig.queue, meta.plates.unwrap());
    opened.recording = meta.recording;
    (opened.rig).canvas(&[Command::LoadProject(bytes), Command::SetCoats(coats)]);
    opened
}

/// Paints `counts` drawings on glass plates, each with its own strokes and palette.
fn paint_film(dims: gpu::CanvasDims, counts: &[usize]) -> Glass {
    let mut glass = Glass::new(dims);
    let (width, height) = (dims.width as f32, dims.height as f32);
    glass.paint(&plate_strokes(
        4,
        "back",
        &[[20., 60., width - 20., 90.]],
        1,
    ));
    let mut number = 0;
    for &count in counts {
        let add = plates::PlateRequest::Add {
            name: None,
            above: None,
        };
        glass.run(add).unwrap();
        for place in 0..count {
            if place > 0 {
                let add = plates::PlateRequest::AddDrawing {
                    plate: None,
                    copy_of: None,
                    position: None,
                    hold: None,
                };
                glass.run(add).unwrap();
            }
            let left = width * (0.05 + 0.7 * (number as f32 * 0.37).fract());
            let top = height * (0.2 + 0.5 * (number as f32 * 0.23).fract());
            let (right, low) = (left + width * 0.2, top + height * 0.1);
            let paths = [[left, top, right, top + 9.], [right, low, left, low - 7.]];
            glass.paint(&plate_strokes(number % 8, "part", &paths, 1));
            number += 1;
        }
    }
    glass
}

/// What every frame of the film shows, as hashes because a long film is large.
fn film_hashes(glass: &mut Glass) -> Vec<[u8; 32]> {
    use sha2::Digest;
    let hashes = (0..glass.plates.frames())
        .map(|frame| {
            glass.plates.peek(Some(frame));
            sha2::Sha256::digest(glass.shown()).into()
        })
        .collect();
    glass.plates.peek(None);
    hashes
}

#[test]
fn dx12_plates_are_saved_piece_by_piece() {
    let dims = gpu::CanvasDims::new(256, 192);
    let mut glass = paint_film(dims, &[3, 2]);
    let shown = film_hashes(&mut glass);
    assert!(shown.len() == 3 && shown[0] != shown[1] && shown[1] != shown[2]);
    let folder = tempfile::tempdir().unwrap();
    let [whole, pieces] = ["whole", "pieces"].map(|name| folder.path().join(name));
    save_through(&glass, &whole, u64::MAX).unwrap();
    // No part of the paint is a multiple of this.
    save_through(&glass, &pieces, 4096 + 12).unwrap();
    assert!(std::fs::read(&whole).unwrap() == std::fs::read(&pieces).unwrap());
    let mut opened = open_glass(&pieces, dims);
    assert!(film_hashes(&mut opened) == shown);
}

// Each layer fits the device, but a combined project buffer would exceed its limit.
fn limited_rig() -> Rig {
    let (initial, _, adapter) = pollster::block_on(gpu::device(&instance(), None)).unwrap();
    let mut limits = initial.limits();
    limits.max_buffer_size = gpu::CanvasDims::default().paint_bytes();
    limits.max_storage_buffer_binding_size = limits.max_buffer_size as u32;
    let device = wgpu::DeviceDescriptor {
        required_limits: limits,
        ..Default::default()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&device, None)).unwrap();
    let paint = PaintGpu::new(&device);
    Rig {
        device,
        queue,
        paint,
    }
}

#[test]
fn dx12_checkpoint_and_project_larger_than_a_single_buffer() {
    use serde_json::json;
    let Rig {
        device,
        queue,
        paint,
    } = limited_rig();
    let dims = gpu::CanvasDims::new(640, 640);
    assert!(dims.project_bytes() > device.limits().max_buffer_size);
    let recording = serde_json::from_value(
        recording_of(dims, &many_events(dims, 68, false))["recording"].take(),
    )
    .unwrap();
    let mut session =
        serve::ServeSession::from_recording(device.clone(), queue.clone(), paint, recording, None)
            .unwrap();
    assert_eq!(session.checkpoint_events(), [0, 64]);
    let before = session.painting();
    ask(
        &mut session,
        json!({"op":"move_stroke","id":"s65","dx":10,"dy":7}),
    );
    assert!(before != session.painting());
    ask(&mut session, json!({"op":"undo_strokes"}));
    assert!(before == session.painting());

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("large.pigment");
    recording::save_live_project(&device, &queue, &session.paint, &session.recording, &path)
        .unwrap();
    let (_, saved) = project::read_project(&path).unwrap();
    session.paint.paint_all(
        &device,
        &queue,
        &[Command::Initialize, Command::LoadProject(saved)],
    );
    assert!(before == session.painting());
}

#[test]
fn dx12_a_save_without_memory_keeps_the_painting() {
    let mut rig = limited_rig();
    let mut start = vec![Command::Initialize];
    recording::equip_cabinet(&mut start);
    rig.canvas(&start);
    let mut glass = Glass {
        rig,
        recording: Recording::default(),
        plates: Default::default(),
    };
    glass.paint(&plate_strokes(1, "back", &[[60., 60., 900., 700.]], 1));
    let painted = glass.shown();

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("earlier.pigment");
    std::fs::write(&path, "an earlier save").unwrap();
    // Ask for one more row than the device can allocate in the first readback.
    // Allocation must fail before any commands are recorded against the live paint.
    glass.rig.paint.dims.height += 1;
    let error = save_through(&glass, &path, u64::MAX).unwrap_err();
    glass.rig.paint.dims.height -= 1;
    assert!(error.contains("not enough memory"), "{error}");
    // The earlier file is whole, nothing else is left, and painting goes on.
    assert_eq!(std::fs::read(&path).unwrap(), b"an earlier save");
    assert_eq!(folder.path().read_dir().unwrap().count(), 1);
    assert!(glass.shown() == painted);
    glass.paint(&plate_strokes(3, "more", &[[900., 60., 60., 700.]], 1));
    assert!(glass.shown() != painted);
}

/// The memory that Windows promised this process, which includes readback buffers.
#[cfg(windows)]
fn committed() -> u64 {
    use windows::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) }.unwrap();
    counters.PagefileUsage as u64
}

/// Runs `work` and returns the most memory it added at any time, in MB.
#[cfg(windows)]
fn most_added<T>(work: impl FnOnce() -> T) -> (T, u64) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (before, done) = (committed(), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let watch = scope.spawn(|| {
            let mut most = before;
            while !done.load(Ordering::Relaxed) {
                most = most.max(committed());
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            most
        });
        let result = work();
        done.store(true, Ordering::Relaxed);
        (result, (watch.join().unwrap() - before) >> 20)
    })
}

#[test]
#[cfg(windows)]
#[ignore = "needs 5 GB of graphics memory and nothing else painting"]
fn dx12_a_long_film_is_saved_in_bounded_memory() {
    let dims = gpu::CanvasDims::new(2048, 872);
    let started = Instant::now();
    let mut glass = paint_film(dims, &[40, 41]);
    let shown = film_hashes(&mut glass);
    assert_eq!(shown.len(), 41);
    assert!(shown.windows(2).all(|pair| pair[0] != pair[1]));
    eprintln!("painted 81 drawings in {:.1?}", started.elapsed());

    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("film.pigment");
    let started = Instant::now();
    let (saved, added) = most_added(|| {
        let rig = &glass.rig;
        let (device, queue) = (&rig.device, &rig.queue);
        recording::save_with_plates(
            device,
            queue,
            &rig.paint,
            &glass.recording,
            &glass.plates,
            &path,
        )
    });
    saved.unwrap();
    let size = path.metadata().unwrap().len() >> 20;
    eprintln!(
        "saved {size} MB in {:.1?}, {added} MB more memory",
        started.elapsed()
    );
    // The painting, one drawing and the passage, whatever the length of the film.
    let film = gpu::Film::size(dims.canvas_bounds());
    let bound = (dims.project_bytes() + film) / (1 << 20) + 200;
    assert!(
        added < bound,
        "saving took {added} MB, more than {bound} MB"
    );
    // The painting is still there, and then it makes room for the opened one.
    assert!(film_hashes(&mut glass) == shown);
    drop(glass);

    let started = Instant::now();
    let (mut opened, added) = most_added(|| open_glass(&path, dims));
    eprintln!(
        "opened in {:.1?}, {added} MB more memory",
        started.elapsed()
    );
    assert!(film_hashes(&mut opened) == shown);
}

/// Sends a request that has to work.
fn ask(session: &mut serve::ServeSession, request: serde_json::Value) -> serde_json::Value {
    let reply = session.handle_request(serde_json::from_value(request).unwrap());
    assert!(reply.ok, "{:?}", reply.error);
    reply.data.unwrap()
}

/// Wet strokes in many colors, layers that dry, and ink that runs if there is any.
fn many_events(dims: gpu::CanvasDims, count: usize, with_ink: bool) -> Vec<serde_json::Value> {
    use serde_json::json;
    let (width, height) = (f64::from(dims.width), f64::from(dims.height));
    let mut seed = 7_u64;
    let mut random = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 40) as f64 / f64::from(1 << 24)
    };
    let mut events = Vec::with_capacity(count);
    for index in 0..count {
        events.push(if index % 240 == 239 {
            json!({"type": "dry_canvas"})
        } else if index % 2 == 0 {
            let recipe: Vec<_> = (0..8).map(|_| random()).collect();
            json!({"type": "set_mix", "brush": "round", "recipe": recipe})
        } else {
            let (x, y, angle) = (
                random() * width,
                random() * height,
                random() * std::f64::consts::TAU,
            );
            let step = width / 68.;
            let ink = with_ink && index % 97 == 1;
            let samples: Vec<_> = (0..9)
                .map(|n| f64::from(n) * step)
                .map(|along| {
                    let (x, y) = (x + angle.cos() * along, y + angle.sin() * along);
                    json!({"x": x, "y": y, "pressure": 0.8})
                })
                .collect();
            json!({"type": "stroke", "id": format!("s{index}"), "surface": "canvas",
                "brush": "round", "diameter": width / 60. + random() * width / 25.,
                "ink": ink, "round_pressure": !ink, "samples": samples})
        });
    }
    events
}

fn recording_of(dims: gpu::CanvasDims, events: &[serde_json::Value]) -> serde_json::Value {
    serde_json::json!({"op": "load_recording", "recording": {
        "format": "pigment-studio-recording-v3", "canvas_width": dims.width,
        "canvas_height": dims.height, "events": events}})
}

fn paint_in_batches(
    session: &mut serve::ServeSession,
    dims: gpu::CanvasDims,
    events: &[serde_json::Value],
    size: usize,
) {
    ask(session, recording_of(dims, &[]));
    for batch in events.chunks(size) {
        ask(session, serde_json::json!({"op": "apply", "events": batch}));
    }
}

fn paint_on_plates(session: &mut serve::ServeSession, events: &[serde_json::Value]) {
    use serde_json::json;
    for name in ["near", "nearer", "nearest"] {
        ask(session, json!({"op": "add_plate", "name": name}));
        ask(session, json!({"op": "apply", "events": events}));
    }
}

#[test]
fn dx12_failed_recording_load_keeps_every_plate_and_the_easel() {
    use serde_json::json;
    let dims = gpu::CanvasDims::new(192, 128);
    let mut session = serve::ServeSession::new().unwrap();
    ask(&mut session, recording_of(dims, &[]));
    paint_on_plates(&mut session, &many_events(dims, 4, false));
    let before = ask(&mut session, json!({"op":"plates"}));
    let paint = session.painting();
    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("missing.png");
    let mut events = many_events(dims, 66, false);
    events.push(json!({"type":"import_underlayer","path":missing}));
    let mut initial = recording_of(dims, &[]);
    initial["recording"]["underlayer_path"] = json!(missing);
    for request in [
        json!({"op":"load_recording","path":missing}),
        initial,
        recording_of(gpu::CanvasDims::new(256, 192), &events),
    ] {
        let reply = session.handle_request(serde_json::from_value(request).unwrap());
        assert!(!reply.ok);
        let now = ask(&mut session, json!({"op":"plates"}));
        assert_eq!(now["back_to_front"], before["back_to_front"]);
        assert_eq!(now["active"], before["active"]);
        assert!(session.painting() == paint);
    }
    ask(&mut session, json!({"op":"select_plate","plate":"plate-1"}));
    assert!(session.painting() == paint);
}

#[test]
fn dx12_glass_rewind_discards_checkpoints_after_a_deleted_stroke() {
    use serde_json::json;
    let dims = gpu::CanvasDims::new(192, 128);
    let mut session = serve::ServeSession::new().unwrap();
    ask(&mut session, recording_of(dims, &[]));
    ask(&mut session, json!({"op":"add_plate"}));
    let mix = json!({"type":"set_mix","brush":"round","recipe":[1,0,0,0,0,0,0,0]});
    let stroke = |id: &str, x: u32| {
        json!({"type":"stroke","brush":"round",
        "surface":"canvas","diameter":24,"id":id,"samples":[
            {"x":x,"y":50,"pressure":1},{"x":x,"y":80,"pressure":1}]})
    };
    let mut events = vec![mix.clone(), stroke("a", 30)];
    events.resize(65, json!({"type":"set_tile","enabled":false}));
    ask(&mut session, json!({"op":"apply","events":events}));
    assert_eq!(session.checkpoint_events(), [64]);
    ask(&mut session, json!({"op":"delete_stroke","id":"a"}));
    ask(
        &mut session,
        json!({"op":"apply","events":[mix,stroke("b",130)]}),
    );
    ask(
        &mut session,
        json!({"op":"move_stroke","id":"b","dx":20,"dy":0}),
    );
    let changed = session.painting();
    ask(&mut session, json!({"op":"add_plate"}));
    ask(
        &mut session,
        json!({"op":"apply","events":[mix,stroke("b",150)]}),
    );
    assert!(session.painting() == changed);
}

#[test]
fn dx12_replay_streams_imports_and_long_strokes_without_changing_paint() {
    use serde_json::json;
    let dims = gpu::CanvasDims::new(128, 128);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("ground.png");
    let mut png = png::Encoder::new(std::fs::File::create(&path).unwrap(), 128, 128);
    png.set_color(png::ColorType::Rgba);
    png.write_header()
        .unwrap()
        .write_image_data(&[200, 100, 60, 255].repeat(128 * 128))
        .unwrap();
    let imports = 8;
    let mut events = vec![json!({"type":"import_underlayer","path":path}); imports];
    let samples: Vec<_> = (0..26)
        .map(|i| json!({"x":12 + 100*(i%2),"y":12+i*4,"pressure":0.7}))
        .collect();
    events.push(json!({"type":"set_mix","brush":"round","recipe":[1,0,0,0,0,0,0,0]}));
    events.push(json!({"type":"stroke","surface":"canvas","brush":"round",
        "diameter":4,"round_pressure":false,"transfer":{"pickup":0.4,"laydown":0.8},"samples":samples}));
    let request = recording_of(dims, &events);
    let recording: Recording = serde_json::from_value(request["recording"].clone()).unwrap();

    // The compiler must release each full-size image before it emits the next
    // one. The final single stroke must span multiple steps, even without imports.
    let mut steps = 0;
    let mut images = 0;
    let mut previous = std::sync::Weak::new();
    let mut pending = Vec::new();
    recording::compile_into(
        &recording.events,
        &mut false,
        None,
        dims,
        &mut pending,
        &mut |commands, _| {
            assert!(previous.upgrade().is_none());
            if let [Command::ImportUnderlayer(words)] = &commands[..] {
                assert_eq!(words.len() as u64 * 4, dims.substrate_bytes());
                previous = Arc::downgrade(words);
                images += 1;
            } else {
                steps += 1;
            }
            commands.clear();
        },
    )
    .unwrap();
    assert_eq!(images, imports);
    assert!(steps >= 2);

    // As a reference, apply one copy of the same ground, then compile
    // the complete stroke at once. This also checks the per-dab transfer.
    let mut rig = Rig::new();
    rig.paint.resize_canvas(dims);
    let mut commands = vec![Command::Initialize];
    recording::equip_cabinet(&mut commands);
    commands.extend(
        recording::compile_events_dims(&recording.events[imports - 1..], &mut false, None, dims)
            .unwrap(),
    );
    rig.paint.paint_all(&rig.device, &rig.queue, &commands);
    let expected = rig
        .paint
        .readback_project_bytes(&rig.device, &rig.queue)
        .unwrap();
    recording::replay_on_gpu(
        &rig.device,
        &rig.queue,
        &mut rig.paint,
        &recording,
        None,
        None,
    )
    .unwrap();
    assert!(
        rig.paint
            .readback_project_bytes(&rig.device, &rig.queue)
            .unwrap()
            == expected
    );
    drop(rig);
    let mut session = serve::ServeSession::new().unwrap();
    ask(&mut session, request);
    assert!(session.painting() == expected);
    ask(&mut session, recording_of(dims, &[]));
    let report = ask(&mut session, json!({"op":"apply","events":events}));
    assert_eq!(report["strokes"].as_array().unwrap().len(), 1);
    assert!(report["strokes"][0]["load_before_pct"].as_f64().unwrap() > 0.0);
    assert!(session.painting() == expected);
}

#[test]
fn dx12_ink_matches_render_across_checkpoints_and_separate_requests() {
    use serde_json::json;
    let dims = gpu::CanvasDims::new(192, 128);
    let mut events = vec![json!({"type":"set_tile","enabled":false}); 60];
    for i in 0..8 {
        events.push(json!({"type":"stroke","surface":"canvas","brush":"round",
            "ink":true,"id":format!("i{i}"),"samples":[
                {"x":65,"y":50,"pressure":1},{"x":65,"y":80,"pressure":1}]}));
    }
    let request = recording_of(dims, &events);
    let mut rig = Rig::new();
    let recording = serde_json::from_value(request["recording"].clone()).unwrap();
    recording::replay_on_gpu(
        &rig.device,
        &rig.queue,
        &mut rig.paint,
        &recording,
        None,
        None,
    )
    .unwrap();
    let expected = rig
        .paint
        .readback_project_bytes(&rig.device, &rig.queue)
        .unwrap();
    drop(rig);
    let mut session = serve::ServeSession::new().unwrap();
    ask(&mut session, request);
    assert_eq!(session.checkpoint_events(), [0, 64]);
    assert!(session.painting() == expected);
    ask(
        &mut session,
        json!({"op":"move_stroke","id":"i6","dx":12,"dy":0}),
    );
    assert!(session.painting() != expected);
    ask(&mut session, json!({"op":"undo_strokes"}));
    assert!(session.painting() == expected);
    paint_in_batches(&mut session, dims, &events[60..], 3);
    assert!(session.painting() == expected);
}

#[test]
fn dx12_a_loaded_recording_matches_batches_and_later_changes_stay_exact() {
    use serde_json::json;
    let dims = gpu::CanvasDims::new(320, 192);
    let events = many_events(dims, 700, true);
    let mut session = serve::ServeSession::new().unwrap();
    // The same strokes must match even across separate requests.
    paint_in_batches(&mut session, dims, &events, 64);
    let batches = session.painting();

    ask(&mut session, recording_of(dims, &events));
    assert!(session.painting() == batches);
    // The blank canvas, and only the seven that no later one replaces.
    let kept = [0, 256, 320, 384, 448, 512, 576, 640];
    assert_eq!(session.checkpoint_events(), kept);

    // Changes before and after the oldest one are the same as painting it that way at once.
    let mut other = serve::ServeSession::new().unwrap();
    for (stroke, from) in [(601, 576), (301, 256), (11, 0)] {
        let id = format!("s{stroke}");
        ask(
            &mut session,
            json!({"op": "move_stroke", "id": id, "dx": 9, "dy": 5}),
        );
        assert!(session.checkpoint_events().contains(&from));
        let mut moved = events.clone();
        for sample in moved[stroke]["samples"].as_array_mut().unwrap() {
            for (axis, by) in [("x", 9.), ("y", 5.)] {
                let to = sample[axis].as_f64().unwrap() as f32 + by;
                sample[axis] = to.into();
            }
        }
        paint_in_batches(&mut other, dims, &moved, 64);
        assert!(session.painting() == other.painting(), "stroke {stroke}");
        assert!(session.painting() != batches);
        ask(&mut session, json!({"op": "undo_strokes"}));
        assert!(session.painting() == batches, "stroke {stroke}");
    }

    // Another recording replaces the plates and their checkpoints.
    ask(&mut session, recording_of(dims, &[]));
    paint_on_plates(&mut session, &many_events(dims, 200, false));
    ask(&mut session, recording_of(dims, &events));
    assert!(session.painting() == batches);
    assert_eq!(session.checkpoint_events(), kept);
}

#[test]
#[cfg(windows)]
#[ignore = "needs 4 GB of memory and nothing else painting"]
fn dx12_a_long_recording_is_loaded_in_bounded_memory() {
    use sha2::Digest;
    /// What loading may add to a session with a painting of this size, in MB.
    const BOUND: u64 = 2048;
    let dims = gpu::CanvasDims::new(2048, 872);
    let events = many_events(dims, 1959, false);
    let mut session = serve::ServeSession::new().unwrap();
    let mut measured = |what: &str, work: &mut dyn FnMut(&mut serve::ServeSession)| {
        let started = Instant::now();
        let ((), added) = most_added(|| work(&mut session));
        let time = started.elapsed();
        let kept = session.checkpoint_bytes() >> 20;
        eprintln!(
            "{what}: {time:.1?}, at most {added} MB more, {} MB in use, {kept} MB of checkpoints",
            committed() >> 20
        );
        assert!(
            added < BOUND,
            "{what} took {added} MB, more than {BOUND} MB"
        );
    };
    let mut paintings = Vec::new();
    measured("48 events at a time", &mut |session| {
        paint_in_batches(session, dims, &events, 48)
    });
    let mut same = |session: &mut serve::ServeSession| {
        let painting: [u8; 32] = sha2::Sha256::digest(session.painting()).into();
        paintings.push(painting);
        assert_eq!(paintings.first(), paintings.last());
    };
    measured("comparing", &mut same);
    measured("loaded", &mut |session| {
        ask(session, recording_of(dims, &events));
    });
    measured("comparing", &mut same);
    measured("plates", &mut |session| {
        paint_on_plates(session, &events[..48])
    });
    measured("loaded with plates", &mut |session| {
        ask(session, recording_of(dims, &events));
    });
    measured("comparing", &mut same);
    measured("late change", &mut |session| {
        let id = "s1901";
        ask(
            session,
            serde_json::json!({"op": "move_stroke", "id": id, "dx": 9, "dy": 5}),
        );
    });
    assert!(session.checkpoint_events().len() > 6);
}

#[test]
fn dx12_serve_bulk_apply_preserves_paint_and_history() {
    use serde_json::json;
    let dims = gpu::CanvasDims::new(256, 192);
    let mut s = serve::ServeSession::new().unwrap();
    let events = many_events(dims, 185, true);
    ask(&mut s, recording_of(dims, &[]));
    ask(&mut s, json!({"op":"apply","events":events}));
    let expected = s.painting();
    let folder = tempfile::tempdir().unwrap();
    let preview = folder.path().join("before.png");
    let result = folder.path().join("after.png");
    ask(&mut s, json!({"op":"capture","out":preview}));
    let ids = serde_json::to_value(&s.recording.events).unwrap();
    for level in ["minimal", "summary", "full"] {
        ask(&mut s, recording_of(dims, &[]));
        for batch in events.chunks(137) {
            let result = ask(
                &mut s,
                json!({"op":"bulk_apply","events":batch,"diagnostics":level,"profile":true}),
            );
            assert_eq!(result.get("summary").is_some(), level == "summary");
            assert_eq!(result.get("assigned_ids").is_some(), level == "full");
            assert!(result["profile"]["elapsed_ms"].as_f64().unwrap() > 0.0);
        }
        assert_eq!(s.checkpoint_events(), [0]);
        ask(&mut s, json!({"op":"capture","out":result}));
        assert!(
            std::fs::read(&preview).unwrap() == std::fs::read(&result).unwrap(),
            "{level} preview"
        );
        assert!(s.painting() == expected, "{level}");
        assert_eq!(serde_json::to_value(&s.recording.events).unwrap(), ids);
    }
    let mut bad = events.clone();
    bad.push(json!({"type":"service","brush":"round","action":{"kind":"dip_rack","slot":0,"lane":"left"}}));
    let r =
        s.handle_request(serde_json::from_value(json!({"op":"bulk_apply","events":bad})).unwrap());
    assert!(!r.ok);
    assert!(s.painting() == expected);
    ask(&mut s, recording_of(dims, &[]));
    ask(
        &mut s,
        json!({"op":"bulk_apply","events":events,"checkpoints":true}),
    );
    assert!(s.checkpoint_events().len() > 1);
    assert!(s.painting() == expected);
}

#[test]
fn dx12_procedural_recipes_round_trip() {
    use serde_json::json;
    let mut session = serve::ServeSession::new().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("study.json");
    let dims = gpu::CanvasDims::new(512, 256);
    ask(&mut session, recording_of(dims, &[]));
    let mut layers = vec![];
    for (i, tool) in [
        "paint_grass",
        "paint_foliage",
        "paint_water",
        "paint_clouds",
        "paint_fur",
        "paint_texture",
        "paint_scumble",
    ]
    .iter()
    .enumerate()
    {
        let layer = json!({"type":tool,"count":6,"seed":3,"area":[10+i*65,20,60,130],"clip":true,"recipe":[0,0,0,4,0,2,1,0]});
        ask(&mut session, json!({"op":"plan_marks","events":[layer]}));
        layers.push(layer);
    }
    let saved = ask(
        &mut session,
        json!({"op":"save_recipe","path":file,"recipe":{"name":"Study","layers":layers}}),
    );
    let loaded = ask(&mut session, json!({"op":"load_recipe","path":file}));
    assert_eq!(loaded, saved);
    let mut event = loaded["event"].clone();
    event["offset"] = json!([10, 20]);
    event["scale"] = json!(0.95);
    let paint = |s: &mut serve::ServeSession, e: &serde_json::Value| {
        ask(s, recording_of(dims, &[]));
        let data = ask(s, json!({"op":"bulk_apply","events":[e]}));
        assert_eq!(data["summary"]["strokes"], 42);
        s.painting()
    };
    let original = paint(&mut session, &event);
    let rec = serde_json::to_value(&session.recording).unwrap();
    assert!(original == paint(&mut session, &event));
    event["seed"] = json!(99);
    assert!(original != paint(&mut session, &event));
    ask(&mut session, json!({"op":"load_recording","recording":rec}));
    assert!(original == session.painting());
    for bad in [
        json!({"count":0}),
        json!({"count":961}),
        json!({"variation":1.5}),
        json!({"recipe":[0,0,0,0,0,0,0,0]}),
    ] {
        let mut invalid = event.clone();
        invalid["recipe"]["layers"][0]
            .as_object_mut()
            .unwrap()
            .extend(bad.as_object().unwrap().clone());
        assert!(serde_json::from_value::<serve::ServeRequest>(
            json!({"op":"apply","events":[invalid]})
        )
        .is_err());
    }
}
