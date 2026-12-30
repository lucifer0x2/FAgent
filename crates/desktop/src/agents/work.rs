//! Looking for the agents and changing them. This waits for files and programs, so it runs in the
//! background half (`Command::Agents`).
use super::{
    claude, codex,
    run::{self, Failure},
    Address, Agent, Choices, Entry, Machine, Outcome, Place, Row, Seen,
};
use crate::paths;
use std::{ffi::OsString, fs, io, path::Path, path::PathBuf, sync::Arc, time::Duration};
use tokio::process::Command;

/// A config file larger than this is not one.
const MAX_FILE: u64 = 64 << 20;
/// How long a file may take, on a network volume for example.
const READ: Duration = Duration::from_secs(5);

pub enum Ask {
    /// `again`: ask the login shell once more, too.
    Look {
        again: bool,
    },
    Install {
        place: Place,
        address: Address,
        /// The other settings of an old entry that the user lets go of.
        agreed: Vec<String>,
    },
    Remove {
        place: Place,
    },
}

/// Something to do for the settings page.
pub struct Task {
    pub(super) machine: Arc<Machine>,
    pub(super) choices: Choices,
    pub(super) ask: Ask,
}

#[derive(Debug)]
pub struct Answer {
    /// What the user had chosen when it was asked; `seen` has these folders.
    pub choices: Choices,
    pub seen: Seen,
    /// What became of a change.
    pub change: Option<(Place, Outcome)>,
}

impl Task {
    /// It changes an agent's settings, and must not be left half done.
    pub fn is_change(&self) -> bool {
        !matches!(self.ask, Ask::Look { .. })
    }

    pub async fn run(self) -> Answer {
        let (machine, choices) = (&*self.machine, &self.choices);
        let change = match self.ask {
            Ask::Look { again } => {
                machine.ask(again).await;
                None
            }
            Ask::Install {
                place,
                address,
                agreed,
            } => {
                let outcome = install(machine, choices, &place, &address, &agreed).await;
                Some((place, outcome.unwrap_or_else(Outcome::Failed)))
            }
            Ask::Remove { place } => {
                let outcome = remove(machine, choices, &place).await;
                Some((place, outcome.unwrap_or_else(Outcome::Failed)))
            }
        };
        Answer {
            seen: look(machine, choices).await,
            change,
            choices: self.choices,
        }
    }
}

async fn look(machine: &Machine, choices: &Choices) -> Seen {
    let found = machine.ask(false).await;
    let mut seen = Seen {
        is_sure: found.is_sure(),
        ..Seen::default()
    };
    for agent in Agent::ALL {
        let choice = choices.of(agent);
        if machine.program(agent, choice, &found).is_some() {
            seen.programs.push(agent);
        }
        // As the login shell has it: that is what the sessions started there use.
        let main = Place {
            agent,
            folder: found.folder(agent).map(Path::to_owned),
        };
        let added = choice.folders.iter().map(|folder| {
            let place = machine.place(agent, Some(folder));
            (place, true)
        });
        for (place, is_added) in [(main, false)].into_iter().chain(added) {
            let file = place.file(machine.home());
            if seen.rows.iter().any(|row| row.file == file) {
                continue;
            }
            let entry = read(&place, machine).await;
            seen.rows.push(Row {
                entry: entry.map(|old| old.map(|old| old.entry)),
                place,
                file,
                is_added,
            });
        }
    }
    seen
}

/// An entry as it stands in the file.
pub(super) struct Old {
    pub entry: Entry,
    /// All of it, to put it back; only Claude Code needs that. Never shown and never logged.
    pub json: serde_json::Value,
}

/// The entry in the file of `place`.
async fn read(place: &Place, machine: &Machine) -> Result<Option<Old>, String> {
    let (agent, file) = (place.agent, place.file(machine.home()));
    let reading = tokio::task::spawn_blocking(move || {
        let Some(text) = contents(&file).map_err(|error| reason(&error))? else {
            return Ok(None);
        };
        match agent {
            Agent::Claude => claude::entry(&text),
            Agent::Codex => codex::entry(&text),
        }
    });
    match tokio::time::timeout(READ, reading).await {
        Ok(Ok(read)) => read,
        Ok(Err(_)) => Err("It could not be read".into()),
        Err(_) => Err("Its disk does not answer".into()),
    }
}

