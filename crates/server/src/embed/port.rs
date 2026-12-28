//! Whether a loopback port is free for the local listener, and whether a FAgent server already
//! answers there. Read-only towards the owner: one bind that is released at once, one TCP
//! connect and at most one `GET /api/v1/viewer`. It never signals or stops the owning process.
use serde_json::Value;
use std::{
    io::{self, ErrorKind},
    net::{Ipv4Addr, SocketAddr, TcpListener},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

/// `server.name` in `GET /api/v1/viewer`.
pub const SERVER_NAME: &str = "FAgent";
/// `server.version` in `GET /api/v1/viewer`: this crate's version.
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Bound on the whole identification exchange with the process holding a port.
const IDENTIFY_TIMEOUT: Duration = Duration::from_secs(1);
/// Largest viewer response read; the real one is well under 1 KiB.
const MAX_RESPONSE: u64 = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortStatus {
    /// A bind on `127.0.0.1:<port>` succeeded (and was released) and nothing accepts there.
    Free,
    /// Something listens on the port. `fagent` is set when it answered `GET /api/v1/viewer`
    /// as a FAgent server.
    InUse { fagent: Option<FagentInfo> },
    /// The OS refused the bind for another reason, such as a privileged port.
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FagentInfo {
    /// `server.version`; `None` for a server older than that field, recognized by the shape of
    /// its viewer response.
    pub version: Option<String>,
}

/// Probes `127.0.0.1:<port>`, as the local listener would bind it. Only IPv4 loopback is
/// checked: the listener binds `127.0.0.1` and every URL it hands out names it, so a listener
/// on `[::1]` alone does not conflict. A FAgent public viewer listener on the port reports
/// `InUse { fagent: None }`: it rejects the loopback `Host` of the identifying request.
pub async fn port_probe(port: u16) -> PortStatus {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    match TcpListener::bind(address) {
        // A listener on another address of the port (for example 0.0.0.0) may not block a
        // loopback bind; a connect still reaches it.
        Ok(listener) => {
            drop(listener);
            if port == 0 || !accepts(address).await {
                return PortStatus::Free;
            }
        }
        Err(error) => {
            if let Some(status) = refused(&error) {
                return status;
            }
        }
    }
    PortStatus::InUse {
        fagent: identify(address).await,
    }
}

/// A bind error that settles the answer without identifying an owner.
fn refused(error: &io::Error) -> Option<PortStatus> {
    match error.kind() {
        ErrorKind::AddrInUse => None,
        _ => Some(PortStatus::Denied),
    }
}

async fn accepts(address: SocketAddr) -> bool {
    matches!(
        tokio::time::timeout(IDENTIFY_TIMEOUT, TcpStream::connect(address)).await,
        Ok(Ok(_))
    )
}

async fn identify(address: SocketAddr) -> Option<FagentInfo> {
    let body = tokio::time::timeout(IDENTIFY_TIMEOUT, viewer_response(address))
        .await
        .ok()??;
    fagent_info(&serde_json::from_slice(&body).ok()?)
}

/// The body of a `200` answer to `GET /api/v1/viewer`, over plain HTTP/1.1. The body is read
/// by its `Content-Length`, so a server that keeps the connection open still answers; a
/// chunked or unsized answer is not a FAgent one.
async fn viewer_response(address: SocketAddr) -> Option<Vec<u8>> {
    let mut stream = TcpStream::connect(address).await.ok()?;
    let request = format!(
        "GET /api/v1/viewer HTTP/1.1\r\nHost: {address}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut response = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        response.extend_from_slice(&chunk[..read]);
        if response.len() as u64 > MAX_RESPONSE {
            return None;
        }
        let Some(split) = response.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = std::str::from_utf8(&response[..split]).ok()?;
        let status = head.lines().next()?.split_whitespace().nth(1)?;
        let length: usize = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())?
        })?;
        if status != "200" || length as u64 > MAX_RESPONSE {
            return None;
        }
        let body = split + 4;
        while response.len() < body + length {
            let read = stream.read(&mut chunk).await.ok()?;
            if read == 0 {
                return None;
            }
            response.extend_from_slice(&chunk[..read]);
        }
        return Some(response[body..body + length].to_vec());
    }
}

/// The server behind a `GET /api/v1/viewer` body, or `None` when it is not a FAgent one. A
/// current server names itself; an older one is recognized by its `readOnly` flag.
pub fn fagent_info(viewer: &Value) -> Option<FagentInfo> {
    if let Some(server) = viewer.get("server") {
        return (server["name"] == SERVER_NAME).then(|| FagentInfo {
            version: server["version"].as_str().map(str::to_owned),
        });
    }
    viewer["readOnly"]
        .is_boolean()
        .then_some(FagentInfo { version: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bind_errors_other_than_in_use_are_denied() {
        let error = |kind| io::Error::new(kind, "fixture");
        assert_eq!(refused(&error(ErrorKind::AddrInUse)), None);
        for kind in [ErrorKind::PermissionDenied, ErrorKind::AddrNotAvailable] {
            assert_eq!(refused(&error(kind)), Some(PortStatus::Denied), "{kind:?}");
        }
    }

    #[test]
    fn viewer_responses_identify_current_and_older_servers_only() {
        let current = json!({"readOnly":false,"server":{"name":"FAgent","version":"9.9.9"}});
        assert_eq!(
            fagent_info(&current),
            Some(FagentInfo {
                version: Some("9.9.9".into())
            })
        );
        let older = json!({"readOnly":false,"liveUpdates":true,"overscan":0.0});
        assert_eq!(fagent_info(&older), Some(FagentInfo { version: None }));
        for other in [
            json!({"server":{"name":"Other","version":"1"},"readOnly":false}),
            json!({"readOnly":"no"}),
            json!({"status":"ok"}),
            json!([]),
        ] {
            assert_eq!(fagent_info(&other), None, "{other}");
        }
    }
}
