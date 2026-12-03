use crate::gpu::{self, Brush};
use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId};

pub fn fill_jar_button(ui: &mut egui::Ui, selected: bool) -> egui::Response {
    let mut label = egui::text::LayoutJob::default();
    label.append(
        "Fill Jar",
        18.,
        egui::TextFormat {
            font_id: egui::TextStyle::Button.resolve(ui.style()),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        },
    );
    let response = ui.selectable_label(selected, label);
    if ui.is_rect_visible(response.rect) {
        let x = response.rect.left() + ui.spacing().button_padding.x;
        let y = response.rect.center().y - 7.;
        let point = |dx, dy| pos2(x + dx, y + dy);
        let color = ui
            .style()
            .interact_selectable(&response, selected)
            .text_color();
        let painter = ui.painter();
        let edge = Stroke::new(1.1, color);
        // The outlined glass stem meets the filled rubber bulb at the collar.
        painter.add(Shape::closed_line(
            [(7., 4.5), (10., 7.5), (5., 12.5), (2., 13.5), (2., 10.5)]
                .map(|(x, y)| point(x, y))
                .to_vec(),
            edge,
        ));
        painter.line_segment([point(6., 3.5), point(11., 8.5)], edge);
        painter.line_segment([point(9., 5.5), point(12., 2.5)], Stroke::new(3.5, color));
        painter.circle_filled(point(12., 2.5), 1.75, color);
    }
    response
}

pub fn jar(painter: &Painter, rect: Rect, texture: TextureId, uv: Rect) {
    if !painter.clip_rect().intersects(rect) {
        return;
    }

    let point = |x, y| {
        pos2(
            rect.left() + rect.width() * x / 40.,
            rect.top() + rect.height() * y / 36.,
        )
    };
    let area = |x0, y0, x1, y1| Rect::from_min_max(point(x0, y0), point(x1, y1));
    let scale = rect.width() / 40.;

    painter.rect_filled(area(5., 31., 35., 35.), 2. * scale, Color32::from_gray(17));
    let glass = area(3., 9., 37., 33.);
    painter.rect_filled(glass, 4. * scale, Color32::from_rgb(56, 57, 57));
    painter.rect_stroke(
        glass,
        4. * scale,
        Stroke::new(scale, Color32::from_rgb(113, 119, 116)),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [point(5.5, 14.), point(5.5, 28.)],
        Stroke::new(scale, Color32::from_rgb(145, 150, 143)),
    );
    painter.line_segment(
        [point(8., 31.), point(32., 31.)],
        Stroke::new(scale, Color32::from_rgb(96, 99, 95)),
    );

    // Keep the colour face flat and leave reflections on the glass around it.
    painter.rect_filled(area(7., 12., 34., 30.), 1. * scale, Color32::from_gray(23));
    let face = area(8., 13., 33., 29.);
    painter.image(texture, face, uv, Color32::WHITE);

    let lid = area(6., 2., 34., 10.5);
    painter.rect_filled(lid, 2. * scale, Color32::from_rgb(49, 48, 46));
    painter.rect_stroke(
        lid,
        2. * scale,
        Stroke::new(scale, Color32::from_rgb(109, 103, 93)),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [point(9., 4.), point(31., 4.)],
        Stroke::new(scale, Color32::from_rgb(124, 115, 100)),
    );
    for x in [11., 15.5, 20., 24.5, 29.] {
        painter.line_segment(
            [point(x, 5.5), point(x, 8.5)],
            Stroke::new(scale, Color32::from_rgb(83, 79, 71)),
        );
    }
}

pub fn pigment_swatch(painter: &Painter, rect: Rect, color: Color32) {
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    painter.rect_filled(rect, 4., color);
    let point = |x, y| {
        pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        )
    };
    // Low-contrast bristle marks keep the spectral color readable.
    for (x, y, end_x, end_y) in [
        (0.10, 0.68, 0.56, 0.16),
        (0.16, 0.82, 0.73, 0.16),
        (0.34, 0.87, 0.87, 0.26),
        (0.52, 0.86, 0.92, 0.39),
    ] {
        painter.line_segment(
            [point(x, y), point(end_x, end_y)],
            Stroke::new(0.7, Color32::from_white_alpha(32)),
        );
    }
    painter.rect_stroke(
        rect,
        4.,
        Stroke::new(1., Color32::from_white_alpha(46)),
        StrokeKind::Inside,
    );
}

