//! The MCP port while this process holds it: the socket stays open from one configuration to
//! the next when the port stays the same, so nothing can take it in between.
use super::ApplyError;
use fagent_server::embed::{port_probe, PortStatus};
use std::{io, net};
use tokio::net::TcpListener;

pub(super) struct Port {
    /// Kept beside the listener, for the next configuration.
    pub socket: net::TcpListener,
    /// The same socket, to serve now.
    pub listener: TcpListener,
}

impl Port {
    pub async fn bind(port: u16) -> Result<Self, ApplyError> {
        // A bind on 127.0.0.1 can succeed beside a listener on 0.0.0.0, so probe first.
        let status = port_probe(port).await;
        if status != PortStatus::Free {
            return Err(ApplyError::Port { port, status });
        }
        let listener = TcpListener::bind((net::Ipv4Addr::LOCALHOST, port)).await;
        listener
            .and_then(TcpListener::into_std)
            .and_then(Self::new)
            .map_err(|_| unopened(port))
    }

    /// The socket this process already has on `port`, to serve once more.
    pub fn share(port: u16, socket: &net::TcpListener) -> Result<Self, ApplyError> {
        socket
            .try_clone()
            .and_then(Self::new)
            .map_err(|_| unopened(port))
    }

    fn new(socket: net::TcpListener) -> io::Result<Self> {
        Ok(Self {
            listener: TcpListener::from_std(socket.try_clone()?)?,
            socket,
        })
    }
}

fn unopened(port: u16) -> ApplyError {
    let status = PortStatus::Free;
    ApplyError::Port { port, status }
}
