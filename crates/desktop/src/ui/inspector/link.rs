//! The address of a node, as the web viewer writes and reads it (`web/src/deepLink.ts`), and
//! the name of its exported file.
use crate::{
    service::Status,
    settings::{Mode, Settings},
    source::{parse_origin, ExportFormat},
};
use reqwest::Url;

/// Bytes of a file name before its extension, the server's own bound.
const MAX_STEM: usize = 100;

/// The server that answers a link: the external one, else this app's listener while it runs.
pub fn origin(running: bool, status: &Status, settings: &Settings) -> Option<Url> {
    let external = running && status.database.is_none() && settings.mode == Mode::External;
    let origin = if external {
        &settings.external_url
    } else {
        status.listener.as_ref()?
    };
    parse_origin(origin).ok()
}

/// `page` and `frame` are left out when nothing is known about them.
pub fn node_link(mut origin: Url, project: &str, page: &str, frame: &str, node: &str) -> String {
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
pub fn file_name(name: &str, id: &str, format: ExportFormat) -> String {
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
        assert!(origin(false, &Status::default(), &settings).is_none());

        // The saved server does not matter while the app reads its own database.
        let mut local = Status {
            database: Some("SQLite".into()),
            ..Status::default()
        };
        assert!(origin(true, &local, &settings).is_none(), "MCP is off");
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
