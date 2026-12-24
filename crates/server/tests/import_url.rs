//! `import_asset` with `url` (Task 56) through MCP against a local asset server. Loopback and
//! plain http are allowed only through the Rust-only `allow_loopback` test switch; with the
//! default policy every blocked URL fails before a request reaches the server.
#[allow(dead_code)]
mod support;
#[allow(dead_code)]
mod url_support;
use serde_json::{json, Value};
use std::{fs, time::Duration, time::Instant};
use support::Server;
use url_support::{serve, ttf, CAP, PNG};

async fn loopback() -> Server {
    Server::configured(|c| c.url_import.allow_loopback = true).await
}
fn args(project: &str, revision: u64, key: &str, media: &str, source: Value) -> Value {
    let mut args = json!({"projectId":project,"expectedRevision":revision,"idempotencyKey":key,"mediaType":media});
    args.as_object_mut()
        .unwrap()
        .extend(source.as_object().unwrap().clone());
    args
}
/// The error of an `import_asset` url call; it never echoes the path or query.
async fn error(s: &Server, p: &str, url: &str, media: &str) -> Value {
    let result = s
        .call("import_asset", args(p, 0, "u", media, json!({"url":url})))
        .await;
    assert!(result["error"].is_object(), "{url}: {result}");
    let message = result["error"]["message"].as_str().unwrap();
    assert!(
        !message.contains("token=") && !message.contains("/a.png"),
        "{message}"
    );
    result["error"].clone()
}
fn is(error: &Value, code: &str, field: &str) {
    assert_eq!(
        (error["code"].as_str(), error["field"].as_str()),
        (Some(code), Some(field)),
        "{error}"
    );
}

#[tokio::test]
async fn a_url_import_equals_the_base64_import_and_replays_under_its_key() {
    let assets = serve().await;
    let s = loopback().await;
    let p = s.project().await;
    let fetched = s
        .call(
            "import_asset",
            args(
                &p,
                0,
                "logo",
                "image/png",
                json!({"url":assets.url("/ok.png?token=1")}),
            ),
        )
        .await;
    assert_eq!(fetched["committedRevision"], 1, "{fetched}");
    assert_eq!(
        (
            fetched["asset"]["width"].as_u64(),
            fetched["asset"]["height"].as_u64()
        ),
        (Some(1), Some(1))
    );
    let replay = s
        .call(
            "import_asset",
            args(&p, 0, "logo", "image/png", json!({"base64":PNG})),
        )
        .await;
    assert_eq!(replay["replayed"], true, "{replay}");
    assert_eq!(replay["asset"], fetched["asset"]);
    // Content-Type may be absent; the request carried no credentials or cookies.
    let untyped = s
        .call(
            "import_asset",
            args(
                &p,
                1,
                "untyped",
                "image/png",
                json!({"url":assets.url("/untyped.png")}),
            ),
        )
        .await;
    assert_eq!(untyped["asset"], fetched["asset"], "{untyped}");
    for (_, headers) in assets.seen.headers.lock().unwrap().iter() {
        assert_eq!(headers["user-agent"], "fagent-asset-import");
        assert_eq!(headers["accept-encoding"], "identity");
        for absent in ["authorization", "cookie", "referer", "proxy-authorization"] {
            assert!(!headers.contains_key(absent), "{absent}");
        }
    }
}

