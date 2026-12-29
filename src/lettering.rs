//! Windows type layout. Store the rasterized stencil with each editable label so
//! replay on another machine doesn't depend on its installed fonts.
use crate::gpu::{CanvasDims, Command, Dab, MAX_COMMANDS};
use ab_glyph::{point, Font, FontVec, ScaleFont};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

type Mix = [f32; 8];
type Rect = [u32; 4];
const LIMIT: usize = 65536;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    pub text: String,
    pub font: String,
    pub size: f32,
    pub x: f32,
    pub y: f32,
    pub spacing: f32,
    pub align: String,
    pub angle: f32,
    pub recipe: Mix,
    pub outline: u32,
    pub outline_recipe: Mix,
    pub shadow: [i32; 2],
    pub shadow_recipe: Mix,
    pub relief: f32,
}
impl Default for Style {
    fn default() -> Self {
        let black = [0., 0., 0., 0., 0., 0., 0., 1.];
        Self {
            text: String::new(),
            font: "georgia.ttf".into(),
            size: 64.,
            x: 0.,
            y: 0.,
            spacing: 0.,
            align: "left".into(),
            angle: 0.,
            recipe: [0., 0., 0., 1., 0., 0., 0., 0.],
            outline: 0,
            outline_recipe: black,
            shadow: [0, 0],
            shadow_recipe: black,
            relief: 0.,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub style: Style,
    // Disjoint rectangles in fill, border and shadow order.
    masks: [Vec<Rect>; 3],
}
fn dirs() -> Vec<PathBuf> {
    let mut dirs =
        vec![
            PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()))
                .join("Fonts"),
        ];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
    }
    dirs
}
pub fn fonts() -> Vec<String> {
    let mut names = vec![];
    for dir in dirs() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".ttf") || lower.ends_with(".otf") {
                names.push(name);
            }
        }
    }
    names.sort_by_key(|s| s.to_ascii_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}
