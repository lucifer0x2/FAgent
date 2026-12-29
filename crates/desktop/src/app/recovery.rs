//! After a panic in the middle of an egui pass: nothing of that context can be used again.
use super::App;
use crate::{
    render::Gpu,
    scroll::{Latch, Trackpad},
    ui,
};
use std::sync::Arc;
use winit::{event_loop::ActiveEventLoop, window::Window};

/// egui's side of the window.
pub(super) fn egui_state(
    context: &egui::Context,
    window: &Arc<Window>,
    event_loop: &ActiveEventLoop,
    gpu: &Gpu,
) -> egui_winit::State {
    egui_winit::State::new(
        context.clone(),
        egui::ViewportId::ROOT,
        event_loop,
        Some(window.scale_factor() as f32),
        window.theme(),
        Some(gpu.device.limits().max_texture_dimension_2d as usize),
    )
}

/// A context for the shell whose clock begins at `now`: the shell remembers when things happened.
fn context_from(now: f64) -> egui::Context {
    let context = egui::Context::default();
    ui::install(&context);
    let input = egui::RawInput {
        time: Some(now),
        ..egui::RawInput::default()
    };
    // `App::revive` has the textures sent again.
    context.run_ui(input, |_| {}).drop_without_applying_deltas();
    context
}

impl App {
    /// Makes egui anew, and with the next frame the GPU half, which has the textures of the old
    /// one. `now` is the time of the pass that broke.
    pub(super) fn renew(&mut self, event_loop: &ActiveEventLoop, now: f64) {
        let (Some(win), Some(graphics)) = (&mut self.window, &self.graphics) else {
            return;
        };
        let old = std::mem::replace(&mut self.context, context_from(now));
        // egui checks that no change of a texture is dropped unseen.
        old.tex_manager().write().take_delta().clear();
        if self.reader {
            self.context.enable_accesskit();
        }
        // The adapter belongs to the window: there cannot be a second one.
        let accesskit = win.egui.accesskit.take();
        win.egui = egui_state(&self.context, &win.window, event_loop, &graphics.gpu);
        win.egui.accesskit = accesskit;
        win.egui.egui_input_mut().focused = win.window.has_focus();
        // What it knows are surfaces of the old context.
        self.latch = Latch::default();
        self.trackpad = Trackpad::default();
        win.surface = None;
        self.revival.broke();
        win.pace.want();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_of_a_new_context_goes_on() {
        let context = context_from(3600.0);
        assert_eq!(context.input(|input| input.time), 3600.0);
    }
}
