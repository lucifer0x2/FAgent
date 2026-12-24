//! The real window and tray, scripted: a restored tab is drawn, the window hides and comes back,
//! an agent's port answers all the while, and Quit saves the session and releases everything.
//! Everything lives in a temporary directory. Prints resident memory at each step.
//!
//! `cargo run --release -p fagent-desktop --example window_check -- [screens]`
mod support;

use fagent_desktop::{
    app::{self, AppCommand, UserEvent},
    backend::{Backend, Notify},
    board::Camera,
    core::Core,
    secrets::MemorySecrets,
    service::Service,
    session::{SavedTab, Session},
    settings::Settings,
};
use fagent_storage::Store;
use std::{
    net::{TcpListener, TcpStream},
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use winit::event_loop::EventLoop;

fn main() {
    let screens = std::env::args().nth(1).map_or(9, |n| n.parse().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let (config, root) = (dir.path().join("config"), dir.path().join("data"));
    let project = support::seed(&Store::open(&root).unwrap().into(), screens);
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let mut settings = Settings {
        data_root: Some(root.clone()),
        ..Settings::default()
    };
    settings.mcp.enabled = true;
    settings.mcp.port = port;
    let camera = Camera {
        zoom: 0.15,
        x: 30.0,
        y: 40.0,
    };
    let session = Session {
        connection: Session::connection(&settings),
        tabs: vec![SavedTab {
            project: project.clone(),
            name: "Storefront".into(),
            page: "home".into(),
            camera: Some(camera),
            selection: Some("screen-1".into()),
        }],
        active: Some(project),
        window: Some([1100.0, 700.0]),
    };
    session.save(&config).unwrap();

    let event_loop = EventLoop::<UserEvent>::with_user_event().build().unwrap();
    let proxy = event_loop.create_proxy();
    let script = event_loop.create_proxy();
    let notify: Notify = Arc::new(move |message| {
        let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
    });
    let service = Service::new(config.clone()).with_known_ports(Vec::new());
    let secrets = Arc::new(MemorySecrets::default());
    let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
    let core = Core::new(backend, config.clone(), settings);

    let answers = move || TcpStream::connect(("127.0.0.1", port)).is_ok();
    let steps = thread::spawn(move || {
        let started = Instant::now();
        while !answers() {
            assert!(started.elapsed() < Duration::from_secs(20), "MCP port");
            thread::sleep(Duration::from_millis(50));
        }
        let mut ok = true;
        thread::sleep(Duration::from_secs(4));
        report("window open", &mut ok, answers());
        for (step, command) in [
            ("window hidden", AppCommand::Hide),
            ("window back", AppCommand::Open),
        ] {
            let _ = script.send_event(UserEvent::Command(command));
            thread::sleep(Duration::from_secs(3));
            report(step, &mut ok, answers());
        }
        let _ = script.send_event(UserEvent::Command(AppCommand::Quit));
        ok
    });
    let core = app::run(event_loop, core).unwrap();
    assert!(steps.join().unwrap(), "the port closed while the app ran");

    let tab = &core.tabs[0];
    let frames = tab.board().frames.len();
    println!("frames {frames}, computes {}", tab.computes);
    assert_eq!(frames, screens);
    assert_eq!(tab.computes, screens, "hiding must not compute again");
    assert_eq!(tab.remaining(), 0);
    let mut saved = Session::load(&config);
    // The window manager may have made the window smaller.
    saved.window = session.window;
    assert_eq!(saved, session, "the session is saved as it was restored");
    assert!(!answers(), "Quit closes the port");
    assert!(Store::open(&root).is_ok(), "Quit releases the data root");
    println!("pass");
}

fn report(step: &str, ok: &mut bool, answers: bool) {
    *ok &= answers;
    let rss = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .unwrap_or_default();
    println!("{step}: port answers {answers}, {} MB resident", rss / 1024);
}
