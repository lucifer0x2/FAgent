//! URL checks before any I/O, resolver vetting, redirect hops and the capped body reader.
//! Everything is local: a fake resolver and, where a request is needed, a 127.0.0.1 server.
use super::{policy, read_capped, Chunks, Fetcher, Lookup, Resolver, UrlImport, SNIFF_BYTES};
use crate::error::Result;
use axum::body::Bytes;
use axum::http::{header, HeaderMap, HeaderValue};
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Answers every name with `ips` and counts lookups; `None` panics, proving no lookup ran.
struct Fake {
    ips: Option<Vec<IpAddr>>,
    calls: AtomicUsize,
}
impl Fake {
    fn new(ips: Option<&[&str]>) -> Arc<Self> {
        let ips = ips.map(|ips| ips.iter().map(|ip| ip.parse().unwrap()).collect());
        Arc::new(Self {
            ips,
            calls: AtomicUsize::new(0),
        })
    }
}
impl Resolver for Fake {
    fn lookup(&self, host: String) -> Lookup {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let ips = self
            .ips
            .clone()
            .unwrap_or_else(|| panic!("looked up {host}"));
        Box::pin(async move { Ok(ips) })
    }
}

fn code(result: Result<Vec<u8>>) -> (String, Option<String>, String) {
    let error = result.expect_err("fetch should fail");
    (
        error.0.code.clone(),
        error.0.field.clone(),
        error.0.message.clone(),
    )
}

#[tokio::test]
async fn schemes_credentials_and_literals_are_rejected_before_any_lookup() {
    let fetcher = Fetcher::with_resolver(UrlImport::default(), Fake::new(None));
    let long = format!("https://example.com/{}", "a".repeat(2048));
    for url in [
        "http://example.com/a.png",
        "ftp://example.com/a.png",
        "file:///etc/hosts",
        "data:image/png;base64,iVBORw==",
        "javascript:alert(1)",
        "https://u:p@example.com/a.png",
        "https://u@example.com/a.png",
        "https://:p@example.com/a.png",
        "not a url",
        "",
        "https://127.0.0.1/",
        "https://2130706433/",
        "https://0x7f.1/",
        "https://0177.0.0.1/",
        "https://127.1/",
        "https://0.0.0.0/",
        "https://0/",
        "https://10.1.2.3/",
        "https://169.254.169.254/latest/meta-data/",
        "https://[::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://[::ffff:7f00:1]/",
        "https://[64:ff9b::a00:1]/",
        "https://[fe80::1]/",
        long.as_str(),
    ] {
        let (code, field, message) = code(fetcher.fetch(url, "image/png", 1024).await);
        assert_eq!(
            (code.as_str(), field.as_deref()),
            ("URL_REJECTED", Some("url")),
            "{url}"
        );
        assert!(
            !message.contains("meta-data") && !message.contains("aaaa"),
            "{message}"
        );
    }
}

#[test]
fn the_2048_character_limit_is_inclusive() {
    let policy = UrlImport::default();
    let at = |len: usize| format!("https://example.com/{}", "a".repeat(len - 20));
    assert_eq!(at(2048).len(), 2048);
    assert!(policy::parse(&at(2048), &policy).is_ok());
    assert!(policy::parse(&at(2049), &policy).is_err());
    assert!(policy::parse("https://8.8.8.8/a.png", &policy).is_ok());
    assert!(policy::parse("https://[2606:4700::1]/a.png", &policy).is_ok());
}

#[tokio::test]
async fn turned_off_rejects_without_a_lookup() {
    let policy = UrlImport {
        enabled: false,
        ..UrlImport::default()
    };
    let fetcher = Fetcher::with_resolver(policy, Fake::new(None));
    let (code, ..) = code(
        fetcher
            .fetch("https://example.com/a.png", "image/png", 9)
            .await,
    );
    assert_eq!(code, "URL_REJECTED");
}

