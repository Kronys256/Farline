//! [`TunnelBackend`] for Linux.

use std::io::ErrorKind;
use std::path::Path;

use app_core::Secret;
use app_ipc::Conflict;
use tracing::{info, warn};
use zeroize::Zeroizing;

use super::{conflict, dns, nft, paths, tunnel, write_private};
use crate::backend::{
    BackendError, GuardExtras, GuardMode, PersistedState, RawStats, TunnelBackend,
};

#[derive(Debug, Default)]
pub struct LinuxBackend;

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => warn!(error = %e, path = %path.display(), "could not delete"),
    }
}

impl TunnelBackend for LinuxBackend {
    fn conflict(&self) -> Option<Conflict> {
        conflict::detect()
    }

    fn set_guard(&self, mode: GuardMode, extras: GuardExtras) -> Result<(), BackendError> {
        info!(?mode, lan = extras.lan, "firewall guard");
        nft::apply(mode, extras)
    }

    fn start_tunnel(&self, conf: &Secret<String>) -> Result<(), BackendError> {
        write_private(&paths::conf_path(), conf.expose().as_bytes())
            .map_err(|e| BackendError::new(format!("write configuration: {e}")))?;
        tunnel::up(conf.expose()).inspect_err(|_| remove(&paths::conf_path()))
    }

    fn restart_tunnel(&self) -> Result<(), BackendError> {
        let conf = std::fs::read_to_string(paths::conf_path())
            .map(Zeroizing::new)
            .map_err(|e| BackendError::new(format!("the tunnel configuration is gone: {e}")))?;
        tunnel::up(&conf)
    }

    fn stop_tunnel(&self) -> Result<(), BackendError> {
        tunnel::down();
        remove(&paths::conf_path());
        if tunnel::exists() {
            return Err(BackendError::new("the tunnel interface is still there"));
        }
        Ok(())
    }

    fn tunnel_running(&self) -> bool {
        let running = tunnel::running();
        if running {
            dns::keep();
        }
        running
    }

    fn stats(&self) -> Option<RawStats> {
        tunnel::stats()
    }

    fn load_state(&self) -> Option<PersistedState> {
        let bytes = std::fs::read(paths::state_path()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn save_state(&self, state: Option<&PersistedState>) {
        let Some(s) = state else {
            remove(&paths::state_path());
            return;
        };
        let result = serde_json::to_vec_pretty(s)
            .map_err(std::io::Error::other)
            .and_then(|b| write_private(&paths::state_path(), &b));
        if let Err(e) = result {
            warn!(error = %e, "could not save the connection state");
        }
    }
}