fn font(name: &str) -> Result<FontVec, String> {
    let file = fonts()
        .into_iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("Unknown font {name}. Choose a filename from list_fonts."))?;
    for dir in dirs() {
        let path = dir.join(&file);
        if path.metadata().is_ok_and(|m| m.len() <= 64 << 20) {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            return FontVec::try_from_vec(bytes).map_err(|_| format!("Unsupported font {name}"));
        }
    }
    Err("Font file unavailable or too large".into())
}
fn normalize(mut mix: Mix) -> Result<Mix, String> {
    let total = mix.iter().sum::<f32>();
    if !total.is_finite() || total < 1e-6 || mix.iter().any(|v| *v < 0.) {
        return Err("Use eight nonnegative pigment weights with positive total".into());
    }
    for v in &mut mix {
        *v /= total;
    }
    Ok(mix)
}
impl Style {
    fn validate(&self) -> Result<(), String> {
        if self.text.trim().is_empty()
            || self.text.chars().count() > 512
            || self.text.lines().count() > 32
        {
            return Err("Use 1-512 characters, up to 32 lines".into());
        }
        if !(4.0..=1024.).contains(&self.size)
            || self.spacing.abs() > 512.
            || self.angle.abs() > 360.
            || self.x.abs() > 32768.
            || self.y.abs() > 32768.
            || self.outline > 24
            || self.shadow.iter().any(|v| v.unsigned_abs() > 512)
            || !(0.0..=8.).contains(&self.relief)
        {
            return Err("Check size (4-1024), spacing, position, rotation, outline (0-24), shadow and relief (0-8)".into());
        }
        if !matches!(self.align.as_str(), "left" | "center" | "right") {
            return Err("align must be left, center or right".into());
        }
        for c in [self.recipe, self.outline_recipe, self.shadow_recipe] {
            normalize(c)?;
        }
        Ok(())
    }
    pub fn layout(&self, d: CanvasDims) -> Result<(Layer, serde_json::Value), String> {
        self.validate()?;
        let font = font(&self.font)?;
        let scaled = font.as_scaled(self.size);
        let (s, c) = self.angle.to_radians().sin_cos();
        let (w, h) = (d.width as usize, d.height as usize);
        let mut mask = vec![0u8; w * h];
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        let mut advance = 0f32;
        let mut clipped = false;
        let mut budget = 24_000_000usize;
        for (line, text) in self.text.lines().enumerate() {
            let mut glyphs = Vec::new();
            let mut pen = 0.;
            let mut last = None;
            for ch in text.chars() {
                let id = scaled.glyph_id(ch);
                if id.0 == 0 {
                    return Err(format!("Missing glyph for {ch:?} in {}", self.font));
                }
                if let Some(prev) = last {
                    pen += scaled.kern(prev, id) + self.spacing;
                }
                glyphs.push((id, pen));
                pen += scaled.h_advance(id);
                last = Some(id);
            }
            advance = advance.max(pen);
            let anchor = match self.align.as_str() {
                "center" => pen / 2.,
                "right" => pen,
                _ => 0.,
            };
            let baseline = scaled.ascent() + line as f32 * (scaled.height() + scaled.line_gap());
            for (id, x) in glyphs {
                let Some(outline) = font.outline_glyph(
                    id.with_scale_and_position(self.size, point(x - anchor, baseline)),
                ) else {
                    continue;
                };
                let b = outline.px_bounds();
                let (gw, gh) = (b.width() as usize, b.height() as usize);
                budget = budget
                    .checked_sub(gw.saturating_mul(gh))
                    .ok_or("Reduce lettering size or length")?;
                // Sample in destination space so rotated strokes cannot leave pinholes.
                let mut coverage = vec![0u8; gw * gh];
                outline.draw(|x, y, a| coverage[y as usize * gw + x as usize] = (a * 255.) as u8);
                let mut bx = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                for x in [b.min.x, b.max.x] {
                    for y in [b.min.y, b.max.y] {
                        let u = self.x + c * x - s * y;
                        let v = self.y + s * x + c * y;
                        bx[0] = bx[0].min(u.floor() as i32);
                        bx[1] = bx[1].min(v.floor() as i32);
                        bx[2] = bx[2].max(u.ceil() as i32);
                        bx[3] = bx[3].max(v.ceil() as i32);
                    }
                }
                budget = budget
                    .checked_sub((bx[2] - bx[0]) as usize * (bx[3] - bx[1]) as usize)
                    .ok_or("Reduce rotated text area")?;
                for v in bx[1]..bx[3] {
                    for u in bx[0]..bx[2] {
                        let (a, beta) = (u as f32 + 0.5 - self.x, v as f32 + 0.5 - self.y);
                        let x = (a * c + beta * s - b.min.x).floor() as i32 as usize;
                        let y = (beta * c - a * s - b.min.y).floor() as i32 as usize;
                        if x >= gw || y >= gh || coverage[y * gw + x] < 115 {
                            continue;
                        }
                        bounds[0] = bounds[0].min(u);
                        bounds[1] = bounds[1].min(v);
                        bounds[2] = bounds[2].max(u + 1);
                        bounds[3] = bounds[3].max(v + 1);
                        if (u as usize) < w && (v as usize) < h {
                            mask[v as usize * w + u as usize] = 1;
                        } else {
                            clipped = true;
                        }
                    }
                }
            }
        }
        if bounds[0] == i32::MAX {
            return Err("Text has no visible glyphs".into());
        }
        let r = self.outline as usize;
        if r > 0 {
            clipped |= bounds[0] < r as i32
                || bounds[1] < r as i32
                || bounds[2] + r as i32 > d.width as i32
                || bounds[3] + r as i32 > d.height as i32;
            // Separable dilation. Keep the original fill intact.
            let mut rows = vec![0u8; w * h];
            for i in 0..mask.len() {
                if mask[i] == 1 {
                    let x = i % w;
                    rows[i - r.min(x)..=i + r.min(w - x - 1)].fill(2);
                }
            }
            for i in 0..rows.len() {
                if rows[i] == 0 {
                    continue;
                }
                let y = i / w;
                for j in y.saturating_sub(r)..=(y + r).min(h - 1) {
                    if mask[j * w + i % w] == 0 {
                        mask[j * w + i % w] = 2;
                    }
                }
            }
        }
        let [dx, dy] = self.shadow;
        if [dx, dy] != [0, 0] {
            for i in 0..mask.len() {
                if matches!(mask[i], 1 | 2) {
                    let x = (i % w) as i32 + dx;
                    let y = (i / w) as i32 + dy;
                    if (x as usize) < w && (y as usize) < h {
                        let dst = &mut mask[y as usize * w + x as usize];
                        if *dst == 0 {
                            *dst = 3;
                        }
                    } else {
                        clipped = true;
                    }
                }
            }
        }
        let mut masks: [Vec<Rect>; 3] = Default::default();
        let mut count = 0;
        for (y, row) in mask.chunks(w).enumerate() {
            let mut x = 0;
            while x < w {
                let start = x;
                let k = row[x];
                x += 1;
                while x < w && row[x] == k {
                    x += 1;
                }
                if k == 0 {
                    continue;
                }
                count += 1;
                if count > LIMIT {
                    return Err("Too many spans. Split the text into smaller labels.".into());
                }
                masks[k as usize - 1].push([start as u32, y as u32, (x - start) as u32, 1]);
            }
        }
        let report = serde_json::json!({"ink_bounds":bounds,"advance":advance,"clipped":clipped,"spans":count});
        Ok((
            Layer {
                style: self.clone(),
                masks,
            },
            report,
        ))
    }
}
impl Layer {
    pub fn save_mask(&self, d: CanvasDims, path: &std::path::Path) -> Result<(), String> {
        let mut rgba = vec![0; d.width as usize * d.height as usize * 4];
        for p in rgba.chunks_exact_mut(4) {
            p[3] = 255;
        }
        for &[x, y, w, _] in &self.masks[0] {
            let start = ((y * d.width + x) * 4) as usize;
            rgba[start..start + 4 * w as usize].fill(255);
        }
        crate::gpu::write_png_sized(path, &rgba, d, true)
    }
    pub fn compile(
        &self,
        d: CanvasDims,
        cmds: &mut Vec<Command>,
        mut flush: impl FnMut(&mut Vec<Command>),
    ) -> Result<(), String> {
        let st = &self.style;
        st.validate()?;
        if self.masks[0].is_empty() || self.masks.iter().map(Vec::len).sum::<usize>() > LIMIT {
            return Err("Empty or oversized lettering stencil".into());
        }
        let mut used = vec![0u32; d.height as usize];
        for (index, spans) in self.masks.iter().enumerate() {
            let mix = normalize([st.recipe, st.outline_recipe, st.shadow_recipe][index])?;
            let mut prev = None;
            for &[x, y, w, h] in spans {
                if h != 1
                    || w == 0
                    || y >= d.height
                    || x >= d.width
                    || w > d.width - x
                    || prev.is_some_and(|p| (y, x) < p)
                {
                    return Err("Invalid lettering stencil bounds or order".into());
                }
                prev = Some((y, x + w));
                used[y as usize] += w;
                if used[y as usize] > d.width {
                    return Err("Oversized lettering row".into());
                }
                cmds.push(Command::Dab(Dab::lettering(
                    [x, y, w, h],
                    mix,
                    if index == 0 { st.relief } else { 0. },
                    st.angle.to_radians(),
                )));
                if cmds.len() >= MAX_COMMANDS {
                    flush(cmds);
                }
            }
        }
        Ok(())
    }
}

