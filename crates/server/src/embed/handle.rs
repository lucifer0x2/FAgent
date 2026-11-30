//! One HTTP listener serving an `AppState`, on the tokio runtime of the caller.
use crate::{http::router, AppState, PublicViewer};
use std::{io, net::SocketAddr, time::Duration};
use tokio::{net::TcpListener, task::JoinHandle};

/// How long a stop waits for open requests and streams to finish.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// How a listener ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// Every connection finished within the grace period.
    Drained,
    /// Connections were still open after the grace period. The accept loop was aborted and the
    /// port is closed, but those connections are not dropped: each runs as its own task and
    /// keeps its clone of the `AppState` until its request ends. Event and MCP streams end at
    /// shutdown, so this means a slow ordinary request.
    Aborted,
}

/// Dropping a handle without `stop` leaves the listener running on the runtime until the
/// `AppState` shuts down or the runtime ends.
pub struct ServerHandle {
    state: AppState,
    local_addr: SocketAddr,
    task: JoinHandle<io::Result<()>>,
}

impl ServerHandle {
    /// Binds `bind` and serves the local router (API, viewer and `/mcp`) of `state`. The
    /// state's `Config` should name the bound port (`Config::for_backend(.., port, ..)`): to
    /// bind port 0, bind a `TcpListener` first and call [`ServerHandle::serve`].
    pub async fn start(state: AppState, bind: SocketAddr) -> io::Result<Self> {
        Ok(Self::serve(TcpListener::bind(bind).await?, state))
    }

    /// Serves the local router of `state` on an already bound listener.
    pub fn serve(listener: TcpListener, state: AppState) -> Self {
        let app = router(state.clone());
        Self::spawn(listener, state, |listener, stopping| async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move { stopping.shutting_down().await })
                .await
        })
    }

    /// Serves the public viewer router of `state`: reads, exports and viewer sign-in only.
    pub fn serve_public(listener: TcpListener, viewer: PublicViewer, state: AppState) -> Self {
        let app = viewer
            .router(state.clone())
            .into_make_service_with_connect_info::<SocketAddr>();
        Self::spawn(listener, state, |listener, stopping| async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move { stopping.shutting_down().await })
                .await
        })
    }

    fn spawn<F>(
        listener: TcpListener,
        state: AppState,
        serve: impl FnOnce(TcpListener, AppState) -> F,
    ) -> Self
    where
        F: std::future::Future<Output = io::Result<()>> + Send + 'static,
    {
        // A listener bound to an address always reports it; fall back to the unspecified one
        // only if the OS fails that call.
        let local_addr = listener
            .local_addr()
            .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 0)));
        let task = tokio::spawn(serve(listener, state.clone()));
        Self {
            state,
            local_addr,
            task,
        }
    }

    /// The bound address, with the actual port when port 0 was requested.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Resolves when the listener ends on its own: an accept error, or a shutdown begun
    /// elsewhere on the same `AppState` (`begin_shutdown`). `fagent-server` waits on this.
    pub async fn wait(self) -> io::Result<()> {
        self.task
            .await
            .unwrap_or_else(|error| Err(io::Error::other(error)))
    }

    /// Begins shutdown of the whole `AppState` (every listener, event stream and MCP stream on
    /// it stops), then waits up to [`SHUTDOWN_GRACE`] for this listener's connections to drain.
    /// The port is closed when this returns. An error is the listener's own (an accept error or
    /// a panic). Render jobs are stopped separately (`AppState::stop_jobs`).
    pub async fn stop(mut self) -> io::Result<Stopped> {
        self.state.begin_shutdown();
        match tokio::time::timeout(SHUTDOWN_GRACE, &mut self.task).await {
            Ok(Ok(served)) => served.map(|()| Stopped::Drained),
            Ok(Err(error)) => Err(io::Error::other(error)),
            Err(_) => {
                self.task.abort();
                let _ = (&mut self.task).await;
                Ok(Stopped::Aborted)
            }
        }
    }
}
