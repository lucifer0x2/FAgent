//! How long a large project takes to open in the real window, and how much memory that needs,
//! with the check of projects ("Check a project when it opens") off and on. Each run is a new
//! process on one synthetic project in a temporary directory. macOS only: the footprint of a
//! process is what Activity Monitor shows as its memory.
//!
//! `cargo run --release -p fagent-desktop --example open_check -- [runs] [parts] [themes] [pages]`
//!
//! `parts` are the nodes of a component beside its frame, `themes` how many the colors have: the
//! check looks at every placed node in every theme. A page has 4,400 nodes; without any, no project
//! is opened and the window shows the library.
#[path = "support/quit.rs"]
mod quit;

use fagent_desktop::{
    app::{self, Launch, UserEvent, Watch},
    backend::{Backend, Notify},
    core::Core,
    secrets::MemorySecrets,
    service::Service,
    session::{SavedTab, Session},
    settings::Settings,
};
use fagent_storage::{BatchRequest, Storage, Store};
use quit::Script;
use serde_json::{json, Value};
use std::{
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const FRAMES: usize = 40;
const ROWS: usize = 10;
/// Instances in a row, and as many plain frames.
const PLACES: usize = 5;
const MASTERS: usize = 40;
/// Long enough for the check of the largest project tried, and for the memory to settle.
const REST: Duration = Duration::from_secs(12);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--seed", dir, parts, themes, pages] => {
            let [parts, themes, pages] = [parts, themes, pages].map(|size| size.parse().unwrap());
            seed(Path::new(dir), parts, themes, pages);
        }
        ["--open", dir] => open(Path::new(dir)),
        _ => compare(&args),
    }
}

fn compare(args: &[String]) {
    let number = |at: usize, or: &str| args.get(at).cloned().unwrap_or(or.into());
    let runs: usize = number(0, "3").parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    let (parts, themes, pages) = (number(1, "4"), number(2, "1"), number(3, "10"));
    run(&["--seed", path, &parts, &themes, &pages]);
    println!("check | first frame | page drawn | highest | at rest");
    for _ in 0..runs {
        for on in [false, true] {
            // As the file may be: an app from before the switch does not know the key.
            let settings = json!({"dataRoot":dir.path().join("data"),"validateOnLoad":on});
            let file = dir.path().join("config").join("desktop.json");
            std::fs::write(file, settings.to_string()).unwrap();
            print!("{:<5} | ", if on { "on" } else { "off" });
            run(&["--open", path]);
        }
    }
}

/// This program again, for a memory of its own.
fn run(args: &[&str]) {
    use std::io::Write;
    std::io::stdout().flush().unwrap();
    let this = std::env::current_exe().unwrap();
    assert!(Command::new(this).args(args).status().unwrap().success());
}

fn seed(dir: &Path, parts: usize, themes: usize, pages: usize) {
    let (config, root) = (dir.join("config"), dir.join("data"));
    let storage: Storage = Store::open(&root).unwrap().into();
    let project = storage.create_project("large", "Large").unwrap();
    let operations = operations(parts, themes, pages);
    let instances = operations.iter().filter(|op| op["kind"] == "instance");
    let (instances, nodes) = (instances.count(), operations.len() - 2);
    for (index, operations) in operations.chunks(500).enumerate() {
        let request: BatchRequest = serde_json::from_value(json!({"projectId":project.id(),
            "idempotencyKey":format!("seed-{index}"),"operations":operations}))
        .unwrap();
        project.apply_batch(request).unwrap();
    }
    let placed = nodes + instances * parts;
    println!("{nodes} nodes, {instances} instances, {placed} placed nodes, {themes} themes");
    let settings = Settings {
        data_root: Some(root),
        ..Settings::default()
    };
    let tab = (pages > 0).then(|| SavedTab {
        project: project.id().into(),
        name: "Large".into(),
        page: "page-0".into(),
        camera: None,
        selection: None,
    });
    let session = Session {
        connection: Session::connection(&settings),
        tabs: tab.into_iter().collect(),
        active: (pages > 0).then(|| project.id().into()),
        window: Some([1200.0, 800.0]),
        ..Session::default()
    };
    session.save(&config).unwrap();
}

fn node(id: String, kind: &str, parent: Option<&str>, props: Value) -> Value {
    json!({"op":"create_node","id":id,"kind":kind,"parentId":parent,"props":props})
}

