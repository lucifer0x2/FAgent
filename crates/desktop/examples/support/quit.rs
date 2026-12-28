//! The end of a script that drives the real app from a thread of its own.
use fagent_desktop::app::{AppCommand, UserEvent};
use winit::event_loop::EventLoopProxy;

/// Sends the script's commands, and Quit when the script ends, also by a panic: the window would
/// otherwise stay open and the failure unseen.
pub struct Script(pub EventLoopProxy<UserEvent>);

impl Script {
    pub fn send(&self, command: AppCommand) {
        let _ = self.0.send_event(UserEvent::Command(command));
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        self.send(AppCommand::Quit);
    }
}
