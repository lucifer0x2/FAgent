//! `fagent-desktop`: see `docs/DESKTOP.md`.
#![cfg_attr(windows, windows_subsystem = "windows")]
use fagent_desktop::{
    app::{self, AppCommand, UserEvent},
    backend::{Backend, Notify},
    core::Core,
    instance::{self, Claim},
    paths,
    secrets::{Keychain, MemorySecrets, SecretStore},
    service::Service,
    settings::Settings,
};
use std::{error::Error, process::ExitCode, sync::Arc};
use winit::event_loop::EventLoop;

const HELP: &str = "fagent-desktop: the FAgent viewer, with an optional MCP server in process

It takes no options; everything is in its settings window (docs/DESKTOP.md).
FAGENT_DATA_ROOT sets the default SQLite data root (else ~/.fagent, as fagent-server).
FAGENT_DESKTOP_CONFIG_DIR keeps settings and session in another directory; passwords are then
kept in memory only instead of the system keychain.";

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("--help" | "-h") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some(_) => {
            eprintln!("fagent-desktop takes no options; see --help");
            return ExitCode::FAILURE;
        }
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fagent-desktop: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let config_dir = paths::config_dir()?;
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let focus = proxy.clone();
    let claim = instance::claim(&config_dir, move || {
        let _ = focus.send_event(UserEvent::Command(AppCommand::Open));
    })?;
    let _instance = match claim {
        Claim::First(instance) => instance,
        Claim::Running { focused: true } => return Ok(()),
        Claim::Running { focused: false } => {
            return Err("FAgent already runs but does not answer".into())
        }
    };
    let settings = Settings::load(&config_dir).map_err(|error| {
        let file = config_dir.join(fagent_desktop::settings::FILE);
        format!("{} cannot be read: {error}", file.display())
    })?;
    // An isolated run (tests, measurements) must not touch the user's keychain.
    let secrets: Arc<dyn SecretStore> = if std::env::var_os(paths::CONFIG_DIR_ENV).is_some() {
        Arc::new(MemorySecrets::default())
    } else {
        Arc::new(Keychain)
    };
    let notify: Notify = Arc::new(move |message| {
        let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
    });
    let service = Service::new(config_dir.clone());
    let backend = Backend::spawn(service, secrets, config_dir.clone(), notify)?;
    app::run(event_loop, Core::new(backend, config_dir, settings))?;
    Ok(())
}
