//! What scrolls as one: a card, the board, the tab strip, a page or a popup.
use egui::{Context, Id, LayerId, Pos2, Rect, Ui};

/// A place in the window, as far as scrolling goes. The parts between the marked ones are one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Surface(Option<LayerId>, Option<Id>);

/// What the last pass marked, back to front.
#[derive(Clone, Default)]
struct Marked {
    pass: u64,
    parts: Vec<(LayerId, Rect, Id)>,
}

/// Marks `rect` as a surface of its own. What has a layer of its own, like a popup, is one
/// without this.
pub fn mark(ui: &Ui, rect: Rect, id: Id) {
    let pass = ui.ctx().cumulative_pass_nr();
    let part = (ui.layer_id(), rect.intersect(ui.clip_rect()), id);
    ui.data_mut(|data| {
        let marked: &mut Marked = data.get_temp_mut_or_default(Id::NULL);
        if marked.pass != pass {
            marked.pass = pass;
            marked.parts.clear();
        }
        marked.parts.push(part);
    });
}

/// The surface at `at`, by the last pass, as egui finds what is under the pointer.
pub(super) fn surface_at(context: &Context, at: Option<Pos2>) -> Surface {
    let Some((at, layer)) = at.and_then(|at| Some((at, context.layer_id_at(at)?))) else {
        return Surface(None, None);
    };
    let part = context.data_mut(|data| {
        let marked: &mut Marked = data.get_temp_mut_or_default(Id::NULL);
        let mut parts = marked.parts.iter().rev();
        parts
            .find(|(on, rect, _)| *on == layer && rect.contains(at))
            .map(|(.., id)| *id)
    });
    Surface(Some(layer), part)
}