#[tokio::test]
async fn blocked_addresses_never_reach_the_server_by_default() {
    let assets = serve().await;
    let s = Server::start().await;
    let p = s.project().await;
    let port = assets.port;
    for url in [
        format!("https://127.0.0.1:{port}/a.png"),
        format!("https://localhost:{port}/a.png"),
        format!("https://[::1]:{port}/a.png"),
        format!("https://2130706433:{port}/a.png"),
        format!("https://0x7f.1:{port}/a.png"),
        format!("https://[::ffff:127.0.0.1]:{port}/a.png"),
        format!("http://127.0.0.1:{port}/a.png"),
        format!("http://localhost:{port}/a.png"),
        "https://0.0.0.0/a.png".into(),
        "https://10.1.2.3/a.png".into(),
        "https://172.16.0.1/a.png".into(),
        "https://192.168.1.1/a.png".into(),
        "https://169.254.169.254/a.png?token=x".into(),
        "https://100.64.0.1/a.png".into(),
        "https://224.0.0.1/a.png".into(),
        "https://255.255.255.255/a.png".into(),
        "https://[fd00::1]/a.png".into(),
        "https://[fe80::1]/a.png".into(),
        "https://[ff02::1]/a.png".into(),
        "https://[64:ff9b::a00:1]/a.png".into(),
        "http://example.com/a.png".into(),
        "ftp://example.com/a.png".into(),
        "file:///etc/hosts".into(),
        format!("data:image/png;base64,{PNG}"),
        "https://u:p@example.com/a.png".into(),
    ] {
        is(
            &error(&s, &p, &url, "image/png").await,
            "URL_REJECTED",
            "url",
        );
    }
    assert_eq!(assets.hits(), 0);
    assert_eq!(
        s.call("list_assets", json!({"projectId":p})).await["items"],
        json!([])
    );
}

#[tokio::test]
async fn redirects_are_rechecked_and_limited_to_three() {
    let assets = serve().await;
    let s = loopback().await;
    let p = s.project().await;
    for path in ["/to-private", "/to-mapped", "/to-file", "/chain/4"] {
        is(
            &error(&s, &p, &assets.url(path), "image/png").await,
            "URL_REJECTED",
            "url",
        );
    }
    // /chain/4 stops after 3 redirects: 4 requests, the fifth is never sent.
    let served = |prefix: &str| {
        let seen = assets.seen.headers.lock().unwrap();
        seen.iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .count()
    };
    assert_eq!(served("/chain/"), 4);
    assert_eq!(
        served("/ok.png"),
        0,
        "the mapped-address hop was never sent"
    );
    let ok = s
        .call(
            "import_asset",
            args(
                &p,
                0,
                "chain",
                "image/png",
                json!({"url":assets.url("/chain/3")}),
            ),
        )
        .await;
    assert_eq!(ok["committedRevision"], 1, "{ok}");
    // A cookie set on one hop is not sent on the next.
    let cookie = s
        .call(
            "import_asset",
            args(
                &p,
                1,
                "cookie",
                "image/png",
                json!({"url":assets.url("/cookie")}),
            ),
        )
        .await;
    assert_eq!(cookie["replayed"], false, "{cookie}");
    let seen = assets.seen.headers.lock().unwrap();
    assert!(seen.iter().any(|(path, _)| path == "/ok.png"));
    assert!(seen
        .iter()
        .all(|(_, headers)| !headers.contains_key("cookie")));
}

