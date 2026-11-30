mod startup;

use fagent_server::{router, AppState, Config};
use std::{net::SocketAddr, time::Duration};

// A stream that still will not end must not keep the process alive; a second Ctrl-C leaves at once.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(startup::Startup {
        storage,
        port,
        host,
        public_viewer,
        workspace,
        render_backend,
        viewer_overscan,
        note_limits,
        export_retention,
        url_import,
    }) = startup::Startup::from_env()?
    else {
        println!("{}", startup::HELP);
        println!(
            "This build defaults to RENDER_BACKEND={}.",
            fagent_server::RenderBackend::BUILD_DEFAULT.name()
        );
        return Ok(());
    };
    // Before any schema is published or project opened: every note check reads these.
    fagent_storage::configure_note_limits(note_limits)?;
    if note_limits != fagent_storage::NoteLimits::DEFAULT {
        let fagent_storage::NoteLimits {
            notes,
            text,
            replies,
            author,
        } = note_limits;
        println!(
            "Note limits: {notes} notes, {text} text characters, {replies} replies, {author} author characters"
        );
    }
    let fagent_server::ExportRetention { ttl, max_bytes } = export_retention;
    let defaults = fagent_server::ExportRetention::default();
    if ttl != defaults.ttl || max_bytes != defaults.max_bytes {
        println!(
            "Export files: kept {} s, {} MiB in memory",
            ttl.as_secs(),
            max_bytes / (1024 * 1024)
        );
    }
    let listener = tokio::net::TcpListener::bind(SocketAddr::from((host, port))).await?;
    let public_listener = match public_viewer {
        Some((port, viewer)) => {
            let listener = tokio::net::TcpListener::bind(SocketAddr::from((host, port))).await?;
            Some((listener, viewer))
        }
        None => None,
    };
    let actual = listener.local_addr()?.port();
    let mut config = Config::for_backend(workspace, actual, render_backend);
    config.viewer_overscan = viewer_overscan;
    config.export_files = export_retention;
    config.url_import.enabled = url_import;
    let state = AppState::new(storage.open()?, config);
    if host.is_unspecified() {
        println!("FAgent http://127.0.0.1:{actual} | MCP /mcp | bound to 0.0.0.0:{actual}");
    } else {
        println!("FAgent http://127.0.0.1:{actual} | MCP /mcp");
    }
    println!("URL import: {}", if url_import { "on" } else { "off" });
    if let Some((listener, public)) = &public_listener {
        println!(
            "Public viewer {} | bound to {host}:{} | public projects only | live updates {}",
            public.origin(),
            listener.local_addr()?.port(),
            if public.live_updates() { "on" } else { "off" }
        );
    }
    let stopping = state.clone();
    let signal = tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        println!("Stopping…");
        stopping.begin_shutdown();
        tokio::spawn(async {
            tokio::select! {
                _ = tokio::time::sleep(SHUTDOWN_GRACE) => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            std::process::exit(0);
        });
    });
    let local_state = state.clone();
    let local = axum::serve(listener, router(state.clone()))
        .with_graceful_shutdown(async move { local_state.shutting_down().await });
    let public = async move {
        if let Some((listener, public)) = public_listener {
            let stopping = state.clone();
            axum::serve(
                listener,
                public
                    .router(state)
                    .into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move { stopping.shutting_down().await })
            .await?;
        }
        Ok::<(), std::io::Error>(())
    };
    let result = tokio::try_join!(async { local.await }, public);
    signal.abort();
    result?;
    Ok(())
}
