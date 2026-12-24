//! `import_asset` with `url`: downloads one public https asset under SSRF guards (Task 56).
//!
//! One client per server. Its DNS resolver vets every address a name resolves to and hands the
//! connector only those, so a name is looked up once per hop and cannot be rebound between check
//! and connect; IP-literal hosts skip the resolver and are vetted by `policy::check_url`, which
//! runs on the argument and on every redirect target before anything is sent. Redirects are
//! followed by hand (at most 3). No proxy, cookie store, compression or HTTP/2; the body is
//! read under the asset cap and its first bytes are checked against the declared `mediaType`.
mod address;
mod policy;
#[cfg(test)]
mod tests;
pub(crate) use policy::MAX_URL_LEN;

use crate::error::Result;
use axum::body::Bytes;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::{
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::Arc,
    time::Duration,
};
use tokio::sync::Semaphore;

const MAX_REDIRECTS: usize = 3;
const MAX_CONCURRENT: usize = 4;
/// Enough bytes for every supported signature check (WOFF2 needs 49, PNG 33).
const SNIFF_BYTES: usize = 64;
const ACCEPT: &str = "image/png, image/jpeg, image/webp, font/ttf, font/otf, font/woff2";

/// Operator policy for URL imports (`--url-import` / `FAGENT_URL_IMPORT`).
#[derive(Clone, Debug)]
pub struct UrlImport {
    /// Off rejects every `url` source with `URL_REJECTED`.
    pub enabled: bool,
    /// Tests only: also allow plain http and loopback addresses (127/8, ::1). No flag,
    /// environment variable or MCP field sets it.
    #[doc(hidden)]
    pub allow_loopback: bool,
    pub connect_timeout: Duration,
    /// For the whole fetch: waiting for a slot, every hop and the body.
    pub total_timeout: Duration,
}
impl Default for UrlImport {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_loopback: false,
            connect_timeout: Duration::from_secs(10),
            total_timeout: Duration::from_secs(30),
        }
    }
}

type Lookup = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send>>;
/// Name resolution, replaceable in tests.
pub(crate) trait Resolver: Send + Sync + 'static {
    fn lookup(&self, host: String) -> Lookup;
}
/// The system resolver on blocking threads. Each lookup holds a permit until `getaddrinfo`
/// returns, even when the fetch that started it has timed out and gone, so at most
/// `MAX_CONCURRENT` lookups run at once.
struct System(Arc<Semaphore>);
impl Resolver for System {
    fn lookup(&self, host: String) -> Lookup {
        let permits = self.0.clone();
        Box::pin(async move {
            let permit = permits.acquire_owned().await.map_err(io::Error::other)?;
            let lookup = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), 0))
            });
            let addrs = lookup.await.map_err(io::Error::other)??;
            Ok(addrs.map(|a| a.ip()).collect())
        })
    }
}

/// Raised by the resolver when any answer is not public; found again in the error chain.
#[derive(Debug)]
struct Blocked(String);
impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} resolves to a non-public address", self.0)
    }
}
impl std::error::Error for Blocked {}

struct Vetting {
    resolver: Arc<dyn Resolver>,
    allow_loopback: bool,
}
impl Resolve for Vetting {
    fn resolve(&self, name: Name) -> Resolving {
        let (resolver, allow) = (self.resolver.clone(), self.allow_loopback);
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let ips = resolver.lookup(host.clone()).await?;
            if ips.is_empty() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no addresses").into());
            }
            // One blocked answer rejects the host: the connector may try any of them.
            if ips.iter().any(|ip| !address::is_public(*ip, allow)) {
                return Err(Box::new(Blocked(host)) as Box<dyn std::error::Error + Send + Sync>);
            }
            let addrs: Addrs = Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addrs)
        })
    }
}

/// A body read chunk by chunk; `reqwest::Response`, or a fake in tests.
pub(crate) trait Chunks {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>>;
}
impl Chunks for reqwest::Response {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>> {
        self.chunk()
            .await
            .map_err(|e| policy::failed(&format!("Download {}", what(&e))))
    }
}

pub(crate) struct Fetcher {
    client: reqwest::Client,
    policy: UrlImport,
    permits: Semaphore,
}
impl Fetcher {
    pub(crate) fn new(policy: UrlImport) -> Self {
        let lookups = Arc::new(Semaphore::new(MAX_CONCURRENT));
        Self::with_resolver(policy, Arc::new(System(lookups)))
    }

