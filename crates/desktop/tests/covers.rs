//! Library covers through the app's own state: a real project in a temporary data root, its
//! frames computed and drawn, kept on disk, and made again for a new revision.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    backend::{Backend, Message, Notify},
    core::Core,
    covers::{
        cache::{Cache, Key},
        Cover,
    },
    recent::Recent,
    secrets::MemorySecrets,
    session::Session,
    settings::Settings,
};
use serde_json::json;
use std::{
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use support::{free_port, service, Mcp};

struct App {
    core: Core,
    messages: mpsc::Receiver<Message>,
    context: egui::Context,
    /// The project and revision of the covers that arrived.
    covers: Vec<(String, u64)>,
}

impl App {
    fn launch(config: &Path, settings: &Settings) -> Self {
        let (sender, messages) = mpsc::channel();
        let sender = Mutex::new(sender);
        let notify: Notify = Arc::new(move |message| {
            let _ = sender.lock().unwrap().send(message);
        });
        let secrets = Arc::new(MemorySecrets::default());
        let backend = Backend::spawn(service(), secrets, config.into(), notify).unwrap();
        let context = egui::Context::default();
        fagent_desktop::ui::install(&context);
        Self {
            core: Core::new(backend, config.into(), settings.clone()),
            messages,
            context,
            covers: Vec::new(),
        }
    }

    fn receive(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            if let Message::Cover { project, cover, .. } = &message {
                let cover = cover.as_ref().expect("no cover fails here");
                self.covers.push((project.clone(), cover.revision));
            }
            self.core.receive(message, None);
        }
    }

    fn frame(&mut self) {
        self.receive();
        self.core.load();
        let mut actions = Vec::new();
        let mut output = self.context.run_ui(egui::RawInput::default(), |ui| {
            self.core.build(ui, "test", &mut actions);
        });
        output.textures_delta.clear();
    }

    /// Waits without drawing, so no cover is asked for.
    fn hear(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        self.repeat(Self::receive, what, done);
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        self.repeat(Self::frame, what, done);
    }

    fn repeat(&mut self, turn: fn(&mut Self), what: &str, done: impl Fn(&Self) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < Duration::from_secs(60), "{what}");
            turn(self);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The list has these projects at these revisions, and no other.
    fn lists(&self, wanted: &[(&str, u64)]) -> bool {
        let Some(Ok(projects)) = self.core.projects() else {
            return false;
        };
        let has = |(id, revision): &(&str, u64)| {
            let found = projects.iter().find(|p| p.project_id == *id);
            found.is_some_and(|p| p.revision == *revision)
        };
        projects.len() == wanted.len() && wanted.iter().all(has)
    }

    fn is_settled(&self) -> bool {
        self.core.ui.covers.is_settled()
    }
}

/// The pixel at a share of the picture's size.
fn pixel(cover: &Cover, x: f64, y: f64) -> [u8; 4] {
    let picture = cover.picture.as_ref().expect("a picture");
    let at = |share: f64, side: u32| (share * f64::from(side)) as usize;
    let index = at(y, picture.height) * picture.width as usize + at(x, picture.width);
    picture.rgba[4 * index..][..4].try_into().unwrap()
}

const RED: [u8; 4] = [0xd0, 0x40, 0x20, 255];

/// Adds an image of one red pixel at the right of the frame; the committed revision.
async fn red_square(mcp: &Mcp, project: &str) -> u64 {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGO44KAAAAMUATH3v8xWAAAAAElFTkSuQmCC";
    let import = json!({"projectId":project,"expectedRevision":1,"idempotencyKey":"image",
        "mediaType":"image/png","base64":png});
    let asset = mcp.call("import_asset", import).await["asset"]["id"].clone();
    let image = json!({"op":"create_node","id":"image","kind":"image","parentId":"frame",
        "props":{"assetId":asset,"x":200,"y":60,"width":100,"height":80}});
    mcp.batch(project, json!([image])).await
}

#[test]
fn a_project_gets_a_cover_that_follows_its_revisions_while_the_library_is_in_front() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = Settings {
        data_root: Some(root.path().to_path_buf()),
        restore_session: false,
        ..Settings::default()
    };
    (settings.mcp.enabled, settings.mcp.port) = (true, free_port());
    let connection = Session::connection(&settings);
    let cache = Cache::new(config.path());
    let read = |project: &str| cache.read(&Key::new(&connection, project));

    let mut app = App::launch(config.path(), &settings);
    app.hear("MCP is on", |app| app.core.status.listener.is_some());
    let mcp = agent.block_on(Mcp::at(&app.core.status.mcp_url().unwrap()));
    let project = agent.block_on(mcp.project("cards"));
    agent.block_on(red_square(&mcp, &project));
    let revision = agent.block_on(mcp.icons(&project));
    let empty = agent.block_on(async {
        let created = json!({"slug":"empty","name":"Empty"});
        let id = mcp.call("create_project", created).await["projectId"].clone();
        let id = id.as_str().unwrap().to_owned();
        let page = |id| json!({"op":"create_node","id":id,"kind":"page","parentId":null,"props":{"name":id}});
        mcp.batch(&id, json!([page("one"), page("two")])).await;
        id
    });
    let listed = [(project.as_str(), revision), (empty.as_str(), 1)];
    app.hear("both are listed", |app| app.lists(&listed));
    app.frame();
    app.until("the covers are made", App::is_settled);
    let cover = read(&project).expect("a cover on disk");
    assert_eq!((cover.revision, cover.pages), (revision, 1));
    // The 320 × 200 frame is centered, white, on a transparent ground.
    assert_eq!(pixel(&cover, 0.5, 0.75), [255, 255, 255, 255]);
    assert_eq!(pixel(&cover, 0.01, 0.02)[3], 0);
    assert_eq!(pixel(&cover, 0.75, 0.5), RED, "the image at the right");
    // The icons are 60 wide, from 20 and from 100 on, under the text.
    assert_eq!(pixel(&cover, 50.0 / 320.0, 0.65), [0x20, 0x50, 0xd0, 255]);
    assert_eq!(pixel(&cover, 130.0 / 320.0, 0.65), [0x20, 0xa0, 0x60, 255]);
    let without = read(&empty).expect("its page count is kept");
    assert_eq!((without.pages, without.picture), (2, None));

    // A board is in front: the library's covers rest.
    let Some(Ok(projects)) = app.core.projects() else {
        unreachable!()
    };
    let cards = projects.iter().find(|p| p.project_id == project).unwrap();
    app.core.open(cards.clone());
    assert!(Recent::load(config.path())
        .on(&connection)
        .contains_key(&project));
    let edited = agent.block_on(mcp.edit(&project, "#20a060"));
    let listed = [(project.as_str(), edited), (empty.as_str(), 1)];
    app.until("the edit is listed", |app| app.lists(&listed));
    for _ in 0..20 {
        app.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(read(&project).unwrap().revision, revision);
    app.core.quit();

    // The next launch shows the old cover until the new one is there.
    let mut app = App::launch(config.path(), &settings);
    app.hear("both are listed", |app| app.lists(&listed));
    app.frame();
    app.until("the cover is made again", App::is_settled);
    let of = |(id, revision): &(String, u64)| (*id == project).then_some(*revision);
    let arrived: Vec<u64> = app.covers.iter().filter_map(of).collect();
    assert_eq!(arrived, [revision, edited]);
    let cover = read(&project).unwrap();
    assert_eq!(cover.revision, edited);
    assert_eq!(pixel(&cover, 0.5, 0.75), [0x20, 0xa0, 0x60, 255]);
    app.core.quit();
}
