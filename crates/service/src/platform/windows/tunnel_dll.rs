//! Hosting of the WireGuard tunnel through `tunnel.dll` (wireguard-windows
//! embeddable-dll-service). This runs in the `WireGuardTunnel$farline0` service
//! process, started by the SCM as `farline-service.exe /service <conf>`.

use std::path::Path;

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    LoadLibraryExW,
};
use windows::core::{PCWSTR, s, w};

use super::wide;

type TunnelServiceFn = unsafe extern "C" fn(conf_file: *const u16) -> u8;

/// Runs the tunnel service until it is stopped. `WireGuardTunnelService`
/// connects to the service control manager itself.
pub fn run(conf_path: &Path) -> Result<bool, String> {
    // SAFETY: loading a DLL by name restricted to the application directory and
    // System32 (no current-directory or PATH lookup: no DLL hijacking).
    let module = unsafe {
        LoadLibraryExW(
            w!("tunnel.dll"),
            None,
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    }
    .map_err(|e| format!("cannot load tunnel.dll: {e}"))?;
    // SAFETY: valid module handle and NUL-terminated ANSI name.
    let proc = unsafe { GetProcAddress(module, s!("WireGuardTunnelService")) }
        .ok_or("tunnel.dll has no WireGuardTunnelService export")?;
    // SAFETY: signature from embeddable-dll-service main.go:
    // `func WireGuardTunnelService(confFile16 *uint16) bool` (cgo bool = u8).
    let func: TunnelServiceFn = unsafe { std::mem::transmute(proc) };
    let path = wide(conf_path);
    // SAFETY: `path` is a NUL-terminated UTF-16 string alive during the call.
    let ok = unsafe { func(PCWSTR(path.as_ptr()).0) };
    Ok(ok != 0)
}
