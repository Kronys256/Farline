//! Entry points: the daemon, run by systemd, and the clean-up run when the
//! package is removed.

use std::io::{ErrorKind, IsTerminal as _};
use std::sync::Arc;

use tokio::signal::unix::{SignalKind, signal};
use tracing::info;
use tracing_subscriber::EnvFilter;

use super::backend::LinuxBackend;
use super::{dns, nft, paths, socket, tunnel};
use crate::backend::{GuardExtras, GuardMode, NordDirectory, TunnelBackend as _};
use crate::manager::{Manager, Timeouts};

/// Logs go to the journal, which adds the time itself.
fn init_logging() {
    let filter =
        EnvFilter::try_from_env(app_brand::LOG_ENV).unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stderr().is_terminal())
        .without_time()
        .with_writer(std::io::stderr)
        .init();
}

/// Creates a directory if systemd did not (daemon started by hand).
fn ensure_dir(path: &std::path::Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt as _;

    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(mode)
        .create(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs until SIGTERM or SIGINT. Stopping the daemon keeps the tunnel and the
/// firewall rules: the next start adopts them. Only disconnecting (or
/// [`uninstall`]) removes them.
pub fn run() -> Result<(), String> {
    init_logging();
    ensure_dir(&paths::state_dir(), 0o700)?;
    ensure_dir(std::path::Path::new(app_brand::LINUX_RUNTIME_DIR), 0o755)?;
    if LinuxBackend.load_state().is_none() && !tunnel::exists() {
        dns::restore(); // left by a power cut during a disconnection
    }
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let mut term = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
        let mut int = signal(SignalKind::interrupt()).map_err(|e| e.to_string())?;
        let manager = Manager::new(Arc::new(LinuxBackend), NordDirectory, Timeouts::default());
        manager.init().await;
        let monitor = manager.spawn_monitor();
        let ready = || {
            info!(version = env!("CARGO_PKG_VERSION"), "manager ready");
            let _ = sd_notify::notify(&[sd_notify::NotifyState::Ready]);
        };
        let result = socket::serve_on(app_brand::LINUX_SOCKET, manager, ready, async {
            tokio::select! {
                _ = term.recv() => {}
                _ = int.recv() => {}
            }
        })
        .await;
        monitor.abort();
        info!("manager stopped");
        result.map_err(|e| format!("socket: {e}"))
    })
}

/// Removes everything the daemon leaves on the system: tunnel, routes, DNS,
/// firewall rules, state. The package stops the daemon first.
pub fn uninstall() -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(e) = LinuxBackend.stop_tunnel() {
        errors.push(e.to_string());
    }
    if let Err(e) = nft::apply(GuardMode::Off, GuardExtras::default()) {
        errors.push(e.to_string());
    }
    match std::fs::remove_dir_all(paths::state_dir()) {
        Err(e) if e.kind() != ErrorKind::NotFound => errors.push(e.to_string()),
        _ => {}
    }
    if errors.is_empty() {
        println!("{} service data removed", app_brand::NAME);
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
