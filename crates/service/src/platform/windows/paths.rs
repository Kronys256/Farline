//! Names and locations used by the service.

use std::path::PathBuf;

/// The manager service (`LocalSystem`, automatic start).
pub const MANAGER_SERVICE: &str = app_brand::MANAGER_SERVICE;
pub const MANAGER_DISPLAY_NAME: &str = app_brand::MANAGER_DISPLAY_NAME;
/// Tunnel name: also the WireGuard adapter name and the configuration file stem.
pub const TUNNEL_NAME: &str = app_brand::TUNNEL;
/// Service name format required by embeddable-dll-service.
pub const TUNNEL_SERVICE_PREFIX: &str = "WireGuardTunnel$";

pub fn tunnel_service_name() -> String {
    format!("{TUNNEL_SERVICE_PREFIX}{TUNNEL_NAME}")
}

/// `%ProgramData%\<product>`.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
    base.join(app_brand::DATA_DIR)
}

/// Holds the encrypted tunnel configuration (and tunnel.dll's `log.bin`).
pub fn tunnels_dir() -> PathBuf {
    data_dir().join("tunnels")
}

pub fn conf_path() -> PathBuf {
    tunnels_dir().join(format!("{TUNNEL_NAME}.conf.dpapi"))
}

pub fn state_path() -> PathBuf {
    data_dir().join("state.json")
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

/// Directory of the running executable, where `tunnel.dll` and
/// `wireguard.dll` are installed.
pub fn install_dir() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    exe.parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| std::io::Error::other("executable has no parent directory"))
}
