//! Another FAgent server over its documented HTTP API and SSE (`docs/CONTRACT.md`): a local
//! listener at a loopback URL, or a public viewer at its HTTPS origin, with its password when it
//! asks for one. The password and the session cookie stay in memory and never appear in an
//! error message.
use super::{
    sse::{Event, Parser},
    Change, Design, Export, ProjectRef, Result, SnapshotRead, Source, SourceError,
};
use fagent_server::embed::fagent_info;
use fagent_storage::MAX_ASSET_BYTES;
use futures_util::{future::BoxFuture, stream::BoxStream, FutureExt, StreamExt};
use reqwest::{header, Client, Method, RequestBuilder, Response, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

mod export;

const COOKIE: &str = "__Host-fagent_viewer";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the server may stay silent, before an answer and within it. A large download on a slow
/// link takes as long as it takes.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Bound on opening an event stream, a new sign-in and a refusal's text included: the server
/// answers at once and then keeps the stream open. Also on connecting, which asks for as little.
const STREAM_OPEN: Duration = Duration::from_secs(15);
/// The server sends a heartbeat every 10 s: a stream silent for longer than this is dead.
const STREAM_SILENCE: Duration = Duration::from_secs(35);
/// Pages of the project list that are read: 10,000 projects of a FAgent server.
const MAX_PAGES: usize = 100;
/// The largest snapshot.
const MAX_SNAPSHOT: usize = 256 * 1024 * 1024;
/// The largest font or exported file. Images have [`MAX_ASSET_BYTES`].
const MAX_FILE: usize = 64 * 1024 * 1024;
/// The largest of all other answers, errors included.
const MAX_JSON: usize = 4 * 1024 * 1024;
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);

const LIVE_DISABLED: &str = "PUBLIC_LIVE_DISABLED";
const AUTH_REQUIRED: &str = "VIEWER_AUTH_REQUIRED";

/// What an external server reported about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteInfo {
    /// `None` for a server older than the `server` field.
    pub version: Option<String>,
    pub read_only: bool,
    pub live_updates: bool,
    /// The server is password protected (and accepted the configured password).
    pub password_required: bool,
}

#[derive(Clone)]
pub struct RemoteSource {
    inner: Arc<Inner>,
}