fn contents(file: &Path) -> io::Result<Option<String>> {
    let metadata = match fs::metadata(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        metadata => metadata?,
    };
    // Reading a pipe would never end.
    if !metadata.is_file() || metadata.len() > MAX_FILE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::read_to_string(file).map(Some)
}

fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "FAgent has no permission to read it".into(),
        io::ErrorKind::InvalidData => "It is not a text file".into(),
        kind => format!("It cannot be read: {kind}"),
    }
}

/// An agent's command for one of its config folders.
pub(super) struct Cli<'a> {
    machine: &'a Machine,
    place: &'a Place,
    program: PathBuf,
    path: OsString,
}

impl<'a> Cli<'a> {
    async fn new(
        machine: &'a Machine,
        choices: &Choices,
        place: &'a Place,
    ) -> Result<Self, String> {
        let found = machine.ask(false).await;
        let program = machine.program(place.agent, choices.of(place.agent), &found);
        let program = program.ok_or_else(|| {
            let program = place.agent.program();
            format!("The command {program} was not found, so nothing was changed")
        })?;
        Ok(Self {
            path: machine.path(&found, &program),
            machine,
            place,
            program,
        })
    }

    /// Runs it with these arguments, one by one and never through a shell. An error says why it
    /// failed, in its own words where it has some.
    pub async fn run(&self, arguments: &[&str], input: Option<&str>) -> Result<(), String> {
        let mut command = Command::new(&self.program);
        command.args(arguments);
        self.machine.prepare(&mut command, Some(&self.path));
        if let Some(folder) = &self.place.folder {
            command.env(self.place.agent.variable(), folder);
        }
        let name = run::name(&self.program);
        match run::run(command, input, self.machine.limits().command).await {
            Ok(said) if said.is_ok => Ok(()),
            Ok(said) => Err(format!("{name} says: {}", said.message())),
            Err(Failure::NotStarted(error)) => {
                Err(format!("{name} could not be started: {}", error.kind()))
            }
            Err(Failure::Late(limit)) => Err(format!(
                "{name} did not end within {} s and was stopped",
                limit.as_secs_f32()
            )),
        }
    }

    pub async fn read(&self) -> Result<Option<Old>, String> {
        let read = read(self.place, self.machine).await;
        read.map_err(|error| format!("{}: {error}", self.file()))
    }

    fn file(&self) -> String {
        let file = self.place.file(self.machine.home());
        paths::abbreviate(&file, Some(self.machine.home()))
    }

    /// Adds the entry where there is none, or where the program replaces it.
    pub async fn add(&self, arguments: &[&str], address: &Address) -> Result<(), String> {
        let ran = self.run(arguments, None).await;
        let entry = self.read().await?.map(|old| old.entry);
        if entry.is_some_and(|entry| entry.is_at(address) && !entry.is_off) {
            return Ok(());
        }
        ran?;
        Err(format!(
            "{} reported no error, but {} has no such entry",
            run::name(&self.program),
            self.file()
        ))
    }
}

async fn install(
    machine: &Machine,
    choices: &Choices,
    place: &Place,
    address: &Address,
    agreed: &[String],
) -> Result<Outcome, String> {
    let cli = Cli::new(machine, choices, place).await?;
    // A program that meets a file it cannot read may move it away.
    let old = cli.read().await?;
    if let Some(Old { entry, .. }) = &old {
        if entry.is_at(address) && !entry.is_off {
            return Ok(Outcome::Installed);
        }
        if entry.others.iter().any(|name| !agreed.contains(name)) {
            return Ok(Outcome::Asks(entry.others.clone()));
        }
    }
    match place.agent {
        Agent::Claude => claude::install(&cli, old, address).await?,
        Agent::Codex => cli.add(&codex::add(address), address).await?,
    }
    Ok(Outcome::Installed)
}

async fn remove(machine: &Machine, choices: &Choices, place: &Place) -> Result<Outcome, String> {
    let cli = Cli::new(machine, choices, place).await?;
    if cli.read().await?.is_none() {
        return Ok(Outcome::Removed);
    }
    let arguments: &[&str] = match place.agent {
        Agent::Claude => &claude::REMOVE,
        Agent::Codex => &codex::REMOVE,
    };
    let ran = cli.run(arguments, None).await;
    if cli.read().await?.is_none() {
        return Ok(Outcome::Removed);
    }
    ran?;
    let name = run::name(&cli.program);
    let file = cli.file();
    Err(format!(
        "{name} reported no error, but the entry is still in {file}"
    ))
}
