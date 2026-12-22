//! The WireGuard interface and its routes, as `wg-quick` lays them out: a
//! default route in a table of its own, used by every packet that is not
//! already encrypted (not marked), while the more specific routes of the main
//! table (local network) keep working. The firewall guard decides what may
//! actually use them.

use std::fmt::Write as _;
use std::net::IpAddr;
use std::time::{Duration, SystemTime};

use app_core::conf::NORDLYNX_ADDRESS;
use zeroize::Zeroizing;

use super::nft::FWMARK;
use super::paths::INTERFACE;
use super::{dns, run};
use crate::backend::{BackendError, RawStats};

/// Our routing table, and the priorities of the two rules leading to it.
const TABLE: u32 = FWMARK;
const PREF_MAIN: &str = "30100";
const PREF_TUNNEL: &str = "30101";
/// Room taken by the WireGuard and IP headers, IPv6 included.
const OVERHEAD: u32 = 80;
const DEFAULT_MTU: u32 = 1420;

/// The parts of the `wg-quick` configuration that `wg` itself does not read.
#[derive(Debug, PartialEq, Eq)]
struct QuickConf {
    dns: Vec<IpAddr>,
    endpoint: Option<IpAddr>,
}

/// Splits the configuration into what `wg setconf` reads (with our mark) and
/// what is left to us.
fn split(conf: &str) -> (Zeroizing<String>, QuickConf) {
    let mut wg = Zeroizing::new(String::with_capacity(conf.len() + 32));
    let mut quick = QuickConf {
        dns: Vec::new(),
        endpoint: None,
    };
    for line in conf.lines() {
        let (key, value) = line.split_once(" = ").unwrap_or((line, ""));
        match key {
            "Address" => continue,
            "DNS" => {
                quick.dns = value.split(", ").filter_map(|s| s.parse().ok()).collect();
                continue;
            }
            "Endpoint" => {
                quick.endpoint = value.parse::<std::net::SocketAddr>().ok().map(|a| a.ip());
            }
            _ => {}
        }
        wg.push_str(line);
        wg.push('\n');
        if key == "[Interface]" {
            let _ = writeln!(wg, "FwMark = {FWMARK}");
        }
    }
    (wg, quick)
}

/// MTU for the tunnel, from the interface leading to the server.
fn mtu(endpoint: Option<IpAddr>) -> u32 {
    let device_mtu = || {
        let route = run(
            "ip",
            &["-json", "route", "get", &endpoint?.to_string()],
            None,
        )
        .ok()?;
        let route: serde_json::Value = serde_json::from_str(&route).ok()?;
        let device = route.get(0)?.get("dev")?.as_str()?.to_owned();
        let text = std::fs::read_to_string(format!("/sys/class/net/{device}/mtu")).ok()?;
        text.trim().parse::<u32>().ok()
    };
    device_mtu()
        .and_then(|m| m.checked_sub(OVERHEAD))
        .map_or(DEFAULT_MTU, |m| m.clamp(1280, DEFAULT_MTU))
}

pub fn up(conf: &str) -> Result<(), BackendError> {
    down();
    let (wg, quick) = split(conf);
    let mtu = mtu(quick.endpoint).to_string();
    let table = TABLE.to_string();
    let mark = FWMARK.to_string();
    let address = format!("{NORDLYNX_ADDRESS}/32");

    let steps = || -> Result<(), BackendError> {
        run(
            "ip",
            &["link", "add", "dev", INTERFACE, "type", "wireguard"],
            None,
        )?;
        run("wg", &["setconf", INTERFACE, "/dev/stdin"], Some(&wg))?;
        run(
            "ip",
            &["-4", "address", "add", &address, "dev", INTERFACE],
            None,
        )?;
        run(
            "ip",
            &["link", "set", "mtu", &mtu, "up", "dev", INTERFACE],
            None,
        )?;
        // Lets strict reverse path filtering take the mark into account.
        if let Err(e) = std::fs::write("/proc/sys/net/ipv4/conf/all/src_valid_mark", "1") {
            tracing::warn!(error = %e, "src_valid_mark not set");
        }
        run(
            "ip",
            &[
                "-4", "route", "add", "default", "dev", INTERFACE, "table", &table,
            ],
            None,
        )?;
        run(
            "ip",
            &[
                "-4",
                "rule",
                "add",
                "pref",
                PREF_MAIN,
                "table",
                "main",
                "suppress_prefixlength",
                "0",
            ],
            None,
        )?;
        run(
            "ip",
            &[
                "-4",
                "rule",
                "add",
                "pref",
                PREF_TUNNEL,
                "not",
                "fwmark",
                &mark,
                "table",
                &table,
            ],
            None,
        )?;
        dns::apply(&quick.dns)
    };
    steps().inspect_err(|_| down())
}

