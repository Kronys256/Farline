//! The service executable (its file name comes from `brand.json`).
//!
//! - `/manager`: run as the manager service (started by the SCM);
//! - `/service <conf>`: run a WireGuard tunnel service through `tunnel.dll`
//!   (started by the SCM, created by the manager);
//! - `install` / `uninstall`: register or remove the services (elevated);
//! - `console`: run the manager in the foreground for development (elevated).

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use app_service::platform::windows::{install, service_main, tunnel_dll};

    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let first = args.first().and_then(|a| a.to_str()).unwrap_or_default();
    let result: Result<(), String> = match (first, args.len()) {
        ("/service", 2) => {
            return match tunnel_dll::run(std::path::Path::new(&args[1])) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::FAILURE,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
        ("/manager", 1) => service_main::run_dispatcher(),
        ("install", 1) => install::install(),
        ("uninstall", 1) => install::uninstall(),
        ("console", 1) => service_main::run_console(),
        _ => {
            eprintln!(
                "usage: {} install | uninstall | console",
                app_brand::SERVICE_EXE
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("{} currently supports Windows only", app_brand::SERVICE_EXE);
    ExitCode::FAILURE
}
