//! `install` / `uninstall`, called by the installer hooks (elevated).

use std::io::ErrorKind;

use super::{backend::ensure_directories, paths, scm};

pub fn install() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    for dll in ["tunnel.dll", "wireguard.dll"] {
        let path = exe.with_file_name(dll);
        if !path.exists() {
            return Err(format!(
                "{} is missing next to the service executable",
                path.display()
            ));
        }
    }
    ensure_directories().map_err(|e| format!("data directories: {e}"))?;
    // Reinstall or upgrade: replace the previous manager.
    scm::stop_and_delete(paths::MANAGER_SERVICE).map_err(|e| e.to_string())?;
    scm::create_manager_service(&exe).map_err(|e| e.to_string())?;
    scm::start_and_wait(paths::MANAGER_SERVICE).map_err(|e| e.to_string())?;
    println!("{} installed and started", paths::MANAGER_SERVICE);
    Ok(())
}

/// Removes everything: tunnel service (which removes the network adapter and
/// the tunnel's firewall rules), manager service (its dynamic firewall session
/// goes with it), configuration, state and logs.
pub fn uninstall() -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(e) = scm::stop_and_delete(&paths::tunnel_service_name()) {
        errors.push(e.to_string());
    }
    if let Err(e) = scm::stop_and_delete(paths::MANAGER_SERVICE) {
        errors.push(e.to_string());
    }
    match std::fs::remove_dir_all(paths::data_dir()) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => errors.push(format!("remove {}: {e}", paths::data_dir().display())),
    }
    if errors.is_empty() {
        println!("{} service removed", app_brand::NAME);
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