struct Inner {
    client: Client,
    origin: Url,
    password: Option<String>,
    session: Mutex<Option<String>>,
    /// Held while one request signs in for all of them.
    signing_in: tokio::sync::Mutex<()>,
    /// [`STREAM_OPEN`], shorter in tests.
    stream_open: Duration,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectPage {
    projects: Vec<ProjectRef>,
    next_cursor: Option<String>,
}

/// Parses an external server URL: `http(s)://host[:port]`, nothing else.
pub fn parse_origin(text: &str) -> Result<Url> {
    let invalid = |message: &str| SourceError::new("INVALID_URL", message);
    let url = Url::parse(text.trim())
        .map_err(|_| invalid("Enter a full URL, for example http://127.0.0.1:3847"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid("The URL must start with http:// or https://"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid(
            "Enter the password in its own field, not in the URL",
        ));
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return Err(invalid("The URL must not have a path"));
    }
    Ok(url)
}

/// The numeric address or `localhost` of `url` is this machine.
pub fn is_loopback(url: &Url) -> bool {
    match url.host_str() {
        Some("localhost") => true,
        Some(host) => address(host).is_some_and(|ip| ip.is_loopback()),
        None => false,
    }
}

/// `url` leads to this machine's `listener`, however its address is written.
pub fn is_same_listener(url: &Url, listener: SocketAddr) -> bool {
    let host = url.host_str().unwrap_or_default();
    let same_host = match address(host) {
        Some(ip) => ip.to_canonical() == listener.ip(),
        None => host == "localhost",
    };
    same_host && url.port_or_known_default() == Some(listener.port())
}

/// Plain HTTP to a host that is neither this machine nor on a private network.
pub fn is_exposed(url: &Url) -> bool {
    let private = url
        .host_str()
        .and_then(address)
        .is_some_and(|ip| match ip.to_canonical() {
            IpAddr::V4(ip) => ip.is_private() || ip.is_link_local(),
            IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
        });
    url.scheme() == "http" && !is_loopback(url) && !private
}

fn address(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

impl RemoteSource {
    /// Checks that a FAgent server answers at `origin` and signs in when it needs a password.
    pub async fn connect(origin: &str, password: Option<String>) -> Result<(Self, RemoteInfo)> {
        let origin = parse_origin(origin)?;
        let mut builder = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(REQUEST_TIMEOUT)
            // A redirect could carry the session to another host.
            .redirect(reqwest::redirect::Policy::none());
        if is_loopback(&origin) {
            builder = builder.no_proxy();
        }
        let client = builder
            .build()
            .map_err(|_| SourceError::new("INTERNAL_ERROR", "HTTP client unavailable"))?;
        let source = Self {
            inner: Arc::new(Inner {
                client,
                origin,
                password: password.filter(|password| !password.is_empty()),
                session: Mutex::new(None),
                signing_in: Default::default(),
                stream_open: STREAM_OPEN,
            }),
        };
        let info = tokio::time::timeout(STREAM_OPEN, source.inner.identify());
        let info = info.await.map_err(|_| silent())??;
        Ok((source, info))
    }
}

impl Inner {
    fn url(&self, segments: &[&str]) -> Url {
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .expect("an http URL has path segments")
            .clear()
            .extend(["api", "v1"])
            .extend(segments);
        url
    }

    fn request(&self, method: Method, url: Url) -> RequestBuilder {
        let request = self.client.request(method, url);
        match &*self.session.lock().expect("session lock") {
            Some(token) => request.header(header::COOKIE, format!("{COOKIE}={token}")),
            None => request,
        }
    }

    async fn identify(&self) -> Result<RemoteInfo> {
        let response = self
            .request(Method::GET, self.url(&["viewer"]))
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(unreachable)?;
        let not_fagent =
            || SourceError::new("INVALID_RESPONSE", "No FAgent server answers at this URL");
        if !response.status().is_success() {
            // A FAgent listener rejects a Host it does not serve with its own error.
            let error = failure(response).await;
            return Err(match error.code.as_str() {
                "HTTP_ERROR" => not_fagent(),
                _ => error,
            });
        }
        let viewer: Value = read_json(response).await.map_err(|_| not_fagent())?;
        let server = fagent_info(&viewer).ok_or_else(not_fagent)?;
        let auth = self
            .send(|| self.request(Method::GET, self.url(&["viewer", "auth"])))
            .await?;
        let auth: Value = read_json(auth).await.map_err(|_| not_fagent())?;
        let password_required = auth["required"] == true;
        if password_required && auth["authenticated"] != true {
            self.sign_in().await?;
        }
        Ok(RemoteInfo {
            version: server.version,
            read_only: viewer["readOnly"] == true,
            // Servers older than the field always send live updates.
            live_updates: viewer["liveUpdates"] != false,
            password_required,
        })
    }

    async fn sign_in(&self) -> Result<()> {
        let Some(password) = &self.password else {
            return Err(SourceError::new(
                AUTH_REQUIRED,
                "This server needs its viewer password",
            ));
        };
        if self.origin.scheme() != "https" && !is_loopback(&self.origin) {
            return Err(SourceError::new(
                "INSECURE_URL",
                "The password is only sent over https:// or to this machine",
            ));
        }
        let response = self
            .client
            .post(self.url(&["viewer", "auth"]))
            .header(header::ORIGIN, self.origin.origin().ascii_serialization())
            .timeout(REQUEST_TIMEOUT)
            .json(&json!({ "password": password }))
            .send()
            .await
            .map_err(unreachable)?;
        match response.status() {
            StatusCode::UNAUTHORIZED => {
                return Err(SourceError::new(
                    AUTH_REQUIRED,
                    "The server did not accept the viewer password",
                ))
            }
            status if !status.is_success() => return Err(failure(response).await),
            _ => {}
        }
        let token = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|value| {
                let pair = value.to_str().ok()?.split(';').next()?;
                let (name, token) = pair.split_once('=')?;
                (name.trim() == COOKIE).then(|| token.to_owned())
            });
        *self.session.lock().expect("session lock") = token;
        Ok(())
    }

    fn session(&self) -> Option<String> {
        self.session.lock().expect("session lock").clone()
    }

    /// Signs in after the server refused a request with the session `refused`. Of the requests
    /// that meet the end of one session, only the first does it: a public viewer allows few
    /// attempts.
    async fn renew(&self, refused: Option<String>) -> Result<()> {
        let _first = self.signing_in.lock().await;
        if self.session() != refused {
            return Ok(());
        }
        // The others wait for it.
        let signed_in = tokio::time::timeout(self.stream_open, self.sign_in());
        signed_in.await.unwrap_or_else(|_| Err(silent()))
    }

    /// Sends the request, signing in once more when the session has expired or was revoked.
    async fn send(&self, request: impl Fn() -> RequestBuilder) -> Result<Response> {
        let mut signed_in = false;
        loop {
            let session = self.session();
            let response = request().send().await.map_err(unreachable)?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED && self.password.is_some() && !signed_in {
                signed_in = true;
                self.renew(session).await?;
                continue;
            }
            if status.is_success() || status == StatusCode::NOT_MODIFIED {
                return Ok(response);
            }
            return Err(failure(response).await);
        }
    }

    async fn bytes(&self, segments: &[&str], limit: usize) -> Result<Vec<u8>> {
        let response = self
            .send(|| self.request(Method::GET, self.url(segments)))
            .await?;
        body(response, limit).await
    }

    /// Opens an event stream. A server that takes the connection and does not answer is as
    /// lost as one that is gone.
    async fn stream(&self, url: Url) -> std::result::Result<Response, Lost> {
        tokio::time::timeout(self.stream_open, self.open(url))
            .await
            .unwrap_or(Err(Lost::Retry))
    }

    async fn open(&self, url: Url) -> std::result::Result<Response, Lost> {
        let request = || {
            self.request(Method::GET, url.clone())
                .header(header::ACCEPT, "text/event-stream")
        };
        let session = self.session();
        let mut response = request().send().await.map_err(|_| Lost::Retry)?;
        if response.status() == StatusCode::UNAUTHORIZED && self.password.is_some() {
            match self.renew(session).await {
                Ok(()) => response = request().send().await.map_err(|_| Lost::Retry)?,
                Err(error) if error.code == AUTH_REQUIRED => return Err(Lost::Refused(error)),
                Err(_) => return Err(Lost::Retry),
            }
        }
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if !status.is_client_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Lost::Retry);
        }
        let error = failure(response).await;
        // A proxy answers with a page of its own while the server behind it restarts.
        Err(match error.is_temporary() {
            true => Lost::Retry,
            false => Lost::Refused(error),
        })
    }
}

