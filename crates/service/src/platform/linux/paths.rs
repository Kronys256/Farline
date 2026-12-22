//! Names and locations used by the daemon. All of them are root only.

use std::path::PathBuf;

/// The WireGuard interface.
pub const INTERFACE: &str = app_brand::TUNNEL;

pub fn state_dir() -> PathBuf {
    PathBuf::from(app_brand::LINUX_STATE_DIR)
}

/// The tunnel configuration, private key included, kept while connected so
/// that the tunnel can come back after a reboot.
pub fn conf_path() -> PathBuf {
    state_dir().join("tunnel.conf")
}

pub fn state_path() -> PathBuf {
    state_dir().join("state.json")
}

/// What `/etc/resolv.conf` was before the tunnel took it over.
pub fn resolv_backup_path() -> PathBuf {
    state_dir().join("resolv.json")
}
