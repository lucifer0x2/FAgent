//! Colors, spacing and fonts on top of egui's own light and dark styles; the theme follows the
//! system.
use egui::{Color32, Context, CornerRadius, FontId, Stroke, TextStyle, Theme, Visuals};

/// The web viewer's accent (`--blue` in `web/src/styles.css`).
pub const ACCENT: Color32 = Color32::from_rgb(0x12, 0x67, 0xd6);
pub const DANGER: Color32 = Color32::from_rgb(0xd1, 0x34, 0x38);
pub const OK: Color32 = Color32::from_rgb(0x1a, 0x8f, 0x5a);

pub fn install(context: &Context) {
    context.set_fonts(super::fonts::definitions());
    for (theme, visuals) in [(Theme::Light, light()), (Theme::Dark, dark())] {
        context.set_visuals_of(theme, visuals);
        context.style_mut_of(theme, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(10.0, 4.0);
            style.spacing.interact_size.y = 26.0;
            for (text, size) in [
                (TextStyle::Body, 13.0),
                (TextStyle::Button, 13.0),
                (TextStyle::Small, 11.0),
                (TextStyle::Heading, 18.0),
            ] {
                style.text_styles.insert(text, FontId::proportional(size));
            }
        });
    }
}

fn light() -> Visuals {
    let mut visuals = Visuals::light();
    visuals.panel_fill = Color32::from_rgb(0xfb, 0xfc, 0xfd);
    visuals.window_fill = Color32::WHITE;
    // Text fields: egui's white would vanish on these panels.
    visuals.extreme_bg_color = Color32::from_rgb(0xed, 0xf0, 0xf4);
    shape(&mut visuals, Color32::from_rgb(0xd9, 0xe8, 0xfc), ACCENT);
    visuals.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0, Color32::from_rgb(0xe4, 0xe7, 0xeb));
    visuals
}

fn dark() -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(0x1b, 0x1e, 0x24);
    visuals.window_fill = Color32::from_rgb(0x22, 0x26, 0x2d);
    let light_accent = Color32::from_rgb(0x8a, 0xbc, 0xff);
    shape(
        &mut visuals,
        Color32::from_rgb(0x1f, 0x3d, 0x66),
        light_accent,
    );
    visuals.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0, Color32::from_rgb(0x31, 0x36, 0x3f));
    visuals
}

fn shape(visuals: &mut Visuals, selection: Color32, accent: Color32) {
    visuals.selection.bg_fill = selection;
    visuals.selection.stroke = Stroke::new(1.0, accent);
    visuals.hyperlink_color = accent;
    let radius = CornerRadius::same(5);
    let widgets = &mut visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
}

/// The board's own background; frames are white with a soft shadow in both themes.
pub fn board_background(visuals: &Visuals) -> Color32 {
    if visuals.dark_mode {
        Color32::from_rgb(0x12, 0x15, 0x1a)
    } else {
        Color32::from_rgb(0xe9, 0xed, 0xf2)
    }
}