/// Why an event stream did not open.
enum Lost {
    Refused(SourceError),
    Retry,
}

fn silent() -> SourceError {
    SourceError::new("SERVER_UNREACHABLE", "The server did not answer in time")
}

/// The transport failed. The message never includes the URL (reqwest's own text does).
fn unreachable(error: reqwest::Error) -> SourceError {
    if error.is_timeout() {
        return silent();
    }
    SourceError::new("SERVER_UNREACHABLE", "The server cannot be reached")
}

/// The whole body of an answer, unless it is longer than `limit`: a server that is broken or
/// hostile must not fill this app's memory.
async fn body(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    let too_long = || SourceError::new("INVALID_RESPONSE", "The server's answer is too large");
    let length = response.content_length().unwrap_or_default();
    if length > limit as u64 {
        return Err(too_long());
    }
    let mut bytes = Vec::with_capacity(length as usize);
    while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
        if chunk.len() > limit - bytes.len() {
            return Err(too_long());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn read_json<T: DeserializeOwned>(response: Response) -> Result<T> {
    let body = body(response, MAX_JSON).await?;
    serde_json::from_slice(&body)
        .map_err(|_| SourceError::new("INVALID_RESPONSE", "The server's answer cannot be read"))
}

/// The server's own error of a failed response, or `HTTP_ERROR` for a foreign body.
async fn failure(response: Response) -> SourceError {
    let status = response.status();
    let body: Value = read_json(response).await.unwrap_or_default();
    let error = &body["error"];
    match (error["code"].as_str(), error["message"].as_str()) {
        (Some(code), Some(message)) => SourceError::new(code, message),
        _ => SourceError::new("HTTP_ERROR", format!("The server answered {status}")),
    }
}

/// Events of one open response until it ends, fails or stays silent.
fn read(response: Response) -> impl futures_util::Stream<Item = Event> + Send {
    async_stream::stream! {
        let mut body = std::pin::pin!(response.bytes_stream());
        let mut parser = Parser::default();
        while let Ok(Some(Ok(chunk))) = tokio::time::timeout(STREAM_SILENCE, body.next()).await {
            let Ok(events) = parser.push(&chunk) else { return };
            for event in events {
                yield event;
            }
        }
    }
}

impl Source for RemoteSource {
    fn projects(&self) -> BoxFuture<'_, Result<Vec<ProjectRef>>> {
        async {
            let mut projects = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..MAX_PAGES {
                let mut url = self.inner.url(&["projects"]);
                if let Some(cursor) = &cursor {
                    url.query_pairs_mut().append_pair("cursor", cursor);
                }
                let page = self
                    .inner
                    .send(|| self.inner.request(Method::GET, url.clone()))
                    .await?;
                let page: ProjectPage = read_json(page).await?;
                projects.extend(page.projects);
                match page.next_cursor {
                    // The list is ordered by slug, so a cursor that does not advance is a loop.
                    Some(next) if cursor.as_ref().is_none_or(|last| next > *last) => {
                        cursor = Some(next)
                    }
                    _ => break,
                }
            }
            Ok(projects)
        }
        .boxed()
    }

    fn snapshot<'a>(
        &'a self,
        project: &'a str,
        etag: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SnapshotRead>> {
        async move {
            let url = self.inner.url(&["projects", project, "snapshot"]);
            let response = self
                .inner
                .send(|| {
                    let request = self.inner.request(Method::GET, url.clone());
                    match etag {
                        Some(etag) => request.header(header::IF_NONE_MATCH, etag),
                        None => request,
                    }
                })
                .await?;
            if response.status() == StatusCode::NOT_MODIFIED {
                return match etag {
                    Some(_) => Ok(SnapshotRead::Unchanged),
                    None => Err(SourceError::new("INVALID_RESPONSE", "Unexpected 304")),
                };
            }
            let etag = response
                .headers()
                .get(header::ETAG)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            let json = String::from_utf8(body(response, MAX_SNAPSHOT).await?)
                .map_err(|_| SourceError::new("INVALID_RESPONSE", "The snapshot is no text"))?;
            let design = Design::Json(json);
            Ok(SnapshotRead::Snapshot { design, etag })
        }
        .boxed()
    }

    fn font<'a>(&'a self, project: &'a str, font: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        async move {
            self.inner
                .bytes(&["projects", project, "fonts", font, "download"], MAX_FILE)
                .await
        }
        .boxed()
    }

    fn asset<'a>(&'a self, project: &'a str, asset: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        async move {
            self.inner
                .bytes(&["projects", project, "assets", asset], MAX_ASSET_BYTES)
                .await
        }
        .boxed()
    }

    fn export<'a>(&'a self, export: &'a Export) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.inner.export(export).boxed()
    }

    fn follow(&self, project: &str, revision: u64) -> BoxStream<'static, Change> {
        let inner = self.inner.clone();
        let project = project.to_owned();
        async_stream::stream! {
            let mut from = revision;
            let mut retry = FIRST_RETRY;
            loop {
                let mut url = inner.url(&["projects", &project, "events"]);
                url.query_pairs_mut().append_pair("cursor", &format!("{project}:{from}"));
                match inner.stream(url).await {
                    Ok(response) => {
                        retry = FIRST_RETRY;
                        yield Change::Connected;
                        let before = from;
                        let mut events = std::pin::pin!(read(response));
                        let mut reset = false;
                        while let Some(event) = events.next().await {
                            let data: Value = serde_json::from_str(&event.data).unwrap_or_default();
                            let revision = match event.name.as_str() {
                                "commit" => data["revision"].as_u64(),
                                "reset_required" => {
                                    reset = true;
                                    data["currentRevision"].as_u64()
                                }
                                _ => None,
                            };
                            if let Some(revision) = revision {
                                from = revision;
                                yield Change::Revision(revision);
                            }
                        }
                        // The server ends the stream itself after a reset: follow again at once.
                        // A reset that leads nowhere (it cannot read its log) would come again.
                        if reset && from != before {
                            continue;
                        }
                    }
                    Err(Lost::Refused(error)) if error.code == LIVE_DISABLED => {
                        yield Change::LiveDisabled;
                        return;
                    }
                    Err(Lost::Refused(error)) => {
                        yield Change::Gone(error);
                        return;
                    }
                    Err(Lost::Retry) => {}
                }
                yield Change::Reconnecting;
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(LAST_RETRY);
            }
        }
        .boxed()
    }

    fn workspace(&self) -> BoxStream<'static, ()> {
        let inner = self.inner.clone();
        async_stream::stream! {
            let mut retry = FIRST_RETRY;
            loop {
                match inner.stream(inner.url(&["events"])).await {
                    Ok(response) => {
                        retry = FIRST_RETRY;
                        // The stream has no replay: read the list again on every open.
                        yield ();
                        let mut events = std::pin::pin!(read(response));
                        while events.next().await.is_some() {
                            yield ();
                        }
                    }
                    Err(Lost::Refused(_)) => return,
                    Err(Lost::Retry) => {}
                }
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(LAST_RETRY);
            }
        }
        .boxed()
    }
}

