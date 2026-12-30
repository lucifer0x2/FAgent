//! The design's colors and type, on top of egui's light style. The design has one theme, so the
//! app stays light whatever the system uses.
use egui::{Color32, Context, CornerRadius, FontId, Shadow, Stroke, TextStyle, Theme, Visuals};

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// Text sizes, each a point below the design's: titles of cards and what stands alone, everything
/// else, and notes. Only the large headings of the library and the settings have their own.
pub const LARGE: f32 = 14.0;
pub const TEXT: f32 = 13.0;
pub const SMALL: f32 = 12.0;

/// Titles, values and names.
pub const INK: Color32 = rgb(0x20232c);
/// Labels, secondary text and most icons.
pub const MUTED: Color32 = rgb(0x656d7c);
/// Counts and icons of items that are not in front.
pub const FAINT: Color32 = rgb(0x8d95a4);
/// Icons of layers and canvas controls.
pub const ICON: Color32 = rgb(0x4c5566);
/// Dividers.
pub const LINE: Color32 = rgb(0xe6e8ed);
/// Borders of text fields and outlined buttons.
pub const BORDER: Color32 = rgb(0xd6dbe3);
pub const CARD: Color32 = Color32::WHITE;
/// Behind the board, the library and the settings page.
pub const BOARD: Color32 = rgb(0xf1f3f6);
/// The dot grid on [`BOARD`].
pub const DOT: Color32 = rgb(0xd7dce3);
/// The tab in front, and hovered rows.
pub const TAB: Color32 = rgb(0xeff1f5);
/// Quiet buttons, disabled fields and the track of a segmented control.
pub const QUIET: Color32 = rgb(0xf1f3f6);
pub const ACCENT: Color32 = rgb(0x2866ec);
/// The outline of the node under the pointer: [`ACCENT`], much lighter.
pub const HOVER: Color32 = rgb(0x8fb1f7);
/// Selected rows and soft buttons.
pub const ACCENT_SOFT: Color32 = rgb(0xeaf1ff);
/// A switch that is off.
pub const OFF: Color32 = rgb(0xc1c7d1);
pub const OK: Color32 = rgb(0x23b778);
pub const OK_SOFT: Color32 = rgb(0xd8f6e9);
/// A lost connection that is being retried.
pub const WARN: Color32 = rgb(0xe0982d);
pub const WARN_SOFT: Color32 = rgb(0xfdf0da);
pub const DANGER: Color32 = rgb(0xc93a3a);
pub const DANGER_SOFT: Color32 = rgb(0xfdecec);
/// Distances between nodes, paddings and gaps: no line from the frame, and nothing that went wrong.
pub const MEASURE: Color32 = rgb(0xe5154f);
/// Around popovers and the library's fields.
pub const OUTLINE: Color32 = rgb(0xdde1e8);

/// Corner radius of a floating card.
pub const CARD_RADIUS: u8 = 16;

/// The two shadows under a floating card, far one first. The design's blurs are 30 and 4;
/// egui's linear blur ends sooner than a Gaussian one, so it takes about 1.45 times as much.
pub fn card_shadows() -> [Shadow; 2] {
    [
        Shadow {
            offset: [0, 10],
            blur: 44,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0x22, 0x2d, 0x3e, 0x13),
        },
        Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0x1c, 0x26, 0x32, 0x0b),
        },
    ]
}

/// Under the segment in front of a segmented control (a blur of 3 in the design).
pub fn segment_shadow() -> Shadow {
    Shadow {
        offset: [0, 1],
        blur: 5,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0x22, 0x2d, 0x3e, 0x24),
    }
}

/// Under the thumb of a switch (a blur of 2 in the design).
pub fn thumb_shadow() -> Shadow {
    Shadow {
        offset: [0, 1],
        blur: 3,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0x1c, 0x26, 0x32, 0x26),
    }
}

/// Over the window under a question that has to be answered first.
pub fn scrim() -> Color32 {
    INK.gamma_multiply_u8(0x66)
}

/// The hairline around a floating card.
pub fn card_outline() -> Stroke {
    Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x15, 0x23, 0x2a, 0x0c))
}

pub fn install(context: &Context) {
    context.set_fonts(super::fonts::definitions());
    context.set_theme(Theme::Light);
    context.set_visuals_of(Theme::Light, visuals());
    // Cmd with + and - zooms the board. egui would scale the shell wherever no board takes them.
    context.options_mut(|options| options.zoom_with_keyboard = false);
    context.style_mut_of(Theme::Light, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        // Bars appear while the pointer is over the list, on top of its content.
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        // Lists stop at their ends. egui would pull them up to a third of the card further, and
        // hold them there while fingers rest on the trackpad.
        style.spacing.scroll.kinetic.rubber_band = false;
        for (text, font) in [
            (TextStyle::Body, FontId::proportional(TEXT)),
            (TextStyle::Button, super::fonts::bold(TEXT)),
            (TextStyle::Small, FontId::proportional(SMALL)),
            (TextStyle::Heading, super::fonts::bold(17.0)),
        ] {
            style.text_styles.insert(text, font);
        }
    });
}

fn visuals() -> Visuals {
    let mut visuals = Visuals::light();
    visuals.panel_fill = BOARD;
    visuals.window_fill = CARD;
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = card_outline();
    visuals.window_shadow = card_shadows()[0];
    visuals.popup_shadow = card_shadows()[0];
    visuals.extreme_bg_color = CARD;
    visuals.hyperlink_color = ACCENT;
    visuals.override_text_color = None;
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    let widgets = &mut visuals.widgets;
    for (widget, fill, border) in [
        (&mut widgets.noninteractive, CARD, LINE),
        (&mut widgets.inactive, QUIET, BORDER),
        (&mut widgets.hovered, TAB, BORDER),
        (&mut widgets.active, ACCENT_SOFT, ACCENT),
        (&mut widgets.open, TAB, BORDER),
    ] {
        widget.corner_radius = CornerRadius::same(9);
        widget.expansion = 0.0;
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, border);
        widget.fg_stroke = Stroke::new(1.0, INK);
    }
    visuals
}
