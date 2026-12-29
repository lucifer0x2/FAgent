//! One HTTP listener serving an `AppState`, on the tokio runtime of the caller.
use crate::{http::router, AppState, PublicViewer};
use std::{io, net::SocketAddr, time::Duration};
use tokio::{net::TcpListener, task::JoinHandle};

/// How long a stop waits for open requests (MCP tool calls included) to finish.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);
/// After the grace period, how long a stop waits for connections to close once their MCP
/// streams were ended.
const MCP_CLOSE: Duration = Duration::from_millis(500);

/// How a listener ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// Every connection closed before the accept loop had to be aborted: on its own within
    /// [`SHUTDOWN_GRACE`], or right after its MCP streams were ended (an idle MCP session
    /// stream only ends that way). An MCP tool call that took longer than the grace period lost
    /// its answer but still runs, and may commit: it keeps its clone of the `AppState` (and the
    /// storage) until it ends.
    Drained,
    /// Connections were still open after the MCP streams were ended. The accept loop was
    /// aborted and the port is closed, but those connections are not dropped: each runs as its
    /// own task and keeps its clone of the `AppState` until its request ends (a slow ordinary
    /// request).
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

    /// Stops the listener in three steps:
    /// 1. begins shutdown of the whole `AppState` (every listener on it stops accepting and its
    ///    event streams end) and waits up to [`SHUTDOWN_GRACE`] for open requests, so an MCP
    ///    tool call in flight still gets its answer;
    /// 2. ends every MCP stream of the state (an idle session stream would otherwise stay
    ///    open) and waits briefly for the connections to close. A tool call still in flight
    ///    loses its answer, not its effect: it runs to its end and may commit after this
    ///    returned. The state made with [`AppState::replacing`] tells its followers of that;
    /// 3. aborts the accept loop if connections are still open.
    ///
    /// Then it closes the MCP sessions, which otherwise keep the `AppState` and its storage
    /// until their idle timeout. Only a request that still runs keeps them after that.
    ///
    /// The port is closed when this returns. An error is the listener's own (an accept error or
    /// a panic). Render jobs are stopped separately (`AppState::stop_jobs`). `fagent-server`
    /// does not use this: on Ctrl-C it begins shutdown and exits after the grace period.
    pub async fn stop(mut self) -> io::Result<Stopped> {
        let stopped = self.end().await;
        self.state.close_mcp_sessions().await;
        stopped
    }

    async fn end(&mut self) -> io::Result<Stopped> {
        self.state.begin_shutdown();
        if let Ok(served) = tokio::time::timeout(SHUTDOWN_GRACE, &mut self.task).await {
            return drained(served);
        }
        self.state.cancel_mcp();
        if let Ok(served) = tokio::time::timeout(MCP_CLOSE, &mut self.task).await {
            return drained(served);
        }
        self.task.abort();
        let _ = (&mut self.task).await;
        Ok(Stopped::Aborted)
    }
}

fn drained(served: Result<io::Result<()>, tokio::task::JoinError>) -> io::Result<Stopped> {
    match served {
        Ok(served) => served.map(|()| Stopped::Drained),
        Err(error) => Err(io::Error::other(error)),
    }
}
