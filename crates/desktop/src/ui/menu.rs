//! The rows of a menu, painted at exact places on a card of its own.
use super::{icons::Icon, press, theme, widgets};
use egui::{pos2, vec2, Align, Rect, Role, Ui, UiBuilder, WidgetInfo};

/// Around the rows.
pub const PADDING: f32 = 6.0;
pub const ROW: f32 = 32.0;

const GLYPH: f32 = 16.0;

#[derive(Default)]
pub struct Row<'a> {
    pub name: &'a str,
    /// Tells it from another one of the same name.
    pub index: usize,
    pub icon: Option<Icon>,
    /// The key that does the same.
    pub key: &'a str,
    /// For a choice among rows.
    pub on: Option<bool>,
    /// Why it cannot be used now.
    pub disabled: Option<&'a str>,
}

impl Row<'_> {
    /// True when it was chosen, which also closes the menu.
    pub fn show(self, ui: &mut Ui, rect: Rect) -> bool {
        let is_enabled = self.disabled.is_none();
        let salt = ("menu row", self.index, self.name);
        // It takes no room in the layout of the menu, which has a size of its own.
        let mut ui = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect));
        if !is_enabled {
            ui.disable();
        }
        let response = widgets::hit(&ui, rect, salt, Role::Button, self.name);
        if let Some(on) = self.on {
            let info = || WidgetInfo::selected(Role::RadioButton, is_enabled, on, self.name);
            response.widget_info(info);
        }
        self.paint(&ui, rect, response.hovered() && is_enabled);
        match self.disabled {
            Some(why) => {
                response.on_disabled_hover_text(why);
                false
            }
            None => {
                let is_chosen = press::clicked(&ui, &response);
                // A click closes the menu by itself, a key does not.
                if is_chosen {
                    ui.close();
                }
                is_chosen
            }
        }
    }

    fn paint(&self, ui: &Ui, rect: Rect, is_hovered: bool) {
        let painter = ui.painter();
        let on = self.on == Some(true);
        if on {
            painter.rect_filled(rect, 8.0, theme::ACCENT_SOFT);
            let dot = pos2(rect.right() - 13.0, rect.center().y);
            painter.circle_filled(dot, 3.0, theme::ACCENT);
        } else if is_hovered {
            painter.rect_filled(rect, 8.0, theme::TAB);
        }
        let style = if on {
            widgets::bold(theme::TEXT, theme::ACCENT)
        } else {
            widgets::regular(theme::TEXT, theme::INK)
        };
        let mut text = rect.shrink2(vec2(10.0, 0.0));
        if let Some(icon) = self.icon {
            let color = if on { theme::ACCENT } else { theme::ICON };
            let center = pos2(text.left() + GLYPH / 2.0, rect.center().y);
            widgets::icon(painter, center, icon, GLYPH, color);
            text.min.x += GLYPH + 8.0;
        }
        // Clear of the dot.
        let name = text.with_max_x(text.right() - if on { 12.0 } else { 0.0 });
        widgets::label(painter, name, Align::Min, self.name, &style);
        let hint = widgets::regular(theme::SMALL, theme::FAINT);
        widgets::label(painter, text, Align::Max, self.key, &hint);
    }
}
