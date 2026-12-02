use egui::{Color32, Context, FontId, Frame, Stroke, TextStyle};

pub const INK: Color32 = Color32::from_rgb(14, 17, 22);
pub const PANEL: Color32 = Color32::from_rgb(23, 26, 31);
pub const CARD: Color32 = Color32::from_rgb(29, 32, 37);
pub const BRONZE: Color32 = Color32::from_rgb(115, 86, 57);
pub const TRIM: Color32 = Color32::from_rgb(71, 58, 44);
pub const TEXT: Color32 = Color32::from_rgb(238, 231, 217);
pub const MUTED: Color32 = Color32::from_rgb(175, 171, 161);
pub const TEAL: Color32 = Color32::from_rgb(103, 199, 182);
pub const TEAL_FILL: Color32 = Color32::from_rgb(28, 61, 62);

pub fn apply(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6., 5.);
    style.spacing.button_padding = egui::vec2(8., 4.);
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(17.));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.));
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1., BRONZE);
    v.extreme_bg_color = INK;
    v.faint_bg_color = CARD;
    v.selection.bg_fill = TEAL_FILL;
    v.selection.stroke = Stroke::new(1., TEAL);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1., TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., TRIM);
    for (widget, fill, edge) in [
        (&mut v.widgets.inactive, CARD, TRIM),
        (
            &mut v.widgets.hovered,
            Color32::from_rgb(44, 48, 51),
            BRONZE,
        ),
        (&mut v.widgets.active, TEAL_FILL, TEAL),
        (&mut v.widgets.open, TEAL_FILL, TEAL),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1., edge);
        widget.fg_stroke = Stroke::new(1., TEXT);
        widget.corner_radius = 5.into();
        widget.expansion = 0.;
    }
    style.visuals = v;
    ctx.set_style(style);
}

pub fn section() -> Frame {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1., BRONZE))
        .corner_radius(7)
        .inner_margin(8)
}
