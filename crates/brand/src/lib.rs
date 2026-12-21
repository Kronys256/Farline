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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_consistent() {
        assert!(PIPE_NAME.starts_with(r"\\.\pipe\"));
        assert!(TUNNEL.starts_with(ID));
        assert!(SERVICE_EXE.starts_with(ID));
    }
}
