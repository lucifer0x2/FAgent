//! What the settings page knows of the agents. It holds no file and starts no program: what there
//! is to do goes to the background half as a [`Task`], and comes back as an [`Answer`].
use super::{Address, Agent, Answer, Ask, Choices, Machine, Outcome, Place, Row, Seen, Task};
use crate::{
    service::Status,
    settings::{Mode, Settings},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Where agents find FAgent with the settings that run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reach {
    Ready(Address),
    /// There, once the MCP server is on.
    McpOff(Address),
    /// The external server's. Whether it has an MCP server is not known before the app is
    /// connected to it.
    Unreached(Address),
    /// The external server is a public viewer, which has no MCP server.
    Viewer,
    /// No server is configured.
    Nowhere,
}

impl Reach {
    pub fn of(settings: &Settings, status: &Status) -> Self {
        let address = match (settings.mode, &status.listener) {
            (Mode::External, _) if status.is_read_only => return Self::Viewer,
            (Mode::External, _) => {
                let reach = match status.is_running() {
                    true => Self::Ready,
                    false => Self::Unreached,
                };
                Address::of(&settings.external_url).map(reach)
            }
            (Mode::Local, Some(origin)) => Address::of(origin).map(Self::Ready),
            (Mode::Local, None) => {
                let origin = format!("http://127.0.0.1:{}", settings.mcp.port);
                Address::of(&origin).map(Self::McpOff)
            }
        };
        address.unwrap_or(Self::Nowhere)
    }

    pub fn address(&self) -> Option<&Address> {
        match self {
            Self::Ready(address) | Self::McpOff(address) | Self::Unreached(address) => {
                Some(address)
            }
            Self::Viewer | Self::Nowhere => None,
        }
    }

    /// There is an MCP server at the address, or there will be once MCP is on.
    pub fn can_be_installed(&self) -> bool {
        matches!(self, Self::Ready(_) | Self::McpOff(_))
    }
}

/// Where a config folder stands with what the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// What is being done.
    Working(&'static str),
    /// An update waits for a yes: the old entry would lose these settings.
    Asks(Vec<String>),
    Done(String),
    Failed(String),
}

/// What a press on the card asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// Look at everything again, the login shell included.
    Check,
    /// Add the entry, or give it this app's address. Turns MCP on first if it is off.
    Install(Place),
    /// The yes to [`Step::Asks`], and the no.
    Agree(Place),
    Decline(Place),
    Remove(Place),
    /// Take a folder that the user named off the list; its files stay as they are.
    Forget(Place),
}

pub struct Agents {
    machine: Result<Arc<Machine>, String>,
    seen: Option<Seen>,
    is_looking: bool,
    steps: HashMap<Place, Step>,
}

impl Agents {
    pub fn new(machine: Machine) -> Self {
        Self {
            machine: Ok(Arc::new(machine)),
            seen: None,
            is_looking: false,
            steps: HashMap::new(),
        }
    }