#[cfg(test)]
#[path = "remote/answer_tests.rs"]
mod answer_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    /// A server that answers each request with the next of `answers`, as written, and then
    /// keeps the connection open and silent.
    async fn stalling(answers: &'static [&'static str]) -> RemoteSource {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let mut open = Vec::new();
            for answer in answers.iter().cycle() {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = stream.read(&mut [0; 4096]).await;
                stream.write_all(answer.as_bytes()).await.unwrap();
                open.push(stream);
            }
        });
        RemoteSource {
            inner: Arc::new(Inner {
                client: Client::builder().no_proxy().build().unwrap(),
                origin: parse_origin(&origin).unwrap(),
                password: Some("typed".into()),
                session: Mutex::new(None),
                signing_in: Default::default(),
                stream_open: Duration::from_millis(200),
            }),
        }
    }

    #[tokio::test]
    async fn a_stream_that_does_not_open_is_lost_and_tried_again() {
        const NOTHING: &str = "";
        const SIGN_IN: &str = "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\n\r\n";
        const NO_REASON: &str = "HTTP/1.1 403 Forbidden\r\ncontent-length: 99\r\n\r\n{";
        const FOREIGN: &str = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n";
        const STREAM: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n";
        for stalled in [
            &[NOTHING][..],
            &[SIGN_IN, NOTHING],
            &[NO_REASON],
            &[FOREIGN],
        ] {
            let source = stalling(stalled).await;
            let mut changes = source.follow("p", 1);
            for _ in 0..2 {
                let change = tokio::time::timeout(Duration::from_secs(5), changes.next()).await;
                assert_eq!(change, Ok(Some(Change::Reconnecting)), "{stalled:?}");
            }
        }
        // An open stream may stay silent for longer than opening may take.
        let source = stalling(&[STREAM]).await;
        let mut changes = source.follow("p", 1);
        assert_eq!(changes.next().await, Some(Change::Connected));
        let quiet = tokio::time::timeout(Duration::from_millis(600), changes.next()).await;
        assert!(quiet.is_err(), "{quiet:?}");
    }

    #[tokio::test]
    async fn a_reset_is_followed_at_once_only_when_it_leads_on() {
        const EVENT: &str = "event: reset_required\ndata: {\"currentRevision\":5}\n\n";
        let answer: &'static str = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\
             content-length: {}\r\n\r\n{EVENT}",
            EVENT.len()
        )
        .leak();
        let source = stalling(vec![answer].leak()).await;
        let mut changes = source.follow("p", 1);
        for expected in [
            Change::Connected,
            Change::Revision(5),
            Change::Connected,
            Change::Revision(5),
            // The server cannot read its log: asked again after a while.
            Change::Reconnecting,
        ] {
            let change = tokio::time::timeout(Duration::from_secs(5), changes.next()).await;
            assert_eq!(change, Ok(Some(expected)));
        }
    }

    #[test]
    fn only_a_bare_http_origin_is_accepted() {
        for good in [
            "http://127.0.0.1:3847",
            " https://viewer.example/ ",
            "http://[::1]:3847",
        ] {
            assert!(parse_origin(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "127.0.0.1:3847",
            "ftp://host",
            "http://host/path",
            "http://host/?a=1",
            "http://host/#x",
            "https://user:secret@host",
        ] {
            let error = parse_origin(bad).unwrap_err();
            assert_eq!(error.code, "INVALID_URL", "{bad}");
            assert!(!error.message.contains("secret"));
        }
    }

    #[test]
    fn a_listener_is_known_by_every_spelling_of_its_address() {
        let listener = "127.0.0.1:3847".parse().unwrap();
        let same = |text: &str| is_same_listener(&parse_origin(text).unwrap(), listener);
        for own in [
            "http://127.0.0.1:3847",
            "http://127.1:3847/",
            "http://LOCALHOST:3847",
            "http://[::ffff:127.0.0.1]:3847",
        ] {
            assert!(same(own), "{own}");
        }
        for other in [
            "http://127.0.0.1:3848",
            "http://localhost",
            "http://192.168.1.20:3847",
            "http://viewer.example:3847",
            // It listens on IPv4 only: another server may have this address.
            "http://[::1]:3847",
        ] {
            assert!(!same(other), "{other}");
        }
    }

    #[test]
    fn plain_http_is_flagged_outside_this_machine_and_private_networks() {
        let exposed = |text: &str| is_exposed(&parse_origin(text).unwrap());
        for safe in [
            "https://viewer.example",
            "http://127.0.0.1:3847",
            "http://localhost:3847",
            "http://[::1]:3847",
            "http://192.168.1.20:3847",
        ] {
            assert!(!exposed(safe), "{safe}");
        }
        for open in ["http://viewer.example", "http://203.0.113.7:3847"] {
            assert!(exposed(open), "{open}");
        }
    }
}
