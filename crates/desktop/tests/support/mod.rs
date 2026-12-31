//! Services over temporary data roots and a small MCP client for their listeners.
use fagent_desktop::service::{Applied, DatabaseTarget, Service, Target};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

pub mod app;
pub mod fake_agents;

pub fn local(root: &Path, mcp: Option<u16>) -> Target {
    Target::Local {
        database: DatabaseTarget::Sqlite {
            root: root.to_path_buf(),
        },
        mcp,
    }
}

/// A service that never looks at a port the test did not open.
pub fn service() -> Service {
    Service::new(PathBuf::from("no-workspace")).with_known_ports(Vec::new())
}

pub async fn started(root: &Path, mcp: Option<u16>) -> Service {
    let mut service = service();
    let applied = service.apply(local(root, mcp)).await.unwrap();
    assert_eq!(applied, Applied::Switched);
    service
}

/// A loopback port that was free a moment ago.
pub fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// The next item of a stream, or a panic after a few seconds.
pub async fn next<T>(stream: &mut (impl futures_util::Stream<Item = T> + Unpin)) -> T {
    tokio::time::timeout(Duration::from_secs(10), stream.next())
        .await
        .expect("a change within 10 s")
        .expect("an open stream")
}

pub struct Mcp {
    client: reqwest::Client,
    url: String,
    session: String,
    sequence: AtomicU64,
}

impl Mcp {
    /// An agent connected to the listener of `service`.
    pub async fn connect(service: &Service) -> Self {
        Self::at(&service.status().mcp_url().expect("MCP is on")).await
    }

    /// An agent connected to an MCP URL.
    pub async fn at(url: &str) -> Self {
        let url = url.to_owned();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let response = client
            .post(&url)
            .header("accept", "application/json, text/event-stream")
            .json(
                &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"fagent-desktop-test","version":"1"}}}),
            )
            .send()
            .await
            .unwrap();
        assert!(response.status().is_success(), "{}", response.status());
        let session = response.headers()["mcp-session-id"]
            .to_str()
            .unwrap()
            .to_owned();
        response.text().await.unwrap();
        let mcp = Self {
            client,
            url,
            session,
            sequence: AtomicU64::new(2),
        };
        mcp.post(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await;
        mcp
    }

    async fn post(&self, body: Value) -> String {
        let response = self
            .client
            .post(&self.url)
            .header("accept", "application/json, text/event-stream")
            .header("mcp-session-id", &self.session)
            .header("mcp-protocol-version", "2025-11-25")
            .json(&body)
            .send()
            .await
            .unwrap();
        assert!(response.status().is_success(), "{}", response.status());
        response.text().await.unwrap()
    }

    async fn rpc(&self, method: &str, params: Value) -> Value {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let text = self
            .post(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await;
        let raw = text
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .find(|line| !line.is_empty())
            .unwrap_or(&text);
        let value: Value = serde_json::from_str(raw).unwrap();
        assert!(value.get("error").is_none(), "{value}");
        value["result"].clone()
    }

    /// The names of the tools an agent gets.
    pub async fn tools(&self) -> Vec<String> {
        let listed = self.rpc("tools/list", json!({})).await;
        let tools = listed["tools"].as_array().unwrap().iter();
        tools
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub async fn call(&self, name: &str, arguments: Value) -> Value {
        let params = json!({"name":name,"arguments":arguments});
        let result = self.rpc("tools/call", params).await;
        let content = result["structuredContent"].clone();
        assert!(content.get("error").is_none(), "{content}");
        content
    }

    /// A project with one page and one frame; its ID, at revision 1.
    pub async fn project(&self, slug: &str) -> String {
        let project = self
            .call("create_project", json!({"slug":slug,"name":slug}))
            .await["projectId"]
            .as_str()
            .unwrap()
            .to_owned();
        self.batch(
            &project,
            json!([
                {"op":"create_node","id":"page","kind":"page","parentId":null,"props":{"name":"Home"}},
                {"op":"create_node","id":"frame","kind":"frame","parentId":"page",
                 "props":{"name":"Card","width":320,"height":200,"fill":"#ffffff"}},
                {"op":"create_node","id":"text","kind":"text","parentId":"frame",
                 "props":{"text":"Crème brûlée","width":280,"height":"hug","fontId":"font_bundled",
                          "fontSize":20,"lineHeight":28}}
            ]),
        )
        .await;
        project
    }

    /// Adds icons to the frame: `icon`, a component that is a blue square in two halves, and
    /// `use`, an instance of it in green. Both are 60 × 60, at y 100. The committed revision.
    pub async fn icons(&self, project: &str) -> u64 {
        let place = |x: u32| json!({"x":x,"y":100,"width":60,"height":60});
        let mut icon = place(20);
        icon["component"] = json!({"name":"Block"});
        icon["fill"] = json!("#2050d0");
        icon["path"] = json!([{"d":"M0 0h24v12H0z"}, {"d":"M0 12h24v12H0z"}]);
        let mut used = place(100);
        used["componentId"] = json!("icon");
        used["fill"] = json!("#20a060");
        self.batch(
            project,
            json!([
                {"op":"create_node","id":"icon","kind":"vector","parentId":"frame","props":icon},
                {"op":"create_node","id":"use","kind":"instance","parentId":"frame","props":used}
            ]),
        )
        .await
    }

    /// Commits `operations`; the committed revision.
    pub async fn batch(&self, project: &str, operations: Value) -> u64 {
        let key = self.sequence.fetch_add(1, Ordering::Relaxed);
        self.call(
            "apply_batch",
            json!({"projectId":project,"idempotencyKey":format!("key-{key}"),
                "operations":operations}),
        )
        .await["committedRevision"]
            .as_u64()
            .unwrap()
    }

    /// A one-property edit of the frame.
    pub async fn edit(&self, project: &str, fill: &str) -> u64 {
        self.batch(
            project,
            json!([{"op":"update_node","id":"frame","props":{"fill":fill}}]),
        )
        .await
    }
}
