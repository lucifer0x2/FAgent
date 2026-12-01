//! What a URL import accepts before and after each request: the URL itself (scheme,
//! credentials, IP literals, length), redirect hops, and the response headers. Error messages
//! may name the host but never the path or query, which can carry access tokens.
use super::{address, UrlImport};
use crate::error::ApiError;
use axum::http::{header, HeaderMap};
use fagent_storage::StorageError;
use reqwest::Url;
use std::net::IpAddr;

pub(crate) const MAX_URL_LEN: usize = 2048;

fn error(code: &str, field: &str, message: &str) -> ApiError {
    let mut error = StorageError::new(code, message);
    error.field = Some(field.into());
    error.into()
}
/// The URL breaks the import policy; nothing was or will be requested.
pub(crate) fn rejected(message: &str) -> ApiError {
    error("URL_REJECTED", "url", message)
}
/// The download itself failed: DNS, connect, TLS, timeout or a non-200 answer.
pub(crate) fn failed(message: &str) -> ApiError {
    error("URL_FETCH_FAILED", "url", message)
}
pub(crate) fn too_large(cap: usize) -> ApiError {
    let message = format!("Downloaded asset exceeds {} MiB", cap / (1024 * 1024));
    error("VALIDATION_FAILED", "url", &message)
}
pub(crate) fn mismatch(media_type: &str) -> ApiError {
    let message = format!("Downloaded bytes do not match mediaType {media_type}");
    error("VALIDATION_FAILED", "mediaType", &message)
}

/// Parses the argument and checks it like any redirect target, before any I/O.
pub(crate) fn parse(raw: &str, policy: &UrlImport) -> Result<Url, ApiError> {
    if raw.len() > MAX_URL_LEN {
        return Err(rejected("url exceeds 2048 characters"));
    }
    let url = Url::parse(raw).map_err(|_| rejected("url is not a valid absolute URL"))?;
    check_url(&url, policy)?;
    Ok(url)
}

/// Scheme, credentials, length and IP-literal hosts. Hostnames are vetted by the client's
/// resolver; the connector skips that resolver for IP literals, so they are vetted here.
pub(crate) fn check_url(url: &Url, policy: &UrlImport) -> Result<(), ApiError> {
    match url.scheme() {
        "https" => {}
        "http" if policy.allow_loopback => {}
        _ => return Err(rejected("Only https URLs are accepted")),
    }
    if url.as_str().len() > MAX_URL_LEN {
        return Err(rejected("url exceeds 2048 characters"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(rejected("URLs with credentials are not accepted"));
    }
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| rejected("url has no host"))?;
    // `url` normalises every IPv4 form (decimal, hex, octal, short) to dotted quads.
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = literal.parse::<IpAddr>() {
        if !address::is_public(ip, policy.allow_loopback) {
            return Err(rejected(&format!("{host} is not a public address")));
        }
    }
    Ok(())
}

/// A redirect target: the same URL checks, and never from https down to http.
pub(crate) fn check_hop(from: &Url, to: &Url, policy: &UrlImport) -> Result<(), ApiError> {
    if from.scheme() == "https" && to.scheme() != "https" {
        return Err(rejected("Redirect from https to another scheme"));
    }
    check_url(to, policy)
}

/// Types a server may label each accepted media type with, besides the type itself.
fn aliases(media_type: &str) -> &'static [&'static str] {
    match media_type {
        "image/jpeg" => &["image/jpg", "image/pjpeg"],
        "font/ttf" => &[
            "font/sfnt",
            "application/font-sfnt",
            "application/x-font-ttf",
            "application/x-font-truetype",
        ],
        "font/otf" => &[
            "font/sfnt",
            "application/font-sfnt",
            "application/x-font-otf",
            "application/x-font-opentype",
            "application/vnd.ms-opentype",
        ],
        "font/woff2" => &["application/font-woff2"],
        _ => &[],
    }
}

/// Content-Type must be absent, generic binary, or the declared type (or an alias of it); a
/// response with several Content-Type headers is refused. Any Content-Encoding value other
/// than identity, in any of its headers, is refused: nothing is decompressed.
pub(crate) fn check_headers(headers: &HeaderMap, media_type: &str) -> Result<(), ApiError> {
    for value in headers.get_all(header::CONTENT_ENCODING) {
        let value = value.to_str().unwrap_or("x");
        if value
            .split(',')
            .any(|coding| !coding.trim().eq_ignore_ascii_case("identity"))
        {
            return Err(rejected(
                "Compressed responses (Content-Encoding) are not accepted",
            ));
        }
    }
    let mut types = headers.get_all(header::CONTENT_TYPE).iter();
    let Some(value) = types.next() else {
        return Ok(());
    };
    if types.next().is_some() {
        return Err(rejected(
            "Responses with several Content-Type headers are not accepted",
        ));
    }
    let label = value.to_str().unwrap_or("");
    let label = label
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if label == media_type
        || label == "application/octet-stream"
        || aliases(media_type).contains(&label.as_str())
    {
        return Ok(());
    }
    let shown: String = label.chars().take(64).collect();
    Err(rejected(&format!(
        "Response Content-Type {shown} does not match mediaType {media_type}"
    )))
}
