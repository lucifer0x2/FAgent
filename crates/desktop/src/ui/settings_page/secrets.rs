//! What egui remembers of the fields a password is typed into.
use egui::{text_edit::TextEditState, Context, Id, Response};

/// The fields of one page that may hold a password. egui keeps every text that stood in a field
/// for Cmd/Ctrl + Z, and keeps it by the field, whose name is the same on the next page. Here it
/// loses them with the page, in whatever way that closes, also while nothing is drawn.
#[derive(Default)]
pub struct Secrets(Vec<(Context, Id)>);

impl Secrets {
    pub fn hold(&mut self, field: &Response) {
        if self.0.iter().all(|(_, id)| *id != field.id) {
            self.0.push((field.ctx.clone(), field.id));
        }
    }
}

impl Drop for Secrets {
    fn drop(&mut self) {
        for (context, id) in &self.0 {
            context.data_mut(|data| data.remove::<TextEditState>(*id));
        }
    }
}
