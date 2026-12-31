//! Claude Code: `mcpServers.fagent` in `.claude.json`, which `claude mcp` writes for the user's
//! own scope. It does not replace an entry, so a change is a removal and an addition.
use super::{
    work::{Cli, Old},
    Address, Entry, NAME,
};
use serde::Deserialize;
use serde_json::Value;

pub const FILE: &str = ".claude.json";

pub const REMOVE: [&str; 5] = ["mcp", "remove", "--scope", "user", NAME];

/// Reads the entry from standard input: an old one can have a password in it, which every program
/// of this computer could read from a command line.
const PUT_BACK: [&str; 6] = ["mcp", "add-json", "--scope", "user", NAME, "-"];

pub fn add(address: &Address) -> [&str; 9] {
    let (http, user) = (["--transport", "http"], ["--scope", "user"]);
    // After `--` nothing is an option.
    [
        "mcp",
        "add",
        http[0],
        http[1],
        user[0],
        user[1],
        "--",
        NAME,
        address.as_str(),
    ]
}

/// The parts of the file this app looks at; the rest is not even kept.
#[derive(Deserialize)]
struct File {
    #[serde(rename = "mcpServers")]
    servers: Option<Servers>,
}

#[derive(Deserialize)]
struct Servers {
    fagent: Option<Value>,
}

pub fn entry(text: &str) -> Result<Option<Old>, String> {
    // The error's own text can quote the file.
    let file: File = serde_json::from_str(text)
        .map_err(|error| format!("It is not valid, at line {}", error.line()))?;
    let Some(json) = file.servers.and_then(|servers| servers.fagent) else {
        return Ok(None);
    };
    let Some(fields) = json.as_object() else {
        return Err(format!("Its entry {NAME} is not valid"));
    };
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    let mut entry = Entry::new(text("url"), text("command"));
    let transport = text("type").unwrap_or("stdio");
    // Two names of the same one.
    let is_http = matches!(transport, "http" | "streamable-http");
    if entry.address.is_some() && !is_http {
        entry.address = None;
        entry.shown = format!("{} as {transport}", entry.shown);
    }
    let is_other = |key: &&String| !matches!(key.as_str(), "type" | "url");
    entry.others = fields.keys().filter(is_other).cloned().collect();
    Ok(Some(Old { entry, json }))
}

/// Puts an entry with `address` in the place of `old`, or `old` back.
pub(super) async fn install(
    cli: &Cli<'_>,
    old: Option<Old>,
    address: &Address,
) -> Result<(), String> {
    if let Some(old) = &old {
        let removed = cli.run(&REMOVE, None).await;
        let left = cli.read().await;
        let shown = &old.entry.shown;
        let left = left.map_err(|error| format!("{error}. The old entry {shown} may be lost"))?;
        if left.is_some() {
            let reason = removed.err();
            let reason = reason.unwrap_or_else(|| "It is still in the file".into());
            return Err(format!("The old entry {shown} stays. {reason}"));
        }
    }
    let Err(reason) = cli.add(&add(address), address).await else {
        return Ok(());
    };
    match old {
        Some(old) => Err(format!("{reason}. {}", put_back(cli, &old).await)),
        None => Err(reason),
    }
}

/// Undoes the removal of `old`. Returns what became of it.
async fn put_back(cli: &Cli<'_>, old: &Old) -> String {
    let shown = &old.entry.shown;
    // As before an install: no program is to meet a file that cannot be read.
    if let Err(error) = cli.read().await {
        return format!("The old entry {shown} may be lost: {error}");
    }
    let ran = cli.run(&PUT_BACK, Some(&old.json.to_string())).await;
    let now = match cli.read().await {
        Ok(Some(now)) => now,
        Ok(None) => {
            let reason = ran.err().map(|reason| format!(" ({reason})"));
            return format!(
                "The old entry {shown} is lost: it could not be put back{}. Claude Code has no \
                 FAgent in this folder now",
                reason.unwrap_or_default()
            );
        }
        Err(error) => return format!("The old entry {shown} may be lost: {error}"),
    };
    let lost: Vec<&str> = match (old.json.as_object(), now.json.as_object()) {
        (Some(old), Some(now)) => {
            let is_lost = |(key, value): &(&String, &Value)| now.get(*key) != Some(*value);
            let lost = old.iter().filter(is_lost);
            lost.map(|(key, _)| key.as_str()).collect()
        }
        _ => Vec::new(),
    };
    if lost.is_empty() {
        format!("The old entry {shown} is back as it was")
    } else {
        let lost = lost.join(", ");
        format!("The old entry {shown} is back, but Claude Code did not take all of it: {lost}")
    }
}
