//! Detection of a connected official NordVPN app. Read only: nothing that
//! belongs to it is ever modified.

use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    GAA_FLAG_SKIP_UNICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;

use super::scm;

/// Service of the official Windows app.
const OFFICIAL_SERVICE: &str = "nordvpn-service";

/// Names of adapters that are up.
fn adapters_up() -> Vec<String> {
    let flags = GAA_FLAG_SKIP_UNICAST
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    for _ in 0..4 {
        // u64 elements keep the buffer 8-byte aligned for IP_ADAPTER_ADDRESSES.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let head = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `buf` has at least `size` bytes; Windows fills a linked list
        // that lives inside the buffer.
        let rc = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC.0),
                flags,
                None,
                Some(head),
                &raw mut size,
            )
        };
        if rc == 111 {
            // ERROR_BUFFER_OVERFLOW: `size` now holds the required size.
            continue;
        }
        if rc != 0 {
            return Vec::new();
        }
        let mut names = Vec::new();
        let mut cur = head.cast_const();
        while !cur.is_null() {
            // SAFETY: nodes of the list returned above, inside `buf`.
            let a = unsafe { &*cur };
            if a.OperStatus == IfOperStatusUp {
                // SAFETY: Windows-provided NUL-terminated strings.
                let friendly = unsafe { a.FriendlyName.to_string() }.unwrap_or_default();
                let desc = unsafe { a.Description.to_string() }.unwrap_or_default();
                names.push(format!("{friendly} | {desc}"));
            }
            cur = a.Next;
        }
        return names;
    }
    Vec::new()
}

/// `true` when the official app's service runs and one of its adapters
/// (NordLynx, OpenVPN/TAP for NordVPN) is up.
pub fn official_app_connected() -> bool {
    if !scm::is_running(OFFICIAL_SERVICE) {
        return false;
    }
    adapters_up()
        .iter()
        .any(|n| n.to_ascii_lowercase().contains("nord"))
}
