//! All projects as cards, and what to do when there is none or nothing runs.
use super::{Action, Problem, Section, Shell};
use crate::service::ApplyError;
use egui::Rect;

pub(super) fn show(
    ui: &mut egui::Ui,
    page: Rect,
    shell: &mut Shell<'_>,
    actions: &mut Vec<Action>,
) {
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(page.shrink(24.0)));
    if let Some(problem) = shell.problem.filter(|_| !shell.running) {
        let text = match problem {
            Problem::Apply(error) => error.to_string(),
            Problem::Rejected(message) => message.clone(),
        };
        ui.label(text);
        if let Problem::Apply(ApplyError::Locked { servers, .. }) = problem {
            for port in servers {
                if ui.button(format!("Connect to 127.0.0.1:{port}")).clicked() {
                    actions.push(Action::ConnectTo(*port));
                }
            }
        }
        if ui.button("Choose another database").clicked() {
            actions.push(Action::Settings(Section::Database));
        }
        if ui.button("Try again").clicked() {
            actions.push(Action::Retry);
        }
        return;
    }
    if let Some(Ok(projects)) = shell.projects {
        for project in projects {
            if ui.button(&project.name).clicked() {
                actions.push(Action::Open(project.clone()));
            }
        }
    }
}
