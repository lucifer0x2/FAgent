//! Stand-ins for a login shell, `claude`, `codex` and `npm` in a home folder of their own, so
//! that no test looks at the user's. They write files like the real ones (see
//! `tests/real_agents.rs`) and note down how they were called. A file in the home folder makes
//! one of them misbehave; its name is `<program>-<what it does>-<how>`.
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Answers from `profile`, like a shell from its files, and from `interactive` like one with a
/// prompt.
const SHELL: &str = r#"#!/bin/sh
echo "$*" | sed 's/ -c .*//' >> "$HOME/shell.log"
case "$*" in
  *-i*) [ -e "$HOME/shell-interactive-hangs" ] && { sleep 30 & sleep 30; } ;;
esac
[ -e "$HOME/shell-hangs" ] && sleep 30
PATH="$HOME/bin:/usr/bin:/bin"
export PATH
echo "Welcome back"
[ -e "$HOME/profile" ] && . "$HOME/profile"
case "$*" in
  *-i*) [ -e "$HOME/interactive" ] && . "$HOME/interactive" ;;
esac
for script in "$@"; do :; done
eval "$script"
"#;

/// How each call came: the variable, the arguments, and what stood on the input.
const NOTE: &str = r#"#!/bin/sh
name=$(basename "$0")
{
  printf '%s' "$name"
  [ "$name" = claude ] && printf ' [%s]' "${CLAUDE_CONFIG_DIR-unset}"
  [ "$name" = codex ] && printf ' [%s]' "${CODEX_HOME-unset}"
  for argument in "$@"; do printf ' <%s>' "$argument"; done
  echo
} >> "$HOME/calls.log"
does() { [ -e "$HOME/$name-$1" ]; }
fails() { echo "$name cannot do this today" >&2; exit 1; }
"#;

/// Keeps one entry on a line, as `claude_file` writes them.
const CLAUDE: &str = r#"
file="${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json"
put() {
  [ -e "$file" ] || printf '{"mcpServers":{\n"none":{"command":"none"}}}\n' > "$file"
  ENTRY="\"fagent\":$1," awk '{print} /"mcpServers":\{$/ {print ENVIRON["ENTRY"]}' \
    "$file" > "$file.new" && mv "$file.new" "$file"
}
has() { grep -q '^"fagent":' "$file" 2>/dev/null; }
case "$1 $2" in
  "mcp add")
    has && { echo "MCP server fagent already exists in user config" >&2; exit 1; }
    does add-lies && exit 0
    does add-fails && fails
    does add-breaks && { echo "{ broken" > "$file"; exit 1; }
    does add-hangs && { (sleep 3; touch "$HOME/late") & sleep 30; }
    for url in "$@"; do :; done
    put "{\"type\":\"http\",\"url\":\"$url\"}"
    echo "Added HTTP MCP server fagent" ;;
  "mcp add-json")
    does add-json-fails && fails
    IFS= read -r entry
    does add-json-forgets && entry=$(printf '%s' "$entry" | sed 's/"mine":[0-9]*,//')
    put "$entry" ;;
  "mcp remove")
    has || { echo 'No MCP server named "fagent" in user scope' >&2; exit 1; }
    does remove-fails && fails
    does remove-breaks && { echo "{ broken" > "$file"; exit 0; }
    grep -v '^"fagent":' "$file" > "$file.new" && mv "$file.new" "$file" ;;
  *) fails ;;
esac
"#;

const CODEX: &str = r#"
file="${CODEX_HOME:-$HOME/.codex}/config.toml"
drop() {
  [ -e "$file" ] || { mkdir -p "$(dirname "$file")"; : > "$file"; }
  awk '/^\[/ {gone = /^\[mcp_servers\.fagent[].]/} !gone' "$file" > "$file.new" &&
    mv "$file.new" "$file"
}
case "$1 $2" in
  "mcp add")
    does add-lies && exit 0
    does add-fails && fails
    does add-hangs && sleep 30
    does add-is-slow && sleep 1
    drop
    printf '[mcp_servers.fagent]\nurl = "%s"\n' "$5" >> "$file" ;;
  "mcp remove") does remove-fails && fails; drop ;;
  *) fails ;;
esac
"#;

const NPM: &str = "#!/bin/sh\necho \"$HOME/npm\"\n";

/// Makes the home folder `home`, with a shell and the programs `named` in `bin`, which only that
/// shell knows of. Returns the shell.
pub fn home(home: &Path, named: &[&str]) -> PathBuf {
    fs::create_dir_all(home.join("bin")).unwrap();
    for name in named {
        program(&home.join("bin").join(name));
    }
    let shell = home.join("shell");
    write(&shell, SHELL);
    shell
}

/// Writes the stand-in that the file name asks for.
pub fn program(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = match path.file_name().unwrap().to_str().unwrap() {
        "claude" => format!("{NOTE}{CLAUDE}"),
        "codex" => format!("{NOTE}{CODEX}"),
        "npm" => NPM.into(),
        name => panic!("no stand-in for {name}"),
    };
    write(path, &text);
}

fn write(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// What `.claude.json` holds besides `fagent`, the entry of which is JSON.
pub fn claude_file(fagent: Option<&str>) -> String {
    let fagent = fagent.map(|entry| format!("\"fagent\":{entry},\n"));
    format!(
        "{{\"account\":\"canary\",\"mcpServers\":{{\n{}\"other\":{{\"command\":\"canary\"}}}}}}\n",
        fagent.unwrap_or_default()
    )
}

/// The same for `config.toml`; `fagent` is the lines of its table.
pub fn codex_file(fagent: Option<&str>) -> String {
    let fagent = fagent.map(|lines| format!("[mcp_servers.fagent]\n{lines}\n"));
    format!(
        "# canary\nmodel = \"m\"\n[mcp_servers.other]\ncommand = \"canary\"\n{}",
        fagent.unwrap_or_default()
    )
}