pub fn window_icon() -> Option<winit::window::Icon> {
    let decoder = png::Decoder::new(&include_bytes!("assets/pigment-studio-icon.png")[..]);
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(info.buffer_size());
    winit::window::Icon::from_rgba(rgba, info.width, info.height).ok()
}

pub fn wordmark(ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(egui::vec2(27., 23.), egui::Sense::hover());
        let point = |x, y| mark.min + egui::vec2(x, y);
        for (offset, colors) in [
            (
                0.,
                [
                    Color32::from_rgb(155, 62, 149),
                    Color32::from_rgb(251, 163, 65),
                ],
            ),
            (
                7.,
                [
                    Color32::from_rgb(39, 93, 174),
                    Color32::from_rgb(71, 192, 174),
                ],
            ),
        ] {
            let points = [
                point(1. + offset, 21.),
                point(5. + offset, 11.),
                point(19. + offset, 2.),
                point(14. + offset, 11.),
            ];
            let mut mesh = egui::Mesh::default();
            for (i, pos) in points.into_iter().enumerate() {
                mesh.colored_vertex(pos, if i < 2 { colors[0] } else { colors[1] });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(Shape::mesh(mesh));
        }
        ui.label(
            egui::RichText::new("Pigment Studio")
                .size(18.)
                .strong()
                .italics()
                .color(crate::studio_style::TEXT),
        );
    });
}

fn shaded_profile(painter: &Painter, outline: &[Pos2], base: Color32) {
    let bounds = Rect::from_points(outline);
    let mid = bounds.center();
    let mut mesh = egui::Mesh::default();
    let shade = |factor: f32| {
        let [r, g, b, _] = base.to_array();
        let channel = |value| (f32::from(value) * factor).min(255.) as u8;
        Color32::from_rgb(channel(r), channel(g), channel(b))
    };
    mesh.colored_vertex(mid - egui::vec2(0., bounds.height() * 0.15), shade(1.22));
    for (index, &point) in outline.iter().enumerate() {
        mesh.colored_vertex(point, shade(if point.y < mid.y { 0.91 } else { 0.60 }));
        mesh.add_triangle(
            0,
            index as u32 + 1,
            (index + 1) as u32 % outline.len() as u32 + 1,
        );
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(
        outline.to_vec(),
        Stroke::new(0.6, shade(0.48)),
    ));
}

pub fn rag(
    painter: &Painter,
    rect: Rect,
    texture: TextureId,
    dims: gpu::CanvasDims,
    stain: Option<egui::Vec2>,
) {
    painter.rect_filled(rect, 4., Color32::from_rgb(132, 115, 99));
    let cloth = painter.with_clip_rect(rect.shrink(2.));
    let stitch = Stroke::new(0.6, Color32::from_white_alpha(26));
    for row in 1..6 {
        let y = rect.top() + row as f32 * 4.;
        cloth.line_segment([pos2(rect.left(), y), pos2(rect.right(), y + 0.8)], stitch);
    }
    if let Some(direction) = stain {
        let across = egui::vec2(-direction.y, direction.x);
        let [x, y, _, _] = dims.rag_stain();
        for (lane, offset, length) in [(0, -3.7, 9.5), (1, 0., 11.), (2, 3.7, 10.)] {
            let uv = gpu::atlas_uv_dims([x + lane, y, 1, 1], dims).center();
            let center = rect.center() + across * offset;
            let mut mesh = egui::Mesh::with_texture(texture);
            for (along, edge, alpha) in [
                (-length, -1.0, 25),
                (-2., -2.5, 225),
                (length, -0.8, 55),
                (length - 2., 1.4, 45),
                (1., 2.4, 215),
                (-length + 2., 1.0, 30),
            ] {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: center + direction * along + across * edge,
                    uv,
                    color: Color32::from_white_alpha(alpha),
                });
            }
            for (a, b, c) in [(0, 1, 4), (0, 4, 5), (1, 2, 4), (2, 3, 4)] {
                mesh.add_triangle(a, b, c);
            }
            cloth.add(Shape::mesh(mesh));
        }
    }
    painter.rect_stroke(
        rect,
        4.,
        Stroke::new(1., Color32::from_rgb(157, 132, 99)),
        StrokeKind::Inside,
    );
}

