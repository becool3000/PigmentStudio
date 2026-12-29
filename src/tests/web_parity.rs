use super::*;
use serde_json::json;

#[test]
#[ignore = "writes reference buffers for scripts/web-parity.ps1"]
fn dx12_web_parity() {
    let mut r = Rig::new();
    let mut w = workbench::Workbench::default();
    let dims = r.paint.dims;
    r.paint.neural_gloss = true;
    r.paint.lighting = w.lighting;
    let dir = std::path::Path::new("target/parity");
    std::fs::create_dir_all(dir).unwrap();
    let mut events = vec![];
    let mut c = vec![Command::Initialize];
    for (i, p) in cabinet::PIGMENTS.iter().enumerate() {
        c.push(Command::EquipRack(i, p.recipe));
    }
    let blue = cabinet::PIGMENTS
        .iter()
        .position(|p| p.id == "phthalo_blue")
        .unwrap();
    for _ in 0..2 {
        c.push(w.session.dip(
            Brush::Round,
            BrushService::DipRack(blue),
            Some(r.paint.rack_sheen[blue]),
        ));
    }
    let mut brush = Brush::Round;
    for (op, i) in [
        ("sample", 0),
        ("stroke", 1),
        ("sample", 1),
        ("empty_jar", 0),
        ("sample", 1),
        ("dip_jar", 0),
        ("stroke", 0),
        ("dry", 0),
        ("sample", 0),
        ("clear", 0),
        ("undo", 0),
    ]
    .into_iter()
    .chain((0..6).flat_map(|i| [("pick_brush", i), ("dip", i + 2), ("stroke", 0)]))
    {
        let surface = if i == 1 {
            Surface::Palette
        } else {
            Surface::Canvas
        };
        let mut event = json!([op, i]);
        match op {
            "pick_brush" => brush = Brush::ALL[i],
            "undo" => {
                assert!(w.undo());
                c.push(Command::Undo);
            }
            "sample" => {
                let full = r.has_paint(&c, surface, [200, 200]);
                c.clear();
                let slot = if full {
                    let slot = w.session.free_jar().unwrap();
                    w.remember(dims.max_history(), &mut c);
                    c.push(w.session.fill_jar(slot, surface, [200, 200]));
                    Some(slot)
                } else {
                    None
                };
                event = json!([op, i, slot]);
            }
            _ => {
                w.remember(dims.max_history(), &mut c);
                match op {
                    "stroke" => {
                        let tap = i == 1;
                        let sample = |x, t| Sample {
                            point: egui::pos2(x, 200.),
                            pressure: 0.8,
                            timestamp_ms: t,
                            angle: None,
                        };
                        let mut s = w.start_oil(
                            brush,
                            Source::Pen,
                            surface,
                            sample(200., 1),
                            true,
                            false,
                            dims,
                            &mut c,
                        );
                        if !tap {
                            s.extend(sample(285., 45), &mut c);
                        }
                        w.finish_oil(brush, s, &mut c);
                        event = json!([op, i, tap]);
                    }
                    "empty_jar" => c.push(w.session.empty_jar(i)),
                    "dip_jar" => c.push(w.session.dip(brush, BrushService::DipCustom(i), None)),
                    "dip" => c.push(w.session.dip(
                        brush,
                        BrushService::DipRack(i),
                        Some(r.paint.rack_sheen[i]),
                    )),
                    "dry" => c.push(Command::DryCanvas),
                    "clear" => c.push(Command::Clear(surface)),
                    _ => unreachable!(),
                }
            }
        }
        events.push(event);
        let mut e = r.device.create_command_encoder(&Default::default());
        r.paint.encode(&r.device, &r.queue, &mut e, &c);
        c.clear();
        r.queue.submit([e.finish()]);
        for _ in 0..r.paint.trim_history(256 << 20) {
            w.history.pop_front();
        }
    }
    let mut e = r.device.create_command_encoder(&Default::default());
    let part = |e: &mut wgpu::CommandEncoder, [x, y, width, height]: [u32; 4]| {
        r.paint
            .readback_region(&r.device, e, x, y, gpu::CanvasDims { width, height })
    };
    let buffers = [
        r.paint.readback_brush_state(&r.device, &mut e),
        r.paint.readback_custom_jars(&r.device, &mut e),
        r.paint
            .swatch_readback(&r.device, &mut e, Surface::Canvas, [200, 200]),
        r.paint
            .swatch_readback(&r.device, &mut e, Surface::Palette, [200, 200]),
        part(&mut e, dims.canvas_bounds()),
        part(&mut e, dims.palette_bounds()),
    ];
    r.queue.submit([e.finish()]);
    for (i, b) in buffers.iter().enumerate() {
        std::fs::write(dir.join(i.to_string()), pixels(b, &r.device)).unwrap();
    }
    std::fs::write(
        dir.join("case.json"),
        json!({"events":events,"depth":w.history.len(),"loads":gpu::BRUSH_LOAD_BYTES}).to_string(),
    )
    .unwrap();
}
