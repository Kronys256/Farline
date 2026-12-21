//! Statistics of the WireGuard adapter, read through `wireguard.dll`
//! (WireGuardNT) with `WireGuardOpenAdapter` and `WireGuardGetConfiguration`,
//! as in the C# example of embeddable-dll-service.
//!
//! Layout (from `wireguard.h`, all structures 8-byte aligned):
//! - `WIREGUARD_INTERFACE` (80 bytes): Flags u32 @0, `ListenPort` u16 @4,
//!   `PrivateKey` [32] @6, `PublicKey` [32] @38, `PeersCount` u32 @72;
//! - then per peer `WIREGUARD_PEER` (136 bytes): Flags u32 @0, Reserved u32 @4,
//!   `PublicKey` [32] @8, `PresharedKey` [32] @40, `PersistentKeepalive` u16 @72,
//!   Endpoint `SOCKADDR_INET` (28) @76, `TxBytes` u64 @104, `RxBytes` u64 @112,
//!   `LastHandshake` u64 @120 (FILETIME), `AllowedIPsCount` u32 @128;
//! - followed by `AllowedIPsCount` × `WIREGUARD_ALLOWED_IP` (24 bytes).

use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{ERROR_MORE_DATA, GetLastError, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    LoadLibraryExW,
};
use windows::core::{s, w};
use zeroize::Zeroize;

use super::wide;
use crate::backend::RawStats;

const INTERFACE_SIZE: usize = 80;
const PEER_SIZE: usize = 136;
const ALLOWED_IP_SIZE: usize = 24;
/// 100 ns intervals between 1601-01-01 and 1970-01-01.
const FILETIME_UNIX_OFFSET: u64 = 116_444_736_000_000_000;

type OpenAdapterFn = unsafe extern "system" fn(name: *const u16) -> *mut core::ffi::c_void;
type CloseAdapterFn = unsafe extern "system" fn(adapter: *mut core::ffi::c_void);
type GetConfigurationFn = unsafe extern "system" fn(
    adapter: *mut core::ffi::c_void,
    config: *mut u8,
    bytes: *mut u32,
) -> i32;

struct Api {
    open: OpenAdapterFn,
    close: CloseAdapterFn,
    get_configuration: GetConfigurationFn,
}

// Function pointers into a DLL that is never unloaded.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: restricted search path (application directory, System32).
        let module: HMODULE = unsafe {
            LoadLibraryExW(
                w!("wireguard.dll"),
                None,
                LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .map_err(|e| format!("cannot load wireguard.dll: {e}"))?;
        // SAFETY: names and signatures from wireguard.h.
        unsafe {
            let open = GetProcAddress(module, s!("WireGuardOpenAdapter"))
                .ok_or("WireGuardOpenAdapter missing")?;
            let close = GetProcAddress(module, s!("WireGuardCloseAdapter"))
                .ok_or("WireGuardCloseAdapter missing")?;
            let get = GetProcAddress(module, s!("WireGuardGetConfiguration"))
                .ok_or("WireGuardGetConfiguration missing")?;
            Ok(Api {
                open: std::mem::transmute::<unsafe extern "system" fn() -> isize, OpenAdapterFn>(
                    open,
                ),
                close: std::mem::transmute::<unsafe extern "system" fn() -> isize, CloseAdapterFn>(
                    close,
                ),
                get_configuration: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    GetConfigurationFn,
                >(get),
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn u32_at(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}

fn u64_at(buf: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(off..off + 8)?.try_into().ok()?))
}

fn filetime_to_system(ft: u64) -> Option<SystemTime> {
    if ft == 0 {
        return None;
    }
    let since_unix = ft.checked_sub(FILETIME_UNIX_OFFSET)?;
    UNIX_EPOCH.checked_add(Duration::from_nanos(since_unix.checked_mul(100)?))
}

/// Parses the configuration buffer and sums the counters of all peers.
pub fn parse_stats(buf: &[u8]) -> Option<RawStats> {
    let peers = u32_at(buf, 72)? as usize;
    let mut off = INTERFACE_SIZE;
    let mut stats = RawStats {
        rx_bytes: 0,
        tx_bytes: 0,
        last_handshake: None,
    };
    for _ in 0..peers {
        let tx = u64_at(buf, off + 104)?;
        let rx = u64_at(buf, off + 112)?;
        let hs = filetime_to_system(u64_at(buf, off + 120)?);
        let allowed = u32_at(buf, off + 128)? as usize;
        stats.tx_bytes = stats.tx_bytes.saturating_add(tx);
        stats.rx_bytes = stats.rx_bytes.saturating_add(rx);
        stats.last_handshake = stats.last_handshake.max(hs);
        off += PEER_SIZE + allowed * ALLOWED_IP_SIZE;
    }
    Some(stats)
}

/// Reads the statistics of the adapter named `name`, or `None` when it does
/// not exist (tunnel not running).
pub fn read_stats(name: &str) -> Option<RawStats> {
    let api = api().ok()?;
    let wname = wide(name);
    // SAFETY: NUL-terminated name; the handle is closed below.
    let adapter = unsafe { (api.open)(wname.as_ptr()) };
    if adapter.is_null() {
        return None;
    }
    let mut size: u32 = 1024;
    let mut buf: Vec<u8>;
    let result = loop {
        buf = vec![0u8; size as usize];
        // SAFETY: `buf` has `size` writable bytes; the call updates `size`.
        let ok = unsafe { (api.get_configuration)(adapter, buf.as_mut_ptr(), &raw mut size) };
        if ok != 0 {
            break parse_stats(&buf);
        }
        // SAFETY: reads the thread's last error right after the call.
        if unsafe { GetLastError() } != ERROR_MORE_DATA {
            break None;
        }
        // The buffer holds the interface private key: wipe before resizing.
        buf.zeroize();
    };
    buf.zeroize();
    // SAFETY: handle returned by WireGuardOpenAdapter.
    unsafe { (api.close)(adapter) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_one_peer_with_two_allowed_ips() {
        let mut buf = vec![0u8; INTERFACE_SIZE + PEER_SIZE + 2 * ALLOWED_IP_SIZE];
        buf[72..76].copy_from_slice(&1u32.to_le_bytes());
        let p = INTERFACE_SIZE;
        buf[p + 104..p + 112].copy_from_slice(&500u64.to_le_bytes());
        buf[p + 112..p + 120].copy_from_slice(&900u64.to_le_bytes());
        // 2026-01-01T00:00:00Z as FILETIME.
        let unix = 1_767_225_600u64;
        let ft = FILETIME_UNIX_OFFSET + unix * 10_000_000;
        buf[p + 120..p + 128].copy_from_slice(&ft.to_le_bytes());
        buf[p + 128..p + 132].copy_from_slice(&2u32.to_le_bytes());
        let s = parse_stats(&buf).unwrap();
        assert_eq!(s.tx_bytes, 500);
        assert_eq!(s.rx_bytes, 900);
        assert_eq!(
            s.last_handshake,
            Some(UNIX_EPOCH + Duration::from_secs(unix))
        );
    }

    #[test]
    fn no_handshake_and_truncated_buffer() {
        let mut buf = vec![0u8; INTERFACE_SIZE + PEER_SIZE];
        buf[72..76].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(parse_stats(&buf).unwrap().last_handshake, None);
        assert!(parse_stats(&buf[..INTERFACE_SIZE + 10]).is_none());
    }
}
