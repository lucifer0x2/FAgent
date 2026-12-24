//! `import_asset` `url` ignores proxy settings in the environment (Task 56). Its own test binary:
//! the proxy variables are process-wide and would reach every other test's HTTP client.
#[allow(dead_code)]
mod support;
#[allow(dead_code)]
mod url_support;
use serde_json::json;
use support::Server;

#[tokio::test]
async fn proxy_variables_do_not_route_url_imports() {
    let assets = url_support::serve().await;
    let proxy = url_support::serve().await;
    let proxy_url = format!("http://127.0.0.1:{}", proxy.port);
    // The test client reaches the MCP server on 127.0.0.1 directly; the import names
    // `localhost`, which the variables below would send through the proxy.
    for key in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        std::env::set_var(key, &proxy_url);
    }
    std::env::set_var("NO_PROXY", "127.0.0.1");
    std::env::set_var("no_proxy", "127.0.0.1");
    let s = Server::configured(|c| c.url_import.allow_loopback = true).await;
    let p = s.project().await;
    let url = format!("http://localhost:{}/ok.png", assets.port);
    let imported = s
        .call(
            "import_asset",
            json!({"projectId":p,"expectedRevision":0,"idempotencyKey":"k","mediaType":"image/png","url":url}),
        )
        .await;
    assert_eq!(imported["committedRevision"], 1, "{imported}");
    assert_eq!(assets.hits(), 1);
    assert_eq!(proxy.hits(), 0);
}
