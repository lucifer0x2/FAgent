//! `fagent-desktop`: see `docs/DESKTOP.md`.
#![cfg_attr(windows, windows_subsystem = "windows")]
use fagent_desktop::{
    agents::{Agents, Machine},
    app::{self, AppCommand, Launch, UserEvent},
    backend::{Backend, Notify},
    core::Core,
    instance::{self, Claim, Instance},
    login::{self, Login},
    paths,
    secrets::{Keychain, MemorySecrets, SecretStore},
    service::Service,
    settings::Settings,
};
use std::{error::Error, ffi::OsString, process::ExitCode, sync::Arc};
use winit::event_loop::EventLoop;

const HELP: &str = "fagent-desktop: the FAgent viewer, with an optional MCP server in process

  --hidden   Start in the menu bar or tray without a window, as the login item does

Everything else is on its settings page (docs/DESKTOP.md).
FAGENT_DATA_ROOT sets the default SQLite data root (else ~/.fagent, as fagent-server).
FAGENT_DESKTOP_CONFIG_DIR keeps settings and session in another directory; passwords are then
kept in memory only instead of the system keychain.";

fn main() -> ExitCode {
    let launch = match parse(std::env::args_os().skip(1)) {
        Some(Asked::Run(launch)) => launch,
        Some(Asked::Help) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        None => {
            eprintln!(
                "fagent-desktop takes only {}; see --help",
                login::HIDDEN_FLAG
            );
            return ExitCode::FAILURE;
        }
    };
    match run(launch) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fagent-desktop: {error}");
            ExitCode::FAILURE
        }
    }
}

enum Asked {
    Run(Launch),
    Help,
}

/// `None` for an option the app does not have.
fn parse(options: impl Iterator<Item = OsString>) -> Option<Asked> {
    let mut launch = Launch::Window;
    for option in options {
        match option.to_str()? {
            "--help" | "-h" => return Some(Asked::Help),
            login::HIDDEN_FLAG => launch = Launch::Hidden,
            _ => return None,
        }
    }
    Some(Asked::Run(launch))
}

fn run(launch: Launch) -> Result<(), Box<dyn Error>> {
    let started = start(launch).inspect_err(|error| {
        if !paths::is_isolated() {
            app::explain(app::NO_START, &error.to_string());
        }
    })?;
    let Some((event_loop, core, instance)) = started else {
        return Ok(());
    };
    app::run(event_loop, core, launch, Some(instance))?;
    Ok(())
}

type Started = (EventLoop<UserEvent>, Core, Instance);

/// `None` when the app runs already; its window is in front now, unless this launch is a hidden one.
fn start(launch: Launch) -> Result<Option<Started>, Box<dyn Error>> {
    let config_dir = paths::config_dir()?;
    let event_loop = app::event_loop(launch)?;
    let proxy = event_loop.create_proxy();
    let focus = proxy.clone();
    let claim = instance::claim(&config_dir, launch == Launch::Window, move || {
        let _ = focus.send_event(UserEvent::Command(AppCommand::Open));
    })?;
    let instance = match claim {
        Claim::First(instance) => instance,
        Claim::Running { answered: true } => return Ok(None),
        Claim::Running { answered: false } => {
            return Err("FAgent already runs but does not answer".into())
        }
    };
    let settings = Settings::load(&config_dir).map_err(|error| {
        let file = config_dir.join(fagent_desktop::settings::FILE);
        format!("{} cannot be read: {error}", file.display())
    })?;
    let secrets: Arc<dyn SecretStore> = if paths::is_isolated() {
        Arc::new(MemorySecrets::default())
    } else {
        Arc::new(Keychain)
    };
    let isolated = format!("Not available with {}", paths::CONFIG_DIR_ENV);
    let login = if paths::is_isolated() {
        Login::unavailable(isolated.clone())
    } else {
        Login::system()
    };
    let agents = if paths::is_isolated() {
        Agents::unavailable(isolated)
    } else {
        Machine::system().map_or_else(Agents::unavailable, Agents::new)
    };
    let notify: Notify = Arc::new(move |message| {
        let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
    });
    let service = Service::new(config_dir.clone());
    let backend = Backend::spawn(service, secrets, config_dir.clone(), notify)?;
    let core = Core::new(backend, config_dir, settings)
        .with_login(login)
        .with_agents(agents);
    Ok(Some((event_loop, core, instance)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_is_the_only_option_and_the_rest_is_an_error() {
        let parse = |options: &[&str]| parse(options.iter().map(OsString::from));
        assert!(matches!(parse(&[]), Some(Asked::Run(Launch::Window))));
        assert!(matches!(
            parse(&["--hidden"]),
            Some(Asked::Run(Launch::Hidden))
        ));
        assert!(matches!(parse(&["--help"]), Some(Asked::Help)));
        for unknown in [&["--port"][..], &["--hidden", "extra"], &[""]] {
            assert!(parse(unknown).is_none(), "{unknown:?}");
        }
    }
}