    /// Looks at nothing and changes nothing.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            machine: Err(reason.into()),
            seen: None,
            is_looking: false,
            steps: HashMap::new(),
        }
    }

    /// Why the card cannot be used.
    pub fn unavailable_reason(&self) -> Option<&str> {
        self.machine.as_ref().err().map(String::as_str)
    }

    pub fn home(&self) -> Option<&Path> {
        self.machine().map(Machine::home)
    }

    pub(crate) fn machine(&self) -> Option<&Machine> {
        self.machine.as_deref().ok()
    }

    /// `None` before the first answer.
    pub fn seen(&self) -> Option<&Seen> {
        self.seen.as_ref()
    }

    pub fn is_looking(&self) -> bool {
        self.is_looking
    }

    pub fn step(&self, place: &Place) -> Option<&Step> {
        self.steps.get(place)
    }

    fn is_working(&self, place: &Place) -> bool {
        matches!(self.step(place), Some(Step::Working(_)))
    }

    fn row(&self, place: &Place) -> Option<&Row> {
        let rows = &self.seen.as_ref()?.rows;
        rows.iter().find(|row| row.place == *place)
    }

    /// The page opens: what was said the last time is old. The login shell is not asked again.
    pub(crate) fn open(&mut self, choices: &Choices) -> Option<Task> {
        self.steps
            .retain(|_, step| matches!(step, Step::Working(_) | Step::Asks(_)));
        self.look(choices, false)
    }

    pub(crate) fn look(&mut self, choices: &Choices, again: bool) -> Option<Task> {
        let task = self.task(choices, Ask::Look { again })?;
        if again {
            // What was said is about what was there before.
            self.steps
                .retain(|_, step| matches!(step, Step::Working(_)));
        }
        self.is_looking = true;
        Some(task)
    }

    pub(crate) fn work(&mut self, place: &Place, what: &'static str) {
        self.steps.insert(place.clone(), Step::Working(what));
    }

    pub(crate) fn fail(&mut self, place: &Place, reason: String) {
        self.steps.insert(place.clone(), Step::Failed(reason));
    }

    /// What the user agreed to lose.
    pub(crate) fn agreed(&self, place: &Place) -> Vec<String> {
        match self.step(place) {
            Some(Step::Asks(others)) => others.clone(),
            _ => Vec::new(),
        }
    }

    /// Nothing is being done or asked there any more.
    pub(crate) fn rest(&mut self, place: &Place) {
        self.steps.remove(place);
    }

    pub(crate) fn install(
        &mut self,
        choices: &Choices,
        place: Place,
        address: Address,
        agreed: Vec<String>,
    ) -> Option<Task> {
        if self.is_working(&place) {
            return None;
        }
        let is_new = self.row(&place).is_none_or(|row| row.entry == Ok(None));
        self.work(
            &place,
            if is_new {
                "Installing…"
            } else {
                "Updating…"
            },
        );
        let ask = Ask::Install {
            place,
            address,
            agreed,
        };
        self.task(choices, ask)
    }

    pub(crate) fn remove(&mut self, choices: &Choices, place: Place) -> Option<Task> {
        if self.is_working(&place) {
            return None;
        }
        self.work(&place, "Removing…");
        self.task(choices, Ask::Remove { place })
    }

    fn task(&self, choices: &Choices, ask: Ask) -> Option<Task> {
        Some(Task {
            machine: self.machine.as_ref().ok()?.clone(),
            choices: choices.clone(),
            ask,
        })
    }

    /// The config folder at `folder`, unless the card has it already.
    pub(crate) fn new_folder(&self, agent: Agent, folder: &Path) -> Option<PathBuf> {
        let machine = self.machine()?;
        let file = machine.place(agent, Some(folder)).file(machine.home());
        let rows = self.seen.iter().flat_map(|seen| &seen.rows);
        let is_listed = rows.into_iter().any(|row| row.file == file);
        (!is_listed).then(|| folder.to_owned())
    }

    /// Takes an answer in. Returns what to say of a change where the page is not there to. With
    /// other `choices` than it was asked with, its list is out of date: a new look has to follow.
    pub(crate) fn receive(&mut self, answer: Answer, choices: &Choices) -> Option<String> {
        if self.seen.is_none() || answer.choices == *choices {
            self.seen = Some(answer.seen);
        }
        let Some((place, outcome)) = answer.change else {
            self.is_looking = false;
            return None;
        };
        let agent = place.agent.name();
        let (step, said) = match outcome {
            Outcome::Installed => {
                let next = format!("Restart {agent}’s session to see FAgent.");
                let said = format!("FAgent is installed in {agent}. {next}");
                (Step::Done(format!("Done. {next}")), said)
            }
            Outcome::Removed => {
                let next = "A session that is open keeps FAgent until it is restarted.";
                let said = format!("FAgent is removed from {agent}. {next}");
                (Step::Done(format!("Removed. {next}")), said)
            }
            Outcome::Asks(others) => {
                let said = format!("The update of FAgent in {agent} waits for you in the settings");
                (Step::Asks(others), said)
            }
            Outcome::Failed(reason) => {
                let said = format!("{agent}: {reason}");
                (Step::Failed(reason), said)
            }
        };
        self.steps.insert(place, step);
        Some(said)
    }
}
