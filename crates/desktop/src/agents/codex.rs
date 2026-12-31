//! Codex: `[mcp_servers.fagent]` in `config.toml`. `codex mcp add` replaces an entry in one step
//! and keeps the rest of the file; the other settings of the entry are gone then.
use super::{work::Old, Address, Entry, NAME};
use serde::Deserialize;

pub const FILE: &str = "config.toml";

pub const REMOVE: [&str; 3] = ["mcp", "remove", NAME];

pub fn add(address: &Address) -> [&str; 5] {
    ["mcp", "add", NAME, "--url", address.as_str()]
}

/// What belongs in the file.
pub fn text(address: &Address) -> String {
    format!("[mcp_servers.{NAME}]\nurl = \"{}\"\n", address.as_str())
}

/// The parts of the file this app looks at; the rest is not even kept.
#[derive(Deserialize)]
struct File {
    mcp_servers: Option<Servers>,
}

#[derive(Deserialize)]
struct Servers {
    fagent: Option<toml::Table>,
}

pub fn entry(text: &str) -> Result<Option<Old>, String> {
    let file: File = toml::from_str(text).map_err(|error| {
        // The error's own text quotes the file.
        let before = error.span().and_then(|span| text.get(..span.start));
        match before {
            Some(before) => format!("It is not valid, at line {}", before.split('\n').count()),
            None => "It is not valid".into(),
        }
    })?;
    let Some(fields) = file.mcp_servers.and_then(|servers| servers.fagent) else {
        return Ok(None);
    };
    let text = |key: &str| fields.get(key).and_then(toml::Value::as_str);
    let mut entry = Entry::new(text("url"), text("command"));
    entry.is_off = fields.get("enabled").and_then(toml::Value::as_bool) == Some(false);
    let is_other = |key: &&String| !matches!(key.as_str(), "url" | "enabled");
    entry.others = fields.keys().filter(is_other).cloned().collect();
    Ok(Some(Old {
        entry,
        json: serde_json::Value::Null,
    }))
}
