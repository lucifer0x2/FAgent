mod startup;

use fagent_server::{
    embed::{ServerHandle, StorageOptions, SHUTDOWN_GRACE},
    AppState, Config,
};
use std::net::SocketAddr;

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
        validate_on_load,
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
    let opened = storage
        .open()
        .map_err(|error| error as Box<dyn std::error::Error>)?;
    opened.set_validate_on_load(validate_on_load);
    if let (StorageOptions::Postgres { .. }, Some(root)) = (&storage, opened.inbox_root()) {
        println!(
            "PostgreSQL file inputs: {}/<slug>/inbox (inboxDir in list_projects)",
            root.display()
        );
    }
    let state = AppState::new(opened, config);
    if host.is_unspecified() {
        println!("FAgent http://127.0.0.1:{actual} | MCP /mcp | bound to 0.0.0.0:{actual}");
    } else {
        println!("FAgent http://127.0.0.1:{actual} | MCP /mcp");
    }
    println!("URL import: {}", if url_import { "on" } else { "off" });
    if validate_on_load {
        println!("Validation of loaded projects: on");
    }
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
        // A stream that still will not end must not keep the process alive; a second Ctrl-C
        // leaves at once.
        tokio::spawn(async {
            tokio::select! {
                _ = tokio::time::sleep(SHUTDOWN_GRACE) => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            std::process::exit(0);
        });
    });
    let local = ServerHandle::serve(listener, state.clone());
    let public = public_listener
        .map(|(listener, public)| ServerHandle::serve_public(listener, public, state.clone()));
    let public = async move {
        match public {
            Some(public) => public.wait().await,
            None => Ok(()),
        }
    };
    let result = tokio::try_join!(local.wait(), public);
    signal.abort();
    result?;
    Ok(())
}