pub fn brush(
    painter: &Painter,
    origin: Pos2,
    brush: Brush,
    texture: TextureId,
    dims: gpu::CanvasDims,
    load: f32,
) {
    let point = |x, y| origin + egui::vec2(x * 1.20, y);
    let polygon =
        |points: &[(f32, f32)]| points.iter().map(|&(x, y)| point(x, y)).collect::<Vec<_>>();
    let handle = polygon(&[
        (2., 12.),
        (7., 10.5),
        (22., 11.),
        (31., 12.),
        (31., 18.),
        (16., 19.),
        (6., 18.7),
        (2., 17.),
        (1., 15.),
    ]);
    shaded_profile(painter, &handle, Color32::from_rgb(141, 85, 43));
    for (y, length, alpha) in [(12.6, 20., 105), (14.1, 24., 54), (16.7, 23., 45)] {
        painter.line_segment(
            [point(4., y + 0.55), point(length, y)],
            Stroke::new(0.55, Color32::from_white_alpha(alpha)),
        );
    }

    let (outline, material): (&[(f32, f32)], Color32) = match brush {
        Brush::Round => (
            &[
                (32., 10.8),
                (39., 9.7),
                (45., 10.),
                (51., 11.4),
                (60., 14.9),
                (51., 18.5),
                (44., 20.),
                (38., 20.2),
                (32., 19.3),
            ],
            Color32::from_rgb(171, 128, 86),
        ),
        Brush::Flat => (
            &[
                (32., 9.5),
                (53., 7.7),
                (58., 8.),
                (58., 22.),
                (53., 22.3),
                (32., 20.5),
            ],
            Color32::from_rgb(193, 159, 114),
        ),
        Brush::Filbert => (
            &[
                (32., 9.),
                (48., 8.),
                (53., 8.7),
                (57., 11.),
                (59., 15.),
                (57., 19.),
                (53., 21.3),
                (48., 22.),
                (32., 21.),
            ],
            Color32::from_rgb(183, 136, 91),
        ),
        Brush::Fan => (
            &[
                (32., 11.5),
                (53., 2.5),
                (57., 5.3),
                (59.5, 9.6),
                (60.5, 15.),
                (59.5, 20.4),
                (57., 24.7),
                (53., 27.5),
                (32., 18.5),
            ],
            Color32::from_rgb(188, 151, 107),
        ),
        Brush::PaletteKnife => (
            &[
                (35., 12.),
                (46., 7.5),
                (54., 7.),
                (60., 9.5),
                (57.5, 13.),
                (48., 19.8),
                (37., 21.),
                (34., 18.),
            ],
            Color32::from_rgb(154, 168, 174),
        ),
        Brush::SoftMop => (
            &[
                (32., 10.),
                (39., 5.7),
                (46., 4.6),
                (52., 6.),
                (56., 9.8),
                (57., 15.),
                (56., 20.2),
                (52., 24.),
                (46., 25.4),
                (39., 24.3),
                (32., 20.),
            ],
            Color32::from_rgb(222, 215, 194),
        ),
    };
    let tip: Vec<Pos2> = polygon(outline);
    shaded_profile(painter, &tip, material);

    if brush == Brush::PaletteKnife {
        painter.line_segment(
            [point(37., 13.), point(55., 8.9)],
            Stroke::new(0.9_f32, Color32::from_gray(218)),
        );
        painter.line_segment(
            [point(27., 15.), point(36.5, 17.5)],
            Stroke::new(3.0_f32, Color32::from_rgb(106, 120, 126)),
        );
        painter.line_segment(
            [point(27., 14.6), point(36.5, 16.9)],
            Stroke::new(0.9_f32, Color32::from_gray(199)),
        );
    } else {
        let base_y = outline[0].1;
        // Each strand ends inside its own profile. The fan spreads while the
        // round and filbert gather into a point and a curved edge respectively.
        let (spread, end_x, taper) = match brush {
            Brush::Round => (3.3, 59., 8.),
            Brush::Flat => (6.1, 57.5, 0.),
            Brush::Filbert => (6.0, 58., 6.),
            Brush::Fan => (10.8, 60., 6.),
            Brush::SoftMop => (9.0, 56.6, 10.),
            Brush::PaletteKnife => unreachable!(),
        };
        for index in 0..11 {
            let offset = (index as f32 - 5.) / 5.;
            let x = end_x - taper * offset.powi(2);
            let dy = offset * spread;
            let tone = if index % 3 == 0 {
                Color32::from_black_alpha(102)
            } else {
                Color32::from_white_alpha(72)
            };
            let strand_start = if brush == Brush::Fan {
                38. + 4. * offset.abs()
            } else {
                34.
            };
            painter.add(Shape::line(
                vec![
                    point(strand_start, 15. + offset * 2.9),
                    point((strand_start + x) * 0.5, 15. + dy * 0.78),
                    point(x, 15. + dy),
                ],
                Stroke::new(0.46, tone),
            ));
        }
        let ferrule = [
            point(23., 11.3),
            point(34., base_y - 0.7),
            point(34., 30.7 - base_y),
            point(23., 19.),
        ];
        let metal = if matches!(brush, Brush::Round | Brush::Fan | Brush::SoftMop) {
            Color32::from_rgb(181, 127, 64)
        } else {
            Color32::from_rgb(156, 165, 166)
        };
        shaded_profile(painter, &ferrule, metal);
        painter.line_segment(
            [point(24., 13.), point(33.4, 12.5)],
            Stroke::new(0.85, Color32::from_white_alpha(156)),
        );
        for x in [25., 32.6] {
            painter.line_segment(
                [point(x, 11.6), point(x, 18.8)],
                Stroke::new(0.55, Color32::from_black_alpha(116)),
            );
        }
    }

    if load > 0.005 {
        paint_on_tip(painter, &tip, brush, texture, dims, load.clamp(0., 1.));
    }
}