fn operations(parts: usize, themes: usize, pages: usize) -> Vec<Value> {
    let color = |id: &str, light: &str, dark: &str| {
        let names = ["dark", "night", "print"].iter().take(themes - 1);
        let others: serde_json::Map<_, _> = names
            .map(|name| ((*name).to_owned(), json!(dark)))
            .collect();
        let value = match themes {
            1 => json!(light),
            _ => json!({"default":light,"themes":others}),
        };
        json!({"op":"upsert_token","token":{"id":id,"name":id,"type":"color","value":value}})
    };
    let mut all = vec![
        color("paper", "#ffffff", "#111111"),
        color("ink", "#17324d", "#eeeeee"),
        node("library".into(), "page", None, json!({"name":"Library"})),
    ];
    let dot = json!({"width":16,"height":16,"radius":4,"fill":{"tokenId":"ink"}});
    for master in 0..MASTERS {
        let id = format!("m{master}");
        let props = json!({"name":id,"component":{"name":id},"width":240,"height":40,"radius":8,
            "fill":{"tokenId":"paper"},"layout":{"mode":"row","gap":4,"padding":8}});
        all.push(node(id.clone(), "frame", Some("library"), props));
        for part in 0..parts {
            all.push(node(
                format!("{id}-{part}"),
                "frame",
                Some(&id),
                dot.clone(),
            ));
        }
    }
    for page in 0..pages {
        let id = format!("page-{page}");
        all.push(node(id.clone(), "page", None, json!({"name":id})));
        for frame in 0..FRAMES {
            let frame = format!("{id}-{frame}");
            let props = json!({"width":1440,"height":640,"fill":{"tokenId":"paper"},
                "layout":{"mode":"column","gap":8,"padding":24}});
            all.push(node(frame.clone(), "frame", Some(&id), props));
            for row in 0..ROWS {
                let row = format!("{frame}-{row}");
                let props = json!({"width":"fill","height":"hug","layout":{"mode":"row","gap":8}});
                all.push(node(row.clone(), "frame", Some(&frame), props));
                for place in 0..PLACES {
                    let master = format!("m{}", all.len() % MASTERS);
                    let props = json!({"componentId":master});
                    all.push(node(
                        format!("{row}-i{place}"),
                        "instance",
                        Some(&row),
                        props,
                    ));
                    all.push(node(
                        format!("{row}-f{place}"),
                        "frame",
                        Some(&row),
                        dot.clone(),
                    ));
                }
            }
        }
    }
    all
}

/// What the frames of the window showed first, in seconds since the app began.
#[derive(Default)]
struct Seen {
    first: Option<f64>,
    page: Option<f64>,
}

fn open(dir: &Path) {
    let started = Instant::now();
    let config = dir.join("config");
    let event_loop = app::event_loop(Launch::Window).unwrap();
    let proxy = event_loop.create_proxy();
    let script = Script(event_loop.create_proxy());
    let notify: Notify = Arc::new(move |message| {
        let _ = proxy.send_event(UserEvent::Backend(Box::new(message)));
    });
    let service = Service::new(config.clone()).with_known_ports(Vec::new());
    let secrets = Arc::new(MemorySecrets::default());
    let backend = Backend::spawn(service, secrets, config.clone(), notify).unwrap();
    let settings = Settings::load(&config).unwrap();
    let session = Session::load(&config);
    let core = Core::new(backend, config.clone(), settings);

    let seen = Arc::new(Mutex::new(Seen::default()));
    let watch = Watch {
        frame: Box::new({
            let seen = seen.clone();
            move |core, _| {
                let Some(tab) = core.tabs.first() else {
                    return;
                };
                let now = started.elapsed().as_secs_f64();
                let mut seen = seen.lock().unwrap();
                if tab.computes > 0 {
                    seen.first.get_or_insert(now);
                }
                if tab.document().is_some() && tab.remaining() == 0 {
                    seen.page.get_or_insert(now);
                }
            }
        }),
        clock: true,
    };
    let rest = thread::spawn(move || {
        // Dropped at the end, also by a panic, it quits the app.
        let _script = script;
        thread::sleep(REST);
        footprint()
    });
    app::run_watched(event_loop, core, Launch::Window, None, Some(watch)).unwrap();
    let (rest, highest) = rest.join().unwrap();
    // The next run opens the same.
    session.save(&config).unwrap();
    let seen = seen.lock().unwrap();
    let ms = |at: Option<f64>| at.map_or("never".into(), |at| format!("{:.0} ms", 1e3 * at));
    println!(
        "{:>11} | {:>10} | {:>4} MB | {:>4} MB",
        ms(seen.first),
        ms(seen.page),
        highest >> 20,
        rest >> 20
    );
}

/// Bytes of memory this process has now, and the most it ever had.
#[cfg(target_os = "macos")]
fn footprint() -> (u64, u64) {
    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    // `struct rusage_info_v4` of <sys/resource.h>: a UUID and 35 numbers.
    const RUSAGE_INFO_V4: i32 = 4;
    const PHYS_FOOTPRINT: usize = 9;
    const LIFETIME_MAX_PHYS_FOOTPRINT: usize = 30;
    let mut info = [0u64; 64];
    // SAFETY: the buffer is larger than the structure, which the call only writes to.
    let result =
        unsafe { proc_pid_rusage(std::process::id() as i32, RUSAGE_INFO_V4, info.as_mut_ptr()) };
    assert_eq!(result, 0);
    (info[PHYS_FOOTPRINT], info[LIFETIME_MAX_PHYS_FOOTPRINT])
}

#[cfg(not(target_os = "macos"))]
fn footprint() -> (u64, u64) {
    panic!("only on macOS");
}
