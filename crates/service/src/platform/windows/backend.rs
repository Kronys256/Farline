//! [`TunnelBackend`] for Windows.

use std::io::ErrorKind;

use krovpn_core::Secret;
use krovpn_ipc::Conflict;
use tracing::{info, warn};

use super::{acl, conflict, dpapi, paths, scm, wfp, wgnt};
use crate::backend::{BackendError, GuardMode, PersistedState, RawStats, TunnelBackend};

#[derive(Debug, Default)]
pub struct WindowsBackend {
    guard: wfp::Guard,
}

/// Creates the data directories with their access control lists.
pub fn ensure_directories() -> std::io::Result<()> {
    acl::ensure_dir_with_sddl(&paths::data_dir(), acl::READABLE_DIR_SDDL)?;
    acl::ensure_dir_with_sddl(&paths::logs_dir(), acl::READABLE_DIR_SDDL)?;
    acl::ensure_dir_with_sddl(&paths::tunnels_dir(), acl::SYSTEM_ONLY_DIR_SDDL)?;
    Ok(())
}

fn remove_conf() {
    match std::fs::remove_file(paths::conf_path()) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => warn!(error = %e, "could not delete the tunnel configuration"),
    }
}

impl TunnelBackend for WindowsBackend {
    fn conflict(&self) -> Option<Conflict> {
        conflict::official_app_connected().then_some(Conflict::OfficialAppConnected)
    }

    fn set_guard(
        &self,
        mode: GuardMode,
        peer: Option<std::net::Ipv4Addr>,
    ) -> Result<(), BackendError> {
        info!(?mode, "firewall guard");
        self.guard.apply(mode, peer)
    }

    fn start_tunnel(&self, conf: &Secret<String>) -> Result<(), BackendError> {
        let name = paths::tunnel_service_name();
        if scm::exists(&name) {
            scm::stop_and_delete(&name)?;
        }
        // Re-apply the ACL every time: the directory must stay SYSTEM-only.
        acl::ensure_dir_with_sddl(&paths::tunnels_dir(), acl::SYSTEM_ONLY_DIR_SDDL)
            .map_err(|e| BackendError::new(format!("tunnels directory: {e}")))?;
        let encrypted = dpapi::encrypt(conf.expose().as_bytes(), paths::TUNNEL_NAME)
            .map_err(|e| BackendError::new(format!("DPAPI: {e}")))?;
        let path = paths::conf_path();
        std::fs::write(&path, encrypted)
            .map_err(|e| BackendError::new(format!("write configuration: {e}")))?;
        let result = scm::create_tunnel_service(&path).and_then(|()| scm::start_and_wait(&name));
        if result.is_err() {
            let _ = scm::stop_and_delete(&name);
            remove_conf();
        }
        result
    }

    fn restart_tunnel(&self) -> Result<(), BackendError> {
        let name = paths::tunnel_service_name();
        if !paths::conf_path().exists() {
            return Err(BackendError::new("the tunnel configuration is gone"));
        }
        if !scm::exists(&name) {
            scm::create_tunnel_service(&paths::conf_path())?;
        }
        scm::start_and_wait(&name)
    }

    fn stop_tunnel(&self) -> Result<(), BackendError> {
        let result = scm::stop_and_delete(&paths::tunnel_service_name());
        remove_conf();
        result
    }

    fn tunnel_running(&self) -> bool {
        scm::is_running(&paths::tunnel_service_name())
    }

    fn stats(&self) -> Option<RawStats> {
        wgnt::read_stats(paths::TUNNEL_NAME)
    }

    fn load_state(&self) -> Option<PersistedState> {
        let bytes = std::fs::read(paths::state_path()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn save_state(&self, state: Option<&PersistedState>) {
        let path = paths::state_path();
        let result = match state {
            Some(s) => serde_json::to_vec_pretty(s)
                .map_err(std::io::Error::other)
                .and_then(|b| std::fs::write(&path, b)),
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                other => other,
            },
        };
        if let Err(e) = result {
            warn!(error = %e, "could not save the connection state");
        }
    }
}
