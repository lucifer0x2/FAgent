//! Beside the board: pages and frames on the left, the read-only inspector on the right.
use crate::tab::Tab;
use egui::RichText;
use serde_json::Value;

pub(super) fn pages(ui: &mut egui::Ui, tab: &mut Tab, canvas: (f64, f64)) {
    let mut page = None;
    let mut frame = None;
    egui::Panel::left("pages")
        .default_size(210.0)
        .size_range(150.0..=400.0)
        .show(ui, |ui| {
            let Some(document) = tab.document() else {
                return;
            };
            let current = tab.page().map(|page| page.id.as_str());
            let selected = tab.selected_frame().map(|frame| frame.id.as_str());
            egui::ScrollArea::vertical()
                .id_salt(("pages", &tab.project))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Pages").small().weak());
                    for item in &document.pages {
                        let label = ui.selectable_label(current == Some(&*item.id), &item.name);
                        if label.clicked() {
                            page = Some(item.id.clone());
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("Frames").small().weak());
                    let frames = tab.page().map_or(&[][..], |page| &page.frames);
                    if frames.is_empty() {
                        ui.label(RichText::new("This page has no frames.").weak());
                    }
                    for item in frames {
                        let label = ui.selectable_label(selected == Some(&*item.id), &item.name);
                        if label.clicked() {
                            frame = Some(item.id.clone());
                        }
                    }
                });
        });
    if let Some(page) = page {
        tab.show_page(&page);
    }
    if let Some(frame) = frame {
        tab.fit_frame(&frame, canvas);
        tab.select(Some(frame));
    }
}

pub(super) fn inspector(ui: &mut egui::Ui, tab: &Tab) {
    egui::Panel::right("inspector")
        .default_size(270.0)
        .size_range(200.0..=520.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("inspector", &tab.project))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Inspect · read only").small().weak());
                    let selected = tab.selection().zip(tab.document());
                    let Some((id, document)) = selected else {
                        ui.label("Select an element on the board.");
                        return;
                    };
                    let Some(node) = document.node(id) else {
                        ui.label("This element is not in the latest revision.");
                        return;
                    };
                    ui.label(RichText::new(node.name()).size(15.0).strong());
                    ui.label(RichText::new(&node.kind).weak());
                    geometry(ui, tab);
                    let overrides = document.overrides(id);
                    if let Some(overrides) = overrides {
                        section(ui, "Instance overrides");
                        properties(ui, "overrides", overrides.iter());
                    }
                    // A virtual child has no authored node of its own.
                    section(
                        ui,
                        if id == node.id {
                            "Authored properties"
                        } else {
                            "From the component"
                        },
                    );
                    let own = Value::from(id);
                    let head = std::iter::once((&*ID, &own));
                    properties(ui, "authored", head.chain(node.props.iter()));
                });
        });
}

static ID: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| "ID".into());

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.separator();
    ui.label(RichText::new(title).strong());
}

fn geometry(ui: &mut egui::Ui, tab: &Tab) {
    section(ui, "Computed bounds");
    let Some(bounds) = tab.selected_bounds() else {
        ui.label(RichText::new("Shown once its frame is loaded.").weak());
        return;
    };
    if bounds.hidden {
        ui.label("Hidden: it takes no layout space.");
        return;
    }
    let sides = [
        ("X", bounds.x),
        ("Y", bounds.y),
        ("Width", bounds.width),
        ("Height", bounds.height),
    ];
    egui::Grid::new("bounds").num_columns(4).show(ui, |ui| {
        for pair in sides.chunks(2) {
            for (name, value) in pair {
                ui.label(RichText::new(*name).weak());
                // Two decimals at most, without trailing zeros.
                ui.label(format!("{}", (f64::from(*value) * 100.0).round() / 100.0));
            }
            ui.end_row();
        }
    });
    if bounds.kind == "text" {
        let lines = if bounds.lines == 1 { "line" } else { "lines" };
        ui.label(RichText::new(format!("{} text {lines}", bounds.lines)).weak());
    }
}

fn properties<'a>(
    ui: &mut egui::Ui,
    id: &str,
    entries: impl Iterator<Item = (&'a String, &'a Value)>,
) {
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        for (name, value) in entries {
            ui.label(RichText::new(name).weak());
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Array(_) | Value::Object(_) => {
                    serde_json::to_string_pretty(value).unwrap_or_default()
                }
                other => other.to_string(),
            };
            ui.add(egui::Label::new(text).wrap());
            ui.end_row();
        }
    });
}