    pub(crate) fn with_resolver(policy: UrlImport, resolver: Arc<dyn Resolver>) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static(ACCEPT));
        headers.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("identity"),
        );
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .http1_only()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .pool_max_idle_per_host(0)
            .connect_timeout(policy.connect_timeout)
            .user_agent("fagent-asset-import")
            .default_headers(headers)
            .https_only(!policy.allow_loopback)
            .dns_resolver(Arc::new(Vetting {
                resolver,
                allow_loopback: policy.allow_loopback,
            }))
            .build()
            .expect("URL import client builds with rustls and bundled roots");
        Self {
            client,
            policy,
            permits: Semaphore::new(MAX_CONCURRENT),
        }
    }

    /// The bytes at `raw`, at most `cap`, whose signature matches `media_type`.
    pub(crate) async fn fetch(&self, raw: &str, media_type: &str, cap: usize) -> Result<Vec<u8>> {
        if !self.policy.enabled {
            return Err(policy::rejected("URL import is off on this server"));
        }
        let url = policy::parse(raw, &self.policy)?;
        let total = self.policy.total_timeout;
        tokio::time::timeout(total, self.run(url, media_type, cap))
            .await
            .unwrap_or_else(|_| {
                Err(policy::failed(&format!(
                    "Download timed out after {} s",
                    total.as_secs_f32()
                )))
            })
    }

    async fn run(&self, mut url: reqwest::Url, media_type: &str, cap: usize) -> Result<Vec<u8>> {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| policy::failed("URL import is shutting down"))?;
        let mut redirects = 0;
        let mut response = loop {
            let host = url.host_str().unwrap_or_default().to_owned();
            let response =
                self.client
                    .get(url.clone())
                    .send()
                    .await
                    .map_err(|e| match blocked(&e) {
                        Some(blocked) => policy::rejected(&blocked.to_string()),
                        None => policy::failed(&format!("Download from {host} {}", what(&e))),
                    })?;
            let status = response.status();
            if !matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
                if status != StatusCode::OK {
                    let code = status.as_u16();
                    return Err(policy::failed(&format!("{host} answered HTTP {code}")));
                }
                break response;
            }
            if redirects == MAX_REDIRECTS {
                return Err(policy::rejected("More than 3 redirects"));
            }
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|l| l.to_str().ok())
                .ok_or_else(|| policy::failed("Redirect without a usable Location header"))?;
            let next = url
                .join(location)
                .map_err(|_| policy::rejected("Redirect to an invalid URL"))?;
            policy::check_hop(&url, &next, &self.policy)?;
            (url, redirects) = (next, redirects + 1);
        };
        policy::check_headers(response.headers(), media_type)?;
        let length = response.content_length();
        if length.is_some_and(|n| n > cap as u64) {
            return Err(policy::too_large(cap));
        }
        let expected = length.map_or(0, |n| n as usize);
        read_capped(&mut response, cap, expected, media_type).await
    }
}

/// Reads the body, failing as soon as it passes `cap` (no chunk is read after the one that
/// crosses it) or its first `SNIFF_BYTES` do not carry `media_type`'s signature. `expected`
/// (the Content-Length, or 0) presizes the buffer so a full-size body is not regrown.
pub(crate) async fn read_capped(
    body: &mut impl Chunks,
    cap: usize,
    expected: usize,
    media_type: &str,
) -> Result<Vec<u8>> {
    let matches = |bytes: &[u8]| fagent_storage::media_signature_matches(media_type, bytes);
    let mut bytes = Vec::with_capacity(expected.min(cap));
    let mut sniffed = false;
    while let Some(chunk) = body.next_chunk().await? {
        if bytes.len() + chunk.len() > cap {
            return Err(policy::too_large(cap));
        }
        bytes.extend_from_slice(&chunk);
        if !sniffed && bytes.len() >= SNIFF_BYTES {
            sniffed = true;
            if !matches(&bytes) {
                return Err(policy::mismatch(media_type));
            }
        }
    }
    if !sniffed && !matches(&bytes) {
        return Err(policy::mismatch(media_type));
    }
    Ok(bytes)
}

fn blocked(error: &reqwest::Error) -> Option<&Blocked> {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(e) = source {
        if let Some(blocked) = e.downcast_ref::<Blocked>() {
            return Some(blocked);
        }
        source = e.source();
    }
    None
}

/// A failure summary without the URL (reqwest's own messages include it).
fn what(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "could not resolve or connect"
    } else {
        "failed"
    }
}
