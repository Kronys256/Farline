//! Unix socket server of the manager. Any local user may connect, as any
//! interactive user may on Windows; what a client can ask for is limited by
//! the protocol, not by who it is.

use std::io;
use std::os::unix::fs::PermissionsExt as _;

use tokio::net::UnixListener;
use tracing::{debug, warn};

use crate::backend::{ServerDirectory, TunnelBackend};
use crate::manager::Manager;

/// Accepts clients on `path` until `shutdown` resolves.
pub async fn serve_on<B: TunnelBackend, D: ServerDirectory>(
    path: &str,
    manager: Manager<B, D>,
    ready: impl FnOnce(),
    shutdown: impl std::future::Future<Output = ()>,
) -> io::Result<()> {
    // Another manager answers: leave it alone. A dead socket is replaced.
    if tokio::net::UnixStream::connect(path).await.is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "a manager is already running",
        ));
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))?;
    ready();
    tokio::pin!(shutdown);
    loop {
        let client = tokio::select! {
            () = &mut shutdown => break,
            accepted = listener.accept() => match accepted {
                Ok((client, _)) => client,
                Err(e) => {
                    warn!(error = %e, "accept failed");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        let manager = manager.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::session::serve(client, manager).await {
                debug!(error = %e, "client session ended with an error");
            }
        });
    }
    let _ = std::fs::remove_file(path);
    Ok(())
}