#[tokio::test]
async fn responses_are_checked_for_type_encoding_status_size_and_time() {
    let assets = serve().await;
    let s = Server::configured(|c| {
        c.url_import.allow_loopback = true;
        c.url_import.total_timeout = Duration::from_secs(1);
    })
    .await;
    let p = s.project().await;
    for path in ["/html", "/svg", "/gzip"] {
        is(
            &error(&s, &p, &assets.url(path), "image/png").await,
            "URL_REJECTED",
            "url",
        );
    }
    is(
        &error(&s, &p, &assets.url("/jpeg-as-png"), "image/png").await,
        "VALIDATION_FAILED",
        "mediaType",
    );
    let missing = error(&s, &p, &assets.url("/missing"), "image/png").await;
    is(&missing, "URL_FETCH_FAILED", "url");
    assert!(
        missing["message"].as_str().unwrap().contains("404"),
        "{missing}"
    );
    for path in ["/big-length", "/big-chunked"] {
        let started = Instant::now();
        is(
            &error(&s, &p, &assets.url(path), "font/ttf").await,
            "VALIDATION_FAILED",
            "url",
        );
        assert!(started.elapsed() < Duration::from_secs(1), "{path}");
    }
    let started = Instant::now();
    is(
        &error(&s, &p, &assets.url("/slow"), "image/png").await,
        "URL_FETCH_FAILED",
        "url",
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    // Nothing reached closed ports: a refused connection is a fetch failure.
    is(
        &error(&s, &p, "http://127.0.0.1:9/a.png", "image/png").await,
        "URL_FETCH_FAILED",
        "url",
    );
}

#[tokio::test]
async fn the_kill_switch_rejects_every_url() {
    let assets = serve().await;
    let s = Server::configured(|c| {
        c.url_import.allow_loopback = true;
        c.url_import.enabled = false;
    })
    .await;
    let p = s.project().await;
    is(
        &error(&s, &p, &assets.url("/ok.png"), "image/png").await,
        "URL_REJECTED",
        "url",
    );
    assert_eq!(assets.hits(), 0);
}

#[tokio::test]
async fn url_is_one_import_asset_source_and_never_an_import_assets_item() {
    let assets = serve().await;
    let s = loopback().await;
    let p = s.project().await;
    let both = s
        .call(
            "import_asset",
            args(
                &p,
                0,
                "both",
                "image/png",
                json!({"url":assets.url("/ok.png"),"base64":PNG}),
            ),
        )
        .await;
    assert_eq!(both["error"]["code"], "INVALID_REQUEST", "{both}");
    let many = s
        .call(
            "import_assets",
            json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"many","items":[
                {"base64":PNG,"mediaType":"image/png"},
                {"url":assets.url("/ok.png"),"mediaType":"image/png"}]}),
        )
        .await;
    assert_eq!(many["error"]["code"], "INVALID_REQUEST", "{many}");
    assert_eq!(many["error"]["field"], "items[1].url", "{many}");
    assert_eq!(assets.hits(), 0);
}

#[tokio::test]
async fn assets_of_exactly_24_mib_import_by_url_path_and_copy() {
    let assets = serve().await;
    let s = loopback().await;
    let p = s.project().await;
    let fetched = s
        .call(
            "import_asset",
            args(
                &p,
                0,
                "url",
                "font/ttf",
                json!({"url":assets.url("/largest.ttf")}),
            ),
        )
        .await;
    assert_eq!(fetched["asset"]["byteSize"], CAP, "{fetched}");
    is(
        &error(&s, &p, &assets.url("/over.ttf"), "font/ttf").await,
        "VALIDATION_FAILED",
        "url",
    );
    let inbox = s.root.path().join("test-project/inbox");
    fs::write(inbox.join("largest.ttf"), ttf(CAP)).unwrap();
    let path = s
        .call(
            "import_asset",
            args(&p, 1, "path", "font/ttf", json!({"path":"largest.ttf"})),
        )
        .await;
    assert_eq!(path["replayed"], false, "{path}");
    assert_eq!(path["asset"], fetched["asset"]);
    let copy = s
        .call("create_project", json!({"slug":"copy","name":"Copy"}))
        .await["projectId"]
        .clone();
    let id = fetched["asset"]["id"].clone();
    let copied = s
        .call(
            "import_asset",
            json!({"projectId":copy,"expectedRevision":0,"idempotencyKey":"copy","sourceProjectId":p,"assetId":id}),
        )
        .await;
    assert_eq!(copied["asset"]["byteSize"], CAP, "{copied}");
}

#[tokio::test]
async fn an_unknown_project_fails_before_any_download() {
    let assets = serve().await;
    let s = loopback().await;
    let url = assets.url("/ok.png");
    let result = s
        .call(
            "import_asset",
            args("p_missing", 0, "k", "image/png", json!({"url":url})),
        )
        .await;
    assert_eq!(result["error"]["code"], "PROJECT_NOT_FOUND", "{result}");
    assert_eq!(assets.hits(), 0);
}
