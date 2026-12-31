//! `get_selection`, asked by an agent of the app's own server while the user works in the window.
#[allow(dead_code)]
mod support;

use fagent_desktop::{
    settings::{McpSettings, Settings},
    source::ProjectRef,
    ui::Action,
};
use serde_json::{json, Value};
use support::{app::App, free_port, Mcp};

/// An agent, and the app with its MCP server on.
struct Side {
    app: App,
    agent: Mcp,
    runtime: tokio::runtime::Runtime,
}

impl Side {
    fn selection(&self) -> Value {
        let asked = self.agent.call("get_selection", json!({}));
        self.runtime.block_on(asked)
    }

    fn open(&mut self, project: &str) {
        self.app.until("the project is listed", |core| {
            let projects = core.projects().and_then(|projects| projects.as_ref().ok());
            projects.is_some_and(|projects| projects.iter().any(|p| p.project_id == project))
        });
        let projects = self.app.core.projects().unwrap().as_ref().unwrap();
        let project: ProjectRef = projects
            .iter()
            .find(|listed| listed.project_id == project)
            .unwrap()
            .clone();
        self.app.core.act(Action::Open(project), None);
        self.app.until("its board is loaded", |core| {
            let tab = &core.tabs[core.active.unwrap()];
            tab.document().is_some() && tab.remaining() == 0
        });
        self.app.frame();
    }

    fn select(&mut self, node: Option<&str>) {
        let tab = self.app.core.active.unwrap();
        self.app.core.tabs[tab].select(node.map(str::to_owned));
        self.app.frame();
    }
}

fn nothing() -> Value {
    json!({"projectId":null,"projectName":null,"pageId":null,"frameId":null,"nodeId":null,
        "name":null,"revision":null})
}

#[test]
fn an_agent_hears_what_is_selected_in_the_tab_in_front() {
    let (config, root) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mcp = McpSettings {
        enabled: true,
        port: free_port(),
    };
    let settings = Settings {
        data_root: Some(root.path().into()),
        mcp,
        ..Settings::default()
    };
    let mut app = App::launch(config.path(), Some(settings), Vec::new());
    app.until("MCP is on", |core| core.status.listener.is_some());
    let url = app.core.status.mcp_url().unwrap();
    let agent = runtime.block_on(Mcp::at(&url));
    let mut side = Side {
        app,
        agent,
        runtime,
    };
    assert_eq!(side.selection(), nothing(), "no tab");
    let first = side.runtime.block_on(side.agent.project("first"));
    let second = side.runtime.block_on(side.agent.project("second"));
    let revision = side.runtime.block_on(side.agent.icons(&second));
    side.open(&first);
    let page = json!({"projectId":first,"projectName":"first","pageId":"page","frameId":null,
        "nodeId":null,"name":null,"revision":1});
    assert_eq!(side.selection(), page, "a tab, and nothing selected");
    side.select(Some("text"));
    let text = json!({"projectId":first,"projectName":"first","pageId":"page",
        "frameId":"frame","nodeId":"text","name":"text","revision":1});
    assert_eq!(side.selection(), text);

    // Another tab, with a node inside an instance.
    side.open(&second);
    assert_eq!(side.selection()["nodeId"], Value::Null);
    side.select(Some("frame"));
    let frame = json!({"projectId":second,"projectName":"second","pageId":"page",
        "frameId":"frame","nodeId":"frame","name":"Card","revision":revision});
    assert_eq!(side.selection(), frame, "a root frame is its own frame");
    let card = json!([
        {"op":"create_node","id":"master","kind":"frame","parentId":"page",
         "props":{"name":"Row","width":100,"height":40,"component":{"name":"Row"}}},
        {"op":"create_node","id":"label","kind":"text","parentId":"master",
         "props":{"name":"Label","text":"Hi","width":80,"height":"hug","fontId":"font_bundled",
                  "fontSize":12,"lineHeight":16}},
        {"op":"create_node","id":"row","kind":"instance","parentId":"frame",
         "props":{"componentId":"master"}}
    ]);
    let revision = side.runtime.block_on(side.agent.batch(&second, card));
    side.app.until("the instance has arrived", |core| {
        let tab = &core.tabs[core.active.unwrap()];
        let shown = tab.document().map(|document| document.revision);
        shown == Some(revision) && tab.remaining() == 0
    });
    side.select(Some("row/label"));
    let label = json!({"projectId":second,"projectName":"second","pageId":"page",
        "frameId":"frame","nodeId":"row/label","name":"Label","revision":revision});
    assert_eq!(side.selection(), label);

    // The first tab again, then the library, and the first tab once more.
    side.app.core.act(Action::Select(Some(0)), None);
    assert_eq!(side.selection(), text);
    side.app.core.act(Action::Select(None), None);
    assert_eq!(side.selection(), nothing(), "the library");
    side.app.core.act(Action::Select(Some(0)), None);
    // The node is deleted: what is not there is not selected.
    let gone = json!([{"op":"delete_subtree","id":"text"}]);
    side.runtime.block_on(side.agent.batch(&first, gone));
    side.app.until("it is gone", |core| {
        core.tabs[0].document().is_some_and(|d| d.revision == 2)
    });
    side.app.frame();
    let mut left = page;
    left["revision"] = json!(2);
    assert_eq!(side.selection(), left);
    side.app.core.act(Action::Close(1), None);
    side.app.core.act(Action::Close(0), None);
    assert_eq!(side.selection(), nothing(), "the last tab is closed");
    side.app.core.quit();
}
