//! A plain-http asset server on 127.0.0.1 for `import_asset` `url` tests. It counts every
//! request and keeps its headers, so a test can prove a blocked URL never reached it.
use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::StreamExt;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

pub const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII=";
pub const MIB: usize = 1024 * 1024;
pub const CAP: usize = 24 * MIB;

pub fn png() -> Vec<u8> {
    STANDARD.decode(PNG).unwrap()
}
/// A TTF-signed file of `len` bytes: enough for storage, which registers no font here.
pub fn ttf(len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    bytes[..4].copy_from_slice(&[0, 1, 0, 0]);
    bytes
}

#[derive(Default)]
pub struct Seen {
    pub hits: AtomicUsize,
    pub headers: Mutex<Vec<(String, HeaderMap)>>,
}
pub struct Assets {
    pub port: u16,
    pub seen: Arc<Seen>,
}
impl Assets {
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
    pub fn hits(&self) -> usize {
        self.seen.hits.load(Ordering::SeqCst)
    }
}

pub async fn serve() -> Assets {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Seen::default());
    let app = Router::new()
        .fallback(answer)
        .with_state((port, seen.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Assets { port, seen }
}

fn typed(content_type: &str, body: impl Into<Body>) -> Response {
    (
        [(header::CONTENT_TYPE, content_type.to_owned())],
        body.into(),
    )
        .into_response()
}
fn redirect(status: StatusCode, location: String) -> Response {
    (status, [(header::LOCATION, location)]).into_response()
}
/// Infinite 1 MiB chunks after a valid TTF header, with no Content-Length.
fn endless() -> Body {
    let chunks = futures_util::stream::iter(0..).map(|i: usize| {
        let chunk = if i == 0 { ttf(MIB) } else { vec![0; MIB] };
        Ok::<_, std::io::Error>(Bytes::from(chunk))
    });
    Body::from_stream(chunks)
}
async fn answer(State((port, seen)): State<(u16, Arc<Seen>)>, request: Request) -> Response {
    seen.hits.fetch_add(1, Ordering::SeqCst);
    let path = request.uri().path().to_owned();
    seen.headers
        .lock()
        .unwrap()
        .push((path.clone(), request.headers().clone()));
    let base = format!("http://127.0.0.1:{port}");
    if let Some(n) = path.strip_prefix("/chain/") {
        let n: u32 = n.parse().unwrap();
        return match n {
            0 => typed("image/png", png()),
            n => redirect(StatusCode::FOUND, format!("{base}/chain/{}", n - 1)),
        };
    }
    match path.as_str() {
        "/ok.png" => typed("image/png", png()),
        "/untyped.png" => png().into_response(),
        "/largest.ttf" => typed("font/ttf", ttf(CAP)),
        "/over.ttf" => typed("application/octet-stream", ttf(CAP + 1)),
        "/html" => typed("text/html", "<html></html>"),
        "/svg" => typed("image/svg+xml", "<svg xmlns='http://www.w3.org/2000/svg'/>"),
        "/gzip" => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CONTENT_ENCODING, "gzip"),
            ],
            png(),
        )
            .into_response(),
        "/jpeg-as-png" => {
            let mut jpeg = b"\xff\xd8\xff\xe0".to_vec();
            jpeg.resize(4096, 0);
            typed("image/png", jpeg)
        }
        "/big-length" => Response::builder()
            .header(header::CONTENT_TYPE, "font/ttf")
            .header(header::CONTENT_LENGTH, (CAP + 1).to_string())
            .body(Body::from_stream(futures_util::stream::pending::<
                Result<Bytes, std::io::Error>,
            >()))
            .unwrap(),
        "/big-chunked" => typed("font/ttf", endless()),
        "/slow" => {
            tokio::time::sleep(Duration::from_secs(10)).await;
            typed("image/png", png())
        }
        "/missing" => StatusCode::NOT_FOUND.into_response(),
        "/to-private" => redirect(StatusCode::FOUND, "http://10.0.0.1/a.png".into()),
        "/to-mapped" => redirect(
            StatusCode::MOVED_PERMANENTLY,
            format!("http://[::ffff:127.0.0.1]:{port}/ok.png"),
        ),
        "/to-file" => redirect(StatusCode::TEMPORARY_REDIRECT, "file:///etc/hosts".into()),
        "/cookie" => (
            StatusCode::SEE_OTHER,
            [
                (header::SET_COOKIE, "session=secret; Path=/".to_owned()),
                (header::LOCATION, format!("{base}/ok.png")),
            ],
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
