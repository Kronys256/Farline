//! Named pipe server of the manager.

use std::io;

use farline_ipc::PIPE_NAME;
use tokio::net::windows::named_pipe::{NamedPipeServer, PipeMode, ServerOptions};
use tracing::{debug, warn};

use super::acl::{PIPE_SDDL, SecurityDescriptor};
use crate::backend::{ServerDirectory, TunnelBackend};
use crate::manager::Manager;

fn create(name: &str, sd: &SecurityDescriptor, first: bool) -> io::Result<NamedPipeServer> {
    let mut attributes = sd.attributes();
    let mut options = ServerOptions::new();
    options
        .first_pipe_instance(first)
        .reject_remote_clients(true)
        .pipe_mode(PipeMode::Byte)
        .max_instances(16)
        .in_buffer_size(64 * 1024)
        .out_buffer_size(64 * 1024);
    // SAFETY: `attributes` points at `sd`, alive for the duration of the call.
    unsafe { options.create_with_security_attributes_raw(name, (&raw mut attributes).cast()) }
}

/// Accepts clients on the manager pipe until `shutdown` resolves.
pub async fn serve<B: TunnelBackend, D: ServerDirectory>(
    manager: Manager<B, D>,
    shutdown: impl std::future::Future<Output = ()>,
) -> io::Result<()> {
    serve_on(PIPE_NAME, manager, shutdown).await
}

/// [`serve`] on another pipe name (tests).
pub async fn serve_on<B: TunnelBackend, D: ServerDirectory>(
    name: &str,
    manager: Manager<B, D>,
    shutdown: impl std::future::Future<Output = ()>,
) -> io::Result<()> {
    let sd = SecurityDescriptor::from_sddl(PIPE_SDDL).map_err(io::Error::other)?;
    // `first_pipe_instance` fails if another process already created the pipe:
    // the manager refuses to run behind a squatter.
    let mut server = create(name, &sd, true)?;
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            () = &mut shutdown => return Ok(()),
            connected = server.connect() => {
                if let Err(e) = connected {
                    warn!(error = %e, "pipe connect failed");
                    server = create(name, &sd, false)?;
                    continue;
                }
            }
        }
        // The connected instance keeps the name alive (other clients get
        // ERROR_PIPE_BUSY and retry) until the next instance exists.
        let client = server;
        let session_manager = manager.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::session::serve(client, session_manager).await {
                debug!(error = %e, "client session ended with an error");
            }
        });
        server = create(name, &sd, false)?;
    }
}
