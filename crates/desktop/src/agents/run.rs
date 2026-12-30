//! Runs a program of the user's within a time limit: no shell in between, nothing for it to ask,
//! and no part of it left behind when it is late.
use std::{
    io,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    task::JoinHandle,
    time::timeout,
};

/// What is kept of an output; the rest is read and dropped.
const KEPT: usize = 64 << 10;
/// How long after its end more output may come. Something it started in the background can hold
/// the pipes open for as long as it runs.
const TAIL: Duration = Duration::from_millis(200);
/// The longest message of a program that is shown.
const SHOWN: usize = 300;

/// What a program said, and whether it ended well.
#[derive(Debug)]
pub struct Said {
    pub is_ok: bool,
    pub output: String,
    pub errors: String,
}

#[derive(Debug)]
pub enum Failure {
    NotStarted(io::Error),
    /// It was still running at its limit, and was stopped.
    Late(Duration),
}

impl Said {
    /// Its own words for a person: what it wrote as errors, else its output, on one line.
    pub fn message(&self) -> String {
        let said = [&self.errors, &self.output].map(|text| plain(text));
        let said = said.into_iter().find(|text| !text.is_empty());
        said.unwrap_or_else(|| "It gave no reason".into())
    }
}

/// `text` without colors and line breaks, and cut where it gets long.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            // A terminal sequence ends with its first letter.
            '\u{1b}' => {
                chars.by_ref().find(char::is_ascii_alphabetic);
            }
            c if c.is_control() => plain.push(' '),
            c => plain.push(c),
        }
    }
    let words: Vec<&str> = plain.split_whitespace().collect();
    let plain = words.join(" ");
    match plain.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", &plain[..end]),
        None => plain,
    }
}

/// The name of a program in a message.
pub fn name(program: &Path) -> String {
    let name = program.file_name().unwrap_or(program.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Runs `command`, with `input` as all it can read.
pub async fn run(
    mut command: Command,
    input: Option<&str>,
    limit: Duration,
) -> Result<Said, Failure> {
    command
        .stdin(match input {
            Some(_) => Stdio::piped(),
            None => Stdio::null(),
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    lead_a_session(&mut command);
    let mut child = command.spawn().map_err(Failure::NotStarted)?;
    let mut group = Group(child.id());
    let mut output = Gathered::from(child.stdout.take());
    let mut errors = Gathered::from(child.stderr.take());
    let stdin = child.stdin.take();
    let work = async {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            // One that ends without reading it says why.
            let _ = stdin.write_all(input.as_bytes()).await;
        }
        child.wait().await
    };
    let Ok(status) = timeout(limit, work).await else {
        drop(group);
        let _ = child.start_kill();
        let _ = child.wait().await;
        return Err(Failure::Late(limit));
    };
    group.0 = None;
    let is_ok = status.is_ok_and(|status| status.success());
    let _ = timeout(TAIL, async {
        output.end().await;
        errors.end().await;
    })
    .await;
    Ok(Said {
        is_ok,
        output: output.text(),
        errors: errors.text(),
    })
}

/// Starts it as the first program of a session: what it starts is in its group and ends with it, and
/// the terminal this app may have been started from is not its own. An interactive shell in a mere
/// group of its own would open that terminal, find itself in the background and stop there.
#[cfg(unix)]
fn lead_a_session(command: &mut Command) {
    extern "C" {
        fn setsid() -> i32;
    }
    let lead = || match unsafe { setsid() } {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    };
    // SAFETY: this runs in the new process before the program does, where other threads may have left
    // any lock behind. `setsid` may be called there (it is async-signal-safe), and reading the error
    // takes no lock and no memory.
    unsafe { command.pre_exec(lead) };
}

/// A program that runs, and what it has started: they are killed when this is dropped.
struct Group(Option<u32>);

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(leader) = self.0 {
            kill(leader);
        }
    }
}

#[cfg(unix)]
fn kill(leader: u32) {
    extern "C" {
        fn kill(process: i32, signal: i32) -> i32;
    }
    const SIGKILL: i32 = 9;
    // 0 and 1 would name this app's own group and every process.
    if let Ok(leader @ 2..) = i32::try_from(leader) {
        // SAFETY: it only takes two numbers. Nobody has waited for the leader yet, so the group
        // still has its number.
        unsafe { kill(-leader, SIGKILL) };
    }
}

#[cfg(not(unix))]
fn kill(_: u32) {}

/// An output as it comes.
struct Gathered {
    bytes: Arc<Mutex<Vec<u8>>>,
    reader: JoinHandle<()>,
}

impl Gathered {
    fn from(pipe: Option<impl AsyncRead + Unpin + Send + 'static>) -> Self {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let kept = bytes.clone();
        let reader = tokio::spawn(async move {
            let Some(mut pipe) = pipe else { return };
            let mut part = [0; 4096];
            while let Ok(read @ 1..) = pipe.read(&mut part).await {
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                let room = KEPT - kept.len();
                kept.extend_from_slice(&part[..read.min(room)]);
            }
        });
        Self { bytes, reader }
    }

    async fn end(&mut self) {
        let _ = (&mut self.reader).await;
    }

    fn text(&self) -> String {
        let bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl Drop for Gathered {
    fn drop(&mut self) {
        self.reader.abort();
    }
}
