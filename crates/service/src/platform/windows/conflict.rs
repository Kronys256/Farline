//! Detection of the official NordVPN app getting in the way. Read only:
//! nothing that belongs to it is ever modified.
//!
//! Two situations are told apart:
//! - the official app is **connected**: the route to the Internet goes through
//!   one of its adapters (NordLynx, OpenVPN, TAP);
//! - the official app is **running but idle**: its NordLynx adapter stays up and
//!   keeps 10.5.0.2, the inner address every NordLynx client must use. Windows
//!   refuses the same address on a second adapter, so our tunnel cannot start
//!   until the app is quit.

use std::net::Ipv4Addr;

use farline_core::conf::NORDLYNX_ADDRESS;
use farline_ipc::Conflict;
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    GetBestInterface, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN};

use super::paths;

/// `ERROR_BUFFER_OVERFLOW`.
const ERROR_BUFFER_OVERFLOW: u32 = 111;

#[derive(Debug)]
struct Adapter {
    if_index: u32,
    name: String,
    description: String,
    up: bool,
    ipv4: Vec<Ipv4Addr>,
}

impl Adapter {
    fn is_nord(&self) -> bool {
        self.name.to_ascii_lowercase().contains("nord")
            || self.description.to_ascii_lowercase().contains("nord")
    }
}

fn adapters() -> Vec<Adapter> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 32 * 1024;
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
        if rc == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if rc != 0 {
            return Vec::new();
        }
        let mut list = Vec::new();
        let mut cur = head.cast_const();
        while !cur.is_null() {
            // SAFETY: nodes of the list returned above, inside `buf`.
            let a = unsafe { &*cur };
            let mut ipv4 = Vec::new();
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                // SAFETY: unicast list inside `buf`; an AF_INET sockaddr is a
                // SOCKADDR_IN.
                unsafe {
                    let sa = (*u).Address.lpSockaddr;
                    if !sa.is_null() && (*sa).sa_family == AF_INET {
                        let sin = sa.cast::<SOCKADDR_IN>().read_unaligned();
                        ipv4.push(Ipv4Addr::from(sin.sin_addr.S_un.S_addr.to_ne_bytes()));
                    }
                    u = (*u).Next;
                }
            }
            list.push(Adapter {
                // SAFETY: plain field of the union.
                if_index: unsafe { a.Anonymous1.Anonymous.IfIndex },
                // SAFETY: Windows-provided NUL-terminated strings.
                name: unsafe { a.FriendlyName.to_string() }.unwrap_or_default(),
                description: unsafe { a.Description.to_string() }.unwrap_or_default(),
                up: a.OperStatus == IfOperStatusUp,
                ipv4,
            });
            cur = a.Next;
        }
        return list;
    }
    Vec::new()
}

/// Index of the interface used to reach the Internet.
fn internet_interface() -> Option<u32> {
    let probe = Ipv4Addr::new(1, 1, 1, 1);
    let mut index = 0u32;
    // SAFETY: the destination is in network byte order, as IPAddr expects.
    let rc = unsafe { GetBestInterface(u32::from_ne_bytes(probe.octets()), &raw mut index) };
    (rc == 0).then_some(index)
}

pub fn detect() -> Option<Conflict> {
    let adapters = adapters();
    if let Some(index) = internet_interface()
        && adapters.iter().any(|a| a.if_index == index && a.is_nord())
    {
        return Some(Conflict::OfficialAppConnected);
    }
    let holder = adapters
        .iter()
        .find(|a| a.up && a.name != paths::TUNNEL_NAME && a.ipv4.contains(&NORDLYNX_ADDRESS));
    if let Some(a) = holder {
        tracing::info!(adapter = %a.name, "{NORDLYNX_ADDRESS} is already used by another adapter");
        return Some(Conflict::TunnelAddressInUse);
    }
    None
}