/// Removes everything [`up`] added. Never fails: what is not there is fine.
pub fn down() {
    dns::restore();
    for pref in [PREF_TUNNEL, PREF_MAIN] {
        // A rule may be there twice after a crash; bounded in case it stays.
        for _ in 0..8 {
            if run("ip", &["-4", "rule", "del", "pref", pref], None).is_err() {
                break;
            }
        }
    }
    // Its addresses and routes go with it.
    if exists()
        && let Err(e) = run("ip", &["link", "del", "dev", INTERFACE], None)
    {
        tracing::warn!(error = %e, "could not remove the tunnel interface");
    }
}

pub fn exists() -> bool {
    std::path::Path::new("/sys/class/net")
        .join(INTERFACE)
        .exists()
}

/// Whether the interface is there and up.
pub fn running() -> bool {
    const IFF_UP: u32 = 1;
    std::fs::read_to_string(format!("/sys/class/net/{INTERFACE}/flags"))
        .ok()
        .and_then(|s| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok())
        .is_some_and(|flags| flags & IFF_UP != 0)
}

/// `wg show <interface> dump`: the interface (with its private key), then one
/// line per peer.
fn parse_dump(dump: &str) -> Option<RawStats> {
    let peer: Vec<&str> = dump.lines().nth(1)?.split('\t').collect();
    let number = |i: usize| peer.get(i)?.parse::<u64>().ok();
    let handshake = number(4)?;
    Some(RawStats {
        rx_bytes: number(5)?,
        tx_bytes: number(6)?,
        // The manager compares it with instants more precise than a second:
        // take the end of the second reported.
        last_handshake: (handshake != 0).then(|| {
            SystemTime::UNIX_EPOCH + Duration::from_secs(handshake) + Duration::from_millis(999)
        }),
    })
}

pub fn stats() -> Option<RawStats> {
    parse_dump(&run("wg", &["show", INTERFACE, "dump"], None).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "[Interface]\nPrivateKey = k\nAddress = 10.5.0.2/16\nDNS = 103.86.96.100, 103.86.99.100\n\n\
        [Peer]\nPublicKey = p\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = 187.13.199.173:51820\nPersistentKeepalive = 25\n";

    #[test]
    fn splits_the_quick_configuration() {
        let (wg, quick) = split(CONF);
        assert_eq!(
            wg.as_str(),
            format!(
                "[Interface]\nFwMark = {FWMARK}\nPrivateKey = k\n\n[Peer]\nPublicKey = p\n\
                 AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = 187.13.199.173:51820\nPersistentKeepalive = 25\n"
            )
        );
        assert_eq!(quick.dns.len(), 2);
        assert_eq!(quick.endpoint, Some("187.13.199.173".parse().unwrap()));
    }

    #[test]
    fn reads_the_peer_of_a_dump() {
        let dump = "priv\tpub\t51820\t0xfa21\npeer\t(none)\t1.2.3.4:51820\t0.0.0.0/0\t1700000000\t123\t456\t25\n";
        let s = parse_dump(dump).unwrap();
        assert_eq!((s.rx_bytes, s.tx_bytes), (123, 456));
        assert!(s.last_handshake.is_some());
        let never = dump.replace("1700000000", "0");
        assert_eq!(parse_dump(&never).unwrap().last_handshake, None);
        assert!(parse_dump("priv\tpub\t51820\toff\n").is_none());
    }
}
