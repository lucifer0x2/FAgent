//! The projects in RAM as the window sees them, on a real database: what comes and goes there,
//! and that a project the user unloads stays out until somebody asks for it.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    core::Core,
    session::Session,
    settings::{Mode, Settings},
    ui::Action,
};
use std::time::{Duration, Instant};
use support::{
    app::{on, App},
    free_port, started, Mcp,
};

/// The IDs of the projects in memory, or `None` while nothing is known.
fn in_memory(core: &Core) -> Option<Vec<&str>> {
    let projects = core.memory()?.projects.iter();
    Some(projects.map(|resident| resident.project.as_str()).collect())
}

/// Draws for a while, as a window that is looked at.
fn look(app: &mut App, time: Duration) {
    let until = Instant::now() + time;
    app.until("a while", |_| Instant::now() >= until);
    app.frame();
}

#[test]
fn an_unloaded_project_stays_out_of_memory_until_it_is_wanted_again() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = on(root.path()).unwrap();
    settings.mcp.enabled = true;
    settings.mcp.port = free_port();
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("MCP is on", |core| core.status.listener.is_some());
    app.frame();
    app.until("nothing is loaded", |core| in_memory(core) == Some(vec![]));
    let mcp = agent.block_on(Mcp::at(&app.core.status.mcp_url().unwrap()));
    let project = agent.block_on(mcp.project("mine"));
    let has_it = |core: &Core| in_memory(core) == Some(vec![&project]);
    app.until("the agent's project is told of", has_it);
    app.open_first();
    app.frame();

    for turn in 0..2 {
        app.core.act(Action::Unload(project.clone()), None);
        assert!(app.core.tabs.is_empty() && app.core.active.is_none());
        app.until("it has left", |core| in_memory(core) == Some(vec![]));
        // The library is in front, and has no cover of it: that alone is no reason.
        for _ in 0..10 {
            look(&mut app, Duration::from_millis(100));
        }
        assert_eq!(in_memory(&app.core), Some(vec![]), "turn {turn}");
        assert!(app.core.ui.covers.is_settled() && app.core.ui.notices.is_empty());
        if turn == 0 {
            app.open_first();
            app.until("it is loaded for its tab", has_it);
        }
    }

    // The agent goes on, and its next call loads the project without a word.
    agent.block_on(mcp.edit(&project, "#ff0000"));
    app.until("the agent has loaded it", has_it);
    assert!(app.core.tabs.is_empty() && app.core.ui.notices.is_empty());
    // Now that it is there, its cover can be drawn.
    app.until("the edit is listed", |core| {
        core.projects().unwrap().as_ref().unwrap()[0].revision == 2
    });
    app.frame();
    app.until("the cover is asked for", |core| core.ui.covers.is_settled());
    app.core.quit();
    assert!(
        Session::load(config.path()).tabs.is_empty(),
        "as closed by hand"
    );
}

#[test]
fn an_external_server_has_its_projects_in_its_own_memory() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mine = tempfile::tempdir().unwrap();
    let agent = tokio::runtime::Runtime::new().unwrap();
    let owner = agent.block_on(started(root.path(), Some(0)));
    let mcp = agent.block_on(Mcp::connect(&owner));
    agent.block_on(mcp.project("theirs"));
    let mut app = App::launch(config.path(), on(mine.path()), Vec::new());
    app.until("the database is open", Core::is_local);
    app.frame();
    app.until("its memory is known", |core| core.memory().is_some());
    let settings = Settings {
        mode: Mode::External,
        external_url: owner.status().listener.unwrap(),
        ..app.core.settings.clone()
    };
    let draft = Box::new(fagent_desktop::settings::Draft::new(settings));
    app.core.act(Action::Apply { draft, login: None }, None);
    app.until("the server is reached", |core| !core.is_local());
    app.open_first();
    look(&mut app, Duration::from_millis(500));
    assert_eq!(app.core.memory(), None);
    app.core.quit();
}

/// The list of the library follows the commits a moment later.
#[test]
fn a_commit_just_before_the_unloading_does_not_bring_the_project_back() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let agent = tokio::runtime::Runtime::new().unwrap();
    let mut settings = on(root.path()).unwrap();
    settings.mcp.enabled = true;
    settings.mcp.port = free_port();
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("MCP is on", |core| core.status.listener.is_some());
    app.frame();
    let mcp = agent.block_on(Mcp::at(&app.core.status.mcp_url().unwrap()));
    let project = agent.block_on(mcp.project("mine"));
    let has_it = |core: &Core| in_memory(core) == Some(vec![&project]);
    app.until("the agent's project is told of", has_it);
    let listed = |revision: u64| {
        move |core: &Core| {
            let projects = core.projects().and_then(|projects| projects.as_ref().ok());
            projects.is_some_and(|all| all.first().is_some_and(|p| p.revision == revision))
        }
    };
    app.until("the project is listed", listed(1));
    look(&mut app, Duration::from_millis(500));

    assert_eq!(agent.block_on(mcp.edit(&project, "#ff0000")), 2);
    assert!(listed(1)(&app.core), "the window has not heard of it yet");
    app.core.act(Action::Unload(project.clone()), None);
    app.until("it has left", |core| in_memory(core) == Some(vec![]));
    app.until("the edit is listed", listed(2));
    for _ in 0..10 {
        look(&mut app, Duration::from_millis(100));
    }
    assert_eq!(in_memory(&app.core), Some(vec![]));
    assert!(app.core.ui.covers.is_settled());

    // The next one is a reason again: the agent has loaded the project for it.
    agent.block_on(mcp.edit(&project, "#00ff00"));
    app.until("the agent has loaded it", has_it);
    app.until("the next edit is listed", listed(3));
    app.frame();
    app.until("the cover is asked for", |core| core.ui.covers.is_settled());
    app.core.quit();
}
