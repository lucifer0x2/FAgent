//! The address of a node, as the web viewer writes and reads it (`web/src/deepLink.ts`), and
//! its exported file. The inspector's buttons and the board's menu do the same.
use crate::{
    service::Status,
    settings::{Mode, Settings},
    source::parse_origin,
    tab::Tab,
    ui::{Action, Export, ExportFormat, Pick, Shell},
};
use egui::{Event, Id, Popup, Ui};
use reqwest::Url;

/// Bytes of a file name before its extension, the server's own bound.
const MAX_STEM: usize = 100;

/// The server a link names: the external one, else this app. While its MCP server is off, that is
/// the port it would have: a link says which node is meant, whether or not anything answers.
fn origin(running: bool, status: &Status, settings: &Settings) -> Option<Url> {
    let external = running && status.database.is_none() && settings.mode == Mode::External;
    let origin = match &status.listener {
        _ if external => settings.external_url.clone(),
        Some(listener) => listener.clone(),
        None => format!("http://127.0.0.1:{}", settings.mcp.port),
    };
    parse_origin(&origin).ok()
}

/// What says for a moment that the link to `node` was copied.
pub fn control(tab: &Tab, node: &str) -> Id {
    Id::unique(("node-link", &tab.project, node))
}

/// Cmd/Ctrl + C copies the link of the selected node, as in the web viewer.
pub fn key(ui: &Ui, tab: &Tab, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    let pressed = ui.input(|input| input.events.contains(&Event::Copy));
    if pressed && !ui.text_edit_focused() && !Popup::is_any_open(ui) {
        if let Some(node) = tab.selection() {
            copy(ui, tab, node, shell, actions);
        }
    }
}

pub fn copy(ui: &Ui, tab: &Tab, node: &str, shell: &Shell<'_>, actions: &mut Vec<Action>) {
    let Some(origin) = origin(shell.running, shell.status, shell.settings) else {
        return;
    };
    let place = tab.document().and_then(|document| document.locate(node));
    let (page, frame) = place.map_or(("", ""), |(page, frame)| (&page.id, &frame.id));
    let link = node_link(origin, &tab.project, page, frame, node);
    super::copy(ui, control(tab, node), link, actions);
}

/// What says for a moment that the ID of `node` was copied.
pub fn id_control(tab: &Tab, node: &str) -> Id {
    Id::unique(("node-id", &tab.project, node))
}

pub fn copy_id(ui: &Ui, tab: &Tab, node: &str, actions: &mut Vec<Action>) {
    super::copy(ui, id_control(tab, node), node.to_owned(), actions);
}

/// Asks where the image file of `node` is to be saved. `None` for a node that is gone.
pub fn export(tab: &Tab, node: &str, format: ExportFormat) -> Option<Action> {
    let document = tab.document()?;
    let name = super::name(document, node)?;
    Some(Action::Pick(Pick::Export(Export {
        project: tab.project.clone(),
        node: node.to_owned(),
        revision: document.revision,
        format,
        file_name: file_name(&name, node, format),
    })))
}

/// `page` and `frame` are left out when nothing is known about them.
fn node_link(mut origin: Url, project: &str, page: &str, frame: &str, node: &str) -> String {
    origin.query_pairs_mut().extend_pairs(
        [
            ("project", project),
            ("page", page),
            ("frame", frame),
            ("node", node),
        ]
        .iter()
        .filter(|(_, id)| !id.is_empty()),
    );
    origin.into()
}

/// The node's name with what file systems reserve replaced, as the server names its files.
fn file_name(name: &str, id: &str, format: ExportFormat) -> String {
    let name = if name.trim().is_empty() { id } else { name };
    let mut stem = String::new();
    for c in name.chars() {
        let c = if c.is_control() || "/\\:*?\"<>|".contains(c) {
            '_'
        } else {
            c
        };
        if stem.len() + c.len_utf8() > MAX_STEM {
            break;
        }
        stem.push(c);
    }
    format!("{stem}.{}", format.extension())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_names_the_node_on_the_server_that_runs() {
        let settings = Settings {
            mode: Mode::External,
            external_url: "https://viewer.example.com".into(),
            ..Settings::default()
        };
        let external = origin(true, &Status::default(), &settings).unwrap();
        assert_eq!(
            node_link(external, "p_1", "home", "card", "card/title é"),
            // As `URLSearchParams` writes it.
            "https://viewer.example.com/?project=p_1&page=home&frame=card&node=card%2Ftitle+%C3%A9"
        );

        // The saved server does not matter while the app reads its own database.
        let mut local = Status {
            database: Some("SQLite".into()),
            ..Status::default()
        };
        let off = origin(true, &local, &settings).unwrap();
        assert_eq!(off.as_str(), "http://127.0.0.1:3847/", "MCP is off");
        local.listener = Some("http://127.0.0.1:4000".into());
        let listener = origin(true, &local, &settings).unwrap();
        assert_eq!(
            node_link(listener, "p_1", "", "", "x"),
            "http://127.0.0.1:4000/?project=p_1&node=x"
        );
    }

    #[test]
    fn a_file_name_is_safe_and_bounded() {
        let png = |name: &str| file_name(name, "id", ExportFormat::Png);
        assert_eq!(png("Price: 5/6"), "Price_ 5_6.png");
        assert_eq!(png(" "), "id.png");
        assert_eq!(png(&"é".repeat(80)).len(), MAX_STEM + 4);
        assert_eq!(png("../../etc"), ".._.._etc.png");
    }
}