fn paint_on_tip(
    painter: &Painter,
    tip: &[Pos2],
    brush: Brush,
    texture: TextureId,
    dims: gpu::CanvasDims,
    load: f32,
) {
    let bounds = Rect::from_points(tip);
    let lanes = brush.load_lanes();
    let lane_height = bounds.height() / lanes.len() as f32;
    let center = bounds.center();
    let painted_width = (bounds.width() * load).max(1.5);

    // Clip each live pigment sample to its lane and to the tip silhouette.
    for (index, lane) in lanes.enumerate() {
        let top = bounds.top() + index as f32 * lane_height;
        let clip = Rect::from_min_max(
            pos2(bounds.right() - painted_width, top),
            pos2(bounds.right(), top + lane_height),
        );
        let uv = gpu::atlas_uv_dims([512 + lane, dims.height, 1, 1], dims).center();
        let [x, y, width, _] = dims.flat_load_meters();
        let flat_uv = gpu::atlas_uv_dims([x, y + index as u32, width, 1], dims);
        let mut mesh = egui::Mesh::with_texture(texture);
        mesh.vertices
            .extend(tip.iter().map(|&point| egui::epaint::Vertex {
                pos: center + (point - center) * 0.95,
                uv: if brush == Brush::Flat {
                    let fraction = (bounds.right() - point.x) / bounds.width();
                    pos2(egui::lerp(flat_uv.x_range(), fraction), flat_uv.center().y)
                } else {
                    uv
                },
                color: Color32::WHITE,
            }));
        for index in 1..tip.len() as u32 - 1 {
            mesh.add_triangle(0, index, index + 1);
        }
        painter.with_clip_rect(clip).add(Shape::mesh(mesh));
    }
}