#[tokio::test]
async fn one_blocked_answer_rejects_the_host() {
    for answer in [
        &["8.8.8.8", "10.0.0.1"][..],
        &["2606:4700::1", "::1"],
        &["127.0.0.1"],
        &["169.254.169.254"],
    ] {
        let resolver = Fake::new(Some(answer));
        let fetcher = Fetcher::with_resolver(UrlImport::default(), resolver.clone());
        let fetched = fetcher.fetch("https://assets.test/a.png?token=secret", "image/png", 9);
        let (code, field, message) = code(fetched.await);
        assert_eq!(
            (code.as_str(), field.as_deref()),
            ("URL_REJECTED", Some("url")),
            "{answer:?}"
        );
        assert!(
            message.contains("assets.test") && !message.contains("secret"),
            "{message}"
        );
        assert_eq!(resolver.calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn redirects_never_downgrade_from_https() {
    let loopback = UrlImport {
        allow_loopback: true,
        ..UrlImport::default()
    };
    let url = |u: &str| reqwest::Url::parse(u).unwrap();
    let from = url("https://assets.test/a");
    assert!(policy::check_hop(&from, &url("http://127.0.0.1/b"), &loopback).is_err());
    assert!(policy::check_hop(&from, &url("https://127.0.0.1/b"), &loopback).is_ok());
    assert!(policy::check_hop(&from, &url("https://10.0.0.1/b"), &loopback).is_err());
    let plain = url("http://127.0.0.1/a");
    assert!(policy::check_hop(&plain, &url("http://127.0.0.1/b"), &loopback).is_ok());
    let default = UrlImport::default();
    assert!(policy::check_hop(&from, &url("https://127.0.0.1/b"), &default).is_err());
    assert!(policy::check_hop(&from, &url("https://u:p@assets.test/b"), &default).is_err());
}

#[test]
fn content_type_must_match_the_declared_type_or_an_alias() {
    let check = |content_type: Option<&str>, encoding: Option<&str>, media: &str| {
        let mut headers = HeaderMap::new();
        if let Some(value) = content_type {
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(value).unwrap());
        }
        if let Some(value) = encoding {
            headers.insert(
                header::CONTENT_ENCODING,
                HeaderValue::from_str(value).unwrap(),
            );
        }
        policy::check_headers(&headers, media).map_err(|e| e.0.code)
    };
    for (content_type, media) in [
        (None, "image/png"),
        (Some("image/png"), "image/png"),
        (Some("IMAGE/PNG; charset=binary"), "image/png"),
        (Some("application/octet-stream"), "font/woff2"),
        (Some("image/jpg"), "image/jpeg"),
        (Some("font/sfnt"), "font/ttf"),
        (Some("application/vnd.ms-opentype"), "font/otf"),
        (Some("application/font-woff2"), "font/woff2"),
    ] {
        assert_eq!(
            check(content_type, None, media),
            Ok(()),
            "{content_type:?} {media}"
        );
    }
    assert_eq!(
        check(Some("image/png"), Some("identity"), "image/png"),
        Ok(())
    );
    for (content_type, encoding, media) in [
        (Some("text/html"), None, "image/png"),
        (Some("image/svg+xml"), None, "image/png"),
        (Some("image/jpeg"), None, "image/png"),
        (Some("font/sfnt"), None, "font/woff2"),
        (Some("image/png"), Some("gzip"), "image/png"),
        (None, Some("br"), "image/png"),
    ] {
        let result = check(content_type, encoding, media);
        assert_eq!(
            result,
            Err("URL_REJECTED".into()),
            "{content_type:?} {encoding:?}"
        );
    }
}

/// Yields `chunks` in order, then ends; polling past `limit` chunks panics.
struct Body {
    chunks: Vec<Vec<u8>>,
    polled: usize,
    limit: usize,
}
impl Chunks for Body {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>> {
        assert!(self.polled < self.limit, "read past the point of failure");
        self.polled += 1;
        Ok(self.chunks.get(self.polled - 1).cloned().map(Bytes::from))
    }
}
fn png_head() -> Vec<u8> {
    let mut head = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    head.resize(SNIFF_BYTES, 0);
    head
}

#[tokio::test]
async fn read_capped_stops_at_the_chunk_that_crosses_the_cap() {
    const MIB: usize = 1024 * 1024;
    let mut first = png_head();
    first.resize(MIB, 0);
    let mut body = Body {
        chunks: vec![
            first,
            vec![0; MIB],
            vec![0; MIB],
            vec![0; MIB],
            vec![0; MIB],
        ],
        polled: 0,
        limit: 4,
    };
    let error = read_capped(&mut body, 3 * MIB + 10, 0, "image/png")
        .await
        .unwrap_err();
    assert_eq!(
        (error.0.code.as_str(), error.0.field.as_deref()),
        ("VALIDATION_FAILED", Some("url"))
    );
    assert_eq!(body.polled, 4);
    // Exactly the cap is accepted.
    let mut body = Body {
        chunks: vec![png_head(), vec![0; 36]],
        polled: 0,
        limit: 3,
    };
    // Content-Length presizes the buffer, never beyond the cap.
    let bytes = read_capped(&mut body, 100, 100, "image/png").await.unwrap();
    assert_eq!((bytes.len(), bytes.capacity()), (100, 100));
}

#[tokio::test]
async fn read_capped_aborts_on_a_wrong_signature_after_64_bytes() {
    // JPEG bytes declared as PNG, split so the sniff runs only once 64 bytes are in.
    let mut jpeg = b"\xff\xd8\xff\xe0".to_vec();
    jpeg.resize(80, 0);
    let mut body = Body {
        chunks: vec![jpeg[..10].to_vec(), jpeg[10..].to_vec(), vec![0; 1024]],
        polled: 0,
        limit: 2,
    };
    let error = read_capped(&mut body, 1 << 20, 0, "image/png")
        .await
        .unwrap_err();
    assert_eq!(error.0.code, "VALIDATION_FAILED");
    assert_eq!(error.0.field.as_deref(), Some("mediaType"));
    // A short body is checked whole at its end.
    let mut body = Body {
        chunks: vec![b"wOF2".to_vec()],
        polled: 0,
        limit: 2,
    };
    assert!(read_capped(&mut body, 1 << 20, 0, "font/woff2")
        .await
        .is_err());
}

/// A plain-http server on 127.0.0.1 answering `/hop/<n>` with a redirect to `/hop/<n-1>`
/// (on host `assets.test`) and `/hop/0` with a PNG.
async fn serve() -> u16 {
    use axum::{extract::Path, response::IntoResponse, routing::get, Router};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = Router::new().route(
        "/hop/{n}",
        get(move |Path(n): Path<u32>| async move {
            if n == 0 {
                return ([(header::CONTENT_TYPE, "image/png")], png_head()).into_response();
            }
            let next = format!("http://assets.test:{port}/hop/{}", n - 1);
            (axum::http::StatusCode::FOUND, [(header::LOCATION, next)]).into_response()
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    port
}

#[tokio::test]
async fn names_resolve_once_per_hop_and_reach_only_vetted_addresses() {
    let port = serve().await;
    let policy = UrlImport {
        allow_loopback: true,
        ..UrlImport::default()
    };
    let resolver = Fake::new(Some(&["127.0.0.1"]));
    let fetcher = Fetcher::with_resolver(policy.clone(), resolver.clone());
    let url = format!("http://assets.test:{port}/hop/2");
    let bytes = fetcher.fetch(&url, "image/png", 1024).await.unwrap();
    assert_eq!(bytes, png_head());
    assert_eq!(resolver.calls.load(Ordering::SeqCst), 3);
    // The same name answered with a private address is never connected to.
    let resolver = Fake::new(Some(&["127.0.0.1", "10.0.0.1"]));
    let fetcher = Fetcher::with_resolver(policy, resolver);
    let (code, ..) = code(fetcher.fetch(&url, "image/png", 1024).await);
    assert_eq!(code, "URL_REJECTED");
}

#[test]
fn every_content_encoding_and_content_type_header_is_checked() {
    let check = |pairs: &[(header::HeaderName, &str)]| {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(name, HeaderValue::from_str(value).unwrap());
        }
        policy::check_headers(&headers, "image/png").map_err(|e| e.0.code)
    };
    let (encoding, kind) = (header::CONTENT_ENCODING, header::CONTENT_TYPE);
    assert_eq!(
        check(&[
            (encoding.clone(), "identity"),
            (encoding.clone(), "Identity")
        ]),
        Ok(())
    );
    for rejected in [
        vec![(encoding.clone(), "identity"), (encoding.clone(), "gzip")],
        vec![(encoding.clone(), "identity, gzip")],
        vec![(encoding.clone(), "")],
        vec![(kind.clone(), "image/png"), (kind.clone(), "text/html")],
        vec![(kind.clone(), "image/png"), (kind.clone(), "image/png")],
    ] {
        assert_eq!(check(&rejected), Err("URL_REJECTED".into()), "{rejected:?}");
    }
}