use crate::recording::RecordedEvent;
struct Pending {
    result: std::sync::mpsc::Receiver<Result<(Layer, serde_json::Value), String>>,
    measure: bool,
    dims: CanvasDims,
    event_count: usize,
}

#[derive(Default)]
pub struct Editor {
    pub open: bool,
    fonts: Vec<String>,
    style: Style,
    target: Option<usize>,
    pending: Option<Pending>,
    message: String,
}

impl crate::Studio {
    pub(super) fn lettering_ui(&mut self, ctx: &egui::Context) {
        if !self.lettering.open {
            self.lettering.pending = None;
            return;
        }
        let mut e = std::mem::take(&mut self.lettering);
        if e.fonts.is_empty() {
            e.fonts = fonts();
        }
        let can_apply = !self.document_action_busy()
            && !self.move_tool.is_busy()
            && !self.restoring_undo
            && self.replay_queue.is_empty()
            && self.commands.is_empty()
            && self.paint.layers.active == crate::gpu::ActiveLayer::Paint;
        let mut apply = false;
        let mut measure = false;
        egui::Window::new("Lettering")
            .open(&mut e.open)
            .default_width(330.)
            .vscroll(true)
            .show(ctx, |ui| {
                if e.pending.is_some() {
                    ui.spinner();
                    ui.label("Preparing lettering...");
                    ui.disable();
                }
                let s = &mut e.style;
                egui::ComboBox::from_label("Label")
                    .selected_text(e.target.map_or("New".into(), |n| format!("Event {n}")))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut e.target, None, "New (keep settings)");
                        for (index, event) in self.recording.events.iter().enumerate() {
                            if let RecordedEvent::Lettering { layer } = event {
                                if ui
                                    .selectable_value(
                                        &mut e.target,
                                        Some(index),
                                        format!(
                                            "{index}  {}",
                                            layer.style.text.chars().take(20).collect::<String>()
                                        ),
                                    )
                                    .clicked()
                                {
                                    *s = layer.style.clone();
                                }
                            }
                        }
                    });
                ui.text_edit_multiline(&mut s.text);
                egui::ComboBox::from_label("Font")
                    .selected_text(&s.font)
                    .show_ui(ui, |ui| {
                        for f in &e.fonts {
                            ui.selectable_value(&mut s.font, f.clone(), f);
                        }
                    });
                ui.horizontal(|ui| {
                    for align in ["left", "center", "right"] {
                        ui.selectable_value(&mut s.align, align.into(), align);
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut s.x).prefix("X "));
                    ui.add(egui::DragValue::new(&mut s.y).prefix("Y "));
                    ui.add(
                        egui::DragValue::new(&mut s.angle)
                            .range(-360.0..=360.)
                            .suffix("°"),
                    );
                });
                ui.add(
                    egui::Slider::new(&mut s.size, 4.0..=1024.)
                        .logarithmic(true)
                        .text("Size"),
                );
                ui.add(
                    egui::DragValue::new(&mut s.spacing)
                        .prefix("Spacing ")
                        .speed(0.25),
                );
                ui.add(egui::Slider::new(&mut s.relief, 0.0..=8.).text("Relief"));
                ui.small("Zero gives an even stencil. Raise for painted ridges.");
                ui.add(egui::Slider::new(&mut s.outline, 0..=24).text("Outline"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut s.shadow[0]).prefix("Shadow X "));
                    ui.add(egui::DragValue::new(&mut s.shadow[1]).prefix("Y "));
                });
                for (name, mix) in [
                    ("Fill", &mut s.recipe),
                    ("Outline", &mut s.outline_recipe),
                    ("Shadow", &mut s.shadow_recipe),
                ] {
                    ui.collapsing(format!("{name} pigment parts"), |ui| {
                        for (weight, label) in mix.iter_mut().zip([
                            "Yellow",
                            "Phthalo blue",
                            "Magenta",
                            "White",
                            "Ultramarine",
                            "Sienna",
                            "Red",
                            "Black",
                        ]) {
                            ui.add(
                                egui::DragValue::new(weight)
                                    .range(0.0..=1000.)
                                    .speed(0.1)
                                    .prefix(format!("{label} ")),
                            );
                        }
                    });
                }
                ui.horizontal(|ui| {
                    measure = ui.button("Measure").clicked();
                    apply = ui
                        .add_enabled(
                            can_apply,
                            egui::Button::new(if e.target.is_some() {
                                "Update label"
                            } else {
                                "Place label"
                            }),
                        )
                        .clicked();
                });
                ui.label(&e.message);
            });
        if !e.open {
            e.pending = None;
            self.lettering = e;
            return;
        }
        if apply || measure {
            let dims = self.paint.dims;
            let style = e.style.clone();
            let (send, result) = std::sync::mpsc::channel();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = send.send(style.layout(dims));
                repaint.request_repaint();
            });
            e.pending = Some(Pending {
                result,
                measure,
                dims,
                event_count: self.recording.events.len(),
            });
        }
        if let Some(job) = e.pending.take() {
            use std::sync::mpsc::TryRecvError;
            let prepared = match job.result.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Disconnected) => Err("Lettering layout failed.".into()),
                Err(TryRecvError::Empty) => {
                    e.pending = Some(job);
                    self.lettering = e;
                    return;
                }
            };
            let result = (|| -> Result<String, String> {
                let (layer, info) = prepared?;
                if job.measure {
                    return Ok(format!(
                        "Ink bounds {}  Clipped {}",
                        info["ink_bounds"], info["clipped"]
                    ));
                }
                if !can_apply
                    || job.dims != self.paint.dims
                    || job.event_count != self.recording.events.len()
                {
                    return Err("Canvas changed. Check placement and try again.".into());
                }
                let event = RecordedEvent::Lettering {
                    layer: Box::new(layer),
                };
                self.check_plate_events(std::slice::from_ref(&event))?;
                self.end_stroke();
                let cmds = crate::recording::compile_events_dims(
                    std::slice::from_ref(&event),
                    &mut self.paint.tile.clone(),
                    None,
                    self.paint.dims,
                )?;
                if let Some(index) = e.target {
                    if !matches!(
                        self.recording.events.get(index),
                        Some(RecordedEvent::Lettering { .. })
                    ) {
                        return Err("Select the label again.".into());
                    }
                    self.start_change(vec![(index, event)])?;
                    return Ok("Replaying label change...".into());
                }
                self.snapshot_with_label(Some("lettering"));
                e.target = Some(self.recording.events.len());
                self.recording.events.push(event);
                self.commands.extend(cmds);
                Ok("Placed. Choose New to add another label.".into())
            })();
            e.message = result.unwrap_or_else(|err| err);
        }
        self.lettering = e;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lettering_layout_checks() {
        let mut style = Style {
            text: "Oil".into(),
            ..Default::default()
        };
        style.recipe = [0.; 8];
        assert!(style.validate().is_err());
        style.recipe[2] = 1.;
        style.outline = 25;
        assert!(style.validate().is_err());
        style.outline = 2;
        style.font = "../outside.ttf".into();
        assert!(style.layout(CanvasDims::new(128, 128)).is_err());
    }
    #[test]
    #[cfg(windows)]
    fn lettering_stencil_is_disjoint_and_replay_does_not_need_font() {
        let d = CanvasDims::new(384, 256);
        let style = Style {
            text: "AV\nOil".into(),
            x: 192.,
            y: 26.,
            angle: 15.,
            align: "center".into(),
            outline: 2,
            shadow: [6, 6],
            ..Default::default()
        };
        let (mut layer, report) = style.layout(d).unwrap();
        assert_eq!(report["clipped"], false);
        let mut used = std::collections::HashSet::new();
        for spans in &layer.masks {
            assert!(!spans.is_empty());
            for &[x, y, w, _] in spans {
                for u in x..x + w {
                    assert!(used.insert((u, y)));
                }
            }
        }
        layer.style.font = "missing.ttf".into();
        let mut cmds = Vec::new();
        layer.compile(d, &mut cmds, |_| {}).unwrap();
        assert_eq!(report["spans"], cmds.len());
        layer.masks[0][0][2] = u32::MAX;
        assert!(layer.compile(d, &mut cmds, |_| {}).is_err());
    }
}
