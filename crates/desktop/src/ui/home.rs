//! The project list, and what to do when nothing runs yet.
use super::{theme, Action, Problem, Section, Shell};
use crate::service::ApplyError;
use egui::RichText;

const WIDTH: f32 = 640.0;

pub(super) fn show(ui: &mut egui::Ui, shell: &mut Shell<'_>, actions: &mut Vec<Action>) {
    egui::CentralPanel::default().show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.set_max_width(WIDTH);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.add_space(24.0);
                match shell.problem {
                    Some(problem) if !shell.running => blocked(ui, problem, actions),
                    _ => list(ui, shell, actions),
                }
            });
        });
    });
}

/// Nothing runs: the data root is locked, the database or server does not answer.
fn blocked(ui: &mut egui::Ui, problem: &Problem, actions: &mut Vec<Action>) {
    let title = match problem {
        Problem::Apply(error) => error.to_string(),
        Problem::Rejected(message) => message.clone(),
    };
    ui.heading(title);
    if let Problem::Apply(ApplyError::Locked { root, servers }) = problem {
        ui.label(root.display().to_string());
        ui.label(
            "Only one process can open a SQLite data root. Connect to the server that has it, \
             stop that server, or choose another data root.",
        );
        ui.add_space(6.0);
        for port in servers {
            let text = format!("Connect to it (127.0.0.1:{port})");
            if ui.button(text).clicked() {
                actions.push(Action::ConnectTo(*port));
            }
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button("Choose another database").clicked() {
            actions.push(Action::Settings(Section::Database));
        }
        if ui.button("Try again").clicked() {
            actions.push(Action::Retry);
        }
    });
}

fn list(ui: &mut egui::Ui, shell: &mut Shell<'_>, actions: &mut Vec<Action>) {
    ui.heading("Projects");
    let projects = match shell.projects {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Opening…");
            });
            return;
        }
        Some(Err(error)) => {
            ui.colored_label(theme::DANGER, &error.message);
            if ui.button("Try again").clicked() {
                actions.push(Action::Retry);
            }
            return;
        }
        Some(Ok(projects)) => projects,
    };
    if projects.is_empty() {
        empty(ui, shell, actions);
        return;
    }
    let search = &mut shell.state.search;
    ui.add(
        egui::TextEdit::singleline(search)
            .hint_text("Search by name or slug")
            .desired_width(f32::INFINITY),
    );
    let wanted = search.trim().to_lowercase();
    let mut shown = 0;
    egui::ScrollArea::vertical()
        .id_salt("projects")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for project in projects {
                let name = project.name.to_lowercase();
                if !name.contains(&wanted) && !project.slug.contains(&wanted) {
                    continue;
                }
                shown += 1;
                let detail = format!("{} · revision {}", project.slug, project.revision);
                let row = ui.add_sized(
                    [ui.available_width(), 44.0],
                    egui::Button::new((
                        RichText::new(&project.name).strong(),
                        egui::Atom::grow(),
                        RichText::new(detail).small().weak(),
                    )),
                );
                if row.clicked() {
                    actions.push(Action::Open(project.clone()));
                }
            }
            if shown == 0 {
                ui.label("No project matches the search.");
            }
        });
}

fn empty(ui: &mut egui::Ui, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    if shell.status.database.is_none() {
        ui.label("This server has no projects to show.");
        return;
    }
    ui.label("No projects yet. An agent creates them through MCP.");
    match shell.status.mcp_url() {
        Some(url) => {
            ui.label(format!("Connect your agent to {url}"));
            if ui.button("Copy MCP URL").clicked() {
                actions.push(Action::CopyMcpUrl);
            }
        }
        None => {
            if ui.button("Turn on the MCP server…").clicked() {
                actions.push(Action::Settings(Section::Mcp));
            }
        }
    }
}
