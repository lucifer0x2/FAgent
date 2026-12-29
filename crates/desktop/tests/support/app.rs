//! The app's state behind its window, through the messages and actions the window uses.
use super::service;
use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    secrets::{MemorySecrets, SecretStore},
    settings::Settings,
    ui::{self, Action},
};
use std::{
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

pub struct App {
    pub core: Core,
    context: egui::Context,
    pub messages: mpsc::Receiver<Message>,
    /// What the last pass painted as text.
    pub texts: Vec<String>,
}

impl App {
    /// `known`: ports looked at when the root is locked.
    pub fn launch(config: &Path, settings: Option<Settings>, known: Vec<u16>) -> Self {
        Self::launch_with(config, settings, known, Arc::new(MemorySecrets::default()))
    }

    pub fn launch_with(
        config: &Path,
        settings: Option<Settings>,
        known: Vec<u16>,
        secrets: Arc<dyn SecretStore>,
    ) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let service = service().with_known_ports(known);
        let backend = Backend::spawn(service, secrets, config.into(), notify).unwrap();
        let settings = settings.unwrap_or_else(|| Settings::load(config).unwrap());
        let context = egui::Context::default();
        ui::install(&context);
        Self {
            core: Core::new(backend, config.into(), settings),
            context,
            messages,
            texts: Vec::new(),
        }
    }

    pub fn until(&mut self, what: &str, done: impl Fn(&Core) -> bool) {
        let started = Instant::now();
        while !done(&self.core) {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            if let Ok(message) = self.messages.recv_timeout(Duration::from_millis(20)) {
                self.core.receive(message, None);
            }
            self.core.load();
        }
    }

    /// One pass without input, whose actions are carried out.
    pub fn frame(&mut self) {
        for action in self.pass(Vec::new()) {
            self.core.act(action, None);
        }
    }

    /// Clicks at a point of a 1440 × 900 window and returns what the shell asks for.
    pub fn click(&mut self, x: f32, y: f32) -> Vec<Action> {
        let pos = egui::pos2(x, y);
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = [egui::Event::PointerMoved(pos), press(true), press(false)];
        let passes = events.into_iter().map(|event| self.pass(vec![event]));
        passes.collect::<Vec<_>>().into_iter().flatten().collect()
    }

    /// One pass over the shell; returns what it asks for.
    pub fn pass(&mut self, events: Vec<egui::Event>) -> Vec<Action> {
        let size = egui::vec2(1440.0, 900.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let output = self.context.run_ui(input, |ui| {
            self.core.build(ui, &mut actions);
        });
        let shapes = output.shapes.iter();
        let texts = shapes.filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        });
        self.texts = texts.collect();
        // Nothing is drawn here.
        output.drop_without_applying_deltas();
        actions
    }

    pub fn open_first(&mut self) {
        self.until(
            "the project is listed",
            |core| matches!(core.projects(), Some(Ok(projects)) if !projects.is_empty()),
        );
        let Some(Ok(projects)) = self.core.projects() else {
            unreachable!()
        };
        let project = projects[0].clone();
        self.core.act(Action::Open(project), None);
        self.until("its board is loaded", |core| {
            core.tabs[0].document().is_some() && core.tabs[0].remaining() == 0
        });
    }
}

/// The settings of a new data root.
pub fn on(root: &Path) -> Option<Settings> {
    Some(Settings {
        data_root: Some(root.to_path_buf()),
        ..Settings::default()
    })
}
