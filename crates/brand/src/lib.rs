//! Product name and every name derived from it.
//!
//! The values come from `brand.json` at the repository root (read by
//! `build.rs`), so renaming the product never means editing Rust code: run
//! `scripts/rename.ps1` instead (see `docs/renaming.md`).

/// Display name of the product.
pub const NAME: &str = env!("BRAND_NAME");
/// Lower-case identifier used in file and object names.
pub const ID: &str = env!("BRAND_ID");
/// Windows service name of the privileged manager.
pub const MANAGER_SERVICE: &str = env!("BRAND_MANAGER_SERVICE");
pub const MANAGER_DISPLAY_NAME: &str = env!("BRAND_MANAGER_DISPLAY_NAME");
/// WireGuard tunnel name: also the adapter name and the configuration file stem.
pub const TUNNEL: &str = env!("BRAND_TUNNEL");
/// Named pipe of the manager on Windows.
pub const PIPE_NAME: &str = concat!(r"\\.\pipe\", env!("BRAND_PIPE"));
/// Folder name under `%ProgramData%` and `%ProgramFiles%`.
pub const DATA_DIR: &str = env!("BRAND_DATA_DIR");
/// File name of the service executable.
pub const SERVICE_EXE: &str = env!("BRAND_SERVICE_EXE");
/// Environment variable holding the service's log filter.
pub const LOG_ENV: &str = env!("BRAND_LOG_ENV");

// Linux names, all derived from the identifier.

/// systemd unit of the manager.
pub const LINUX_UNIT: &str = concat!(env!("BRAND_ID"), ".service");
/// Executable of the service (the Cargo binary name, without `.exe`).
pub const LINUX_SERVICE_BIN: &str = concat!(env!("BRAND_ID"), "-service");
/// Runtime directory created by systemd (`RuntimeDirectory=`), root only.
pub const LINUX_RUNTIME_DIR: &str = concat!("/run/", env!("BRAND_ID"));
/// Unix socket of the manager, inside [`LINUX_RUNTIME_DIR`].
pub const LINUX_SOCKET: &str = concat!("/run/", env!("BRAND_ID"), "/manager.sock");
/// State of the manager (`StateDirectory=`), root only.
pub const LINUX_STATE_DIR: &str = concat!("/var/lib/", env!("BRAND_ID"));
/// nftables table of the firewall guard (family `inet`).
pub const LINUX_NFT_TABLE: &str = env!("BRAND_ID");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_consistent() {
        assert!(PIPE_NAME.starts_with(r"\\.\pipe\"));
        assert!(TUNNEL.starts_with(ID));
        assert!(SERVICE_EXE.starts_with(ID));
        assert!(LINUX_SOCKET.starts_with(LINUX_RUNTIME_DIR));
        assert!(
            TUNNEL.len() <= 15,
            "Linux interface names are 15 bytes at most"
        );
    }
}
