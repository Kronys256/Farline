//! Firewall guard: one nftables table, replaced in a single transaction, so
//! that there is no unprotected gap when the mode changes. Unlike the Windows
//! guard it outlives the daemon: if the daemon crashes, the rules stay.
//!
//! What a mode lets out is what `platform::windows::wfp` lets out: loopback,
//! DHCP, this daemon (API lookups), the encrypted packets to the chosen
//! server, the tunnel interface, and the local network without DNS if allowed.

use std::fmt::Write as _;

use app_core::conf::{NORDLYNX_ADDRESS, WIREGUARD_PORT};

use super::{paths::INTERFACE, run};
use crate::backend::{BackendError, GuardExtras, GuardMode, LAN_V4, LAN_V6};

const TABLE: &str = app_brand::LINUX_NFT_TABLE;
/// Mark of the encrypted packets, which must not enter the tunnel again.
pub const FWMARK: u32 = 64_033;

/// Neighbour discovery: IPv6 plumbing of the local link, carries no traffic.
const NDP: &str =
    "icmpv6 type { nd-router-solicit, nd-router-advert, nd-neighbor-solicit, nd-neighbor-advert }";

fn ranges<A: std::fmt::Display>(list: &[(A, u8)]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|(net, len)| format!("{net}/{len}"))
        .collect();
    items.join(", ")
}

/// Rules accepting the local network, `dir` being `saddr` or `daddr`.
fn lan(out: &mut String, dir: &str) {
    let _ = writeln!(out, "    ip {dir} {{ {} }} accept", ranges(&LAN_V4));
    let _ = writeln!(out, "    ip6 {dir} {{ {} }} accept", ranges(&LAN_V6));
}

/// DNS (and DNS over TLS) that did not go through the tunnel: neither the
/// router nor another resolver of the network may see the names.
fn block_dns(out: &mut String) {
    out.push_str("    meta l4proto { tcp, udp } th dport { 53, 853 } reject\n");
}

/// The table for `mode`. `gid` is the group reserved to this daemon.
pub fn ruleset(mode: GuardMode, extras: GuardExtras, gid: Option<u32>) -> String {
    // Declared first, so that deleting it never fails.
    let mut r = format!("table inet {TABLE}\ndelete table inet {TABLE}\n");
    if mode == GuardMode::Off {
        return r;
    }
    let blocking = matches!(mode, GuardMode::BlockAll | GuardMode::Tunnel);
    let policy = if blocking { "drop" } else { "accept" };

    let _ = writeln!(r, "table inet {TABLE} {{");
    // As wg-quick does: nobody on the local network can reach the tunnel's
    // address, and replies to the encrypted packets carry their mark, so that
    // reverse path filtering accepts them.
    let _ = write!(
        r,
        "  chain preraw {{\n    type filter hook prerouting priority raw; policy accept;\n    \
         iifname != \"{INTERFACE}\" ip daddr {NORDLYNX_ADDRESS} fib saddr type != local drop\n  }}\n  \
         chain premangle {{\n    type filter hook prerouting priority mangle; policy accept;\n    \
         meta l4proto udp ct mark {FWMARK} meta mark set ct mark\n  }}\n  \
         chain postmangle {{\n    type filter hook postrouting priority mangle; policy accept;\n    \
         meta l4proto udp meta mark {FWMARK} ct mark set meta mark\n  }}\n"
    );

    let _ = write!(
        r,
        "  chain output {{\n    type filter hook output priority filter; policy {policy};\n    oifname \"lo\" accept\n"
    );
    if blocking {
        if let Some(peer) = extras.peer {
            let _ = writeln!(
                r,
                "    ip daddr {peer} udp dport {WIREGUARD_PORT} meta mark {FWMARK} accept"
            );
        }
        if let Some(gid) = gid {
            let _ = writeln!(r, "    meta skgid {gid} accept");
        }
        r.push_str(
            "    udp sport 68 udp dport 67 accept\n    udp sport 546 udp dport 547 accept\n",
        );
    }
    let _ = writeln!(r, "    {NDP} accept");
    if blocking {
        // No tunnel traffic while everything is blocked: the interface may be
        // up with a server that never answered.
        if mode == GuardMode::Tunnel {
            let _ = writeln!(r, "    oifname \"{INTERFACE}\" accept");
        }
        if extras.lan {
            block_dns(&mut r);
            lan(&mut r, "daddr");
        }
        // Refused at once rather than after a timeout.
        r.push_str("    reject with icmpx type admin-prohibited\n  }\n");
    } else {
        if extras.lan {
            let _ = writeln!(r, "    ip6 daddr {{ {} }} accept", ranges(&LAN_V6));
        }
        r.push_str("    meta nfproto ipv6 reject with icmpx type admin-prohibited\n  }\n");
    }

    let _ = write!(
        r,
        "  chain input {{\n    type filter hook input priority filter; policy {policy};\n    \
         iifname \"lo\" accept\n    ct state established,related accept\n    {NDP} accept\n"
    );
    if blocking {
        r.push_str(
            "    udp sport 67 udp dport 68 accept\n    udp sport 547 udp dport 546 accept\n",
        );
        if extras.lan {
            lan(&mut r, "saddr");
        }
    } else {
        if extras.lan {
            let _ = writeln!(r, "    ip6 saddr {{ {} }} accept", ranges(&LAN_V6));
        }
        r.push_str("    meta nfproto ipv6 drop\n");
    }
    r.push_str("  }\n");

    // Containers and virtual machines are forwarded, not sent by this host.
    let _ = write!(
        r,
        "  chain forward {{\n    type filter hook forward priority filter; policy {policy};\n"
    );
    if blocking {
        if mode == GuardMode::Tunnel {
            let _ = write!(
                r,
                "    oifname \"{INTERFACE}\" accept\n    iifname \"{INTERFACE}\" ct state established,related accept\n"
            );
        }
        if extras.lan {
            block_dns(&mut r);
            lan(&mut r, "daddr");
        }
    } else {
        r.push_str("    meta nfproto ipv6 drop\n");
    }
    r.push_str("  }\n}\n");
    r
}

/// The group this daemon runs as, which the package creates for it alone: its
/// sockets are told apart by it. `None` when started by hand as plain root,
/// whose group other programs share.
fn own_gid() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("Gid:"))?;
    let effective = line.split_whitespace().nth(1)?.parse().ok()?;
    (effective != 0).then_some(effective)
}

pub fn apply(mode: GuardMode, extras: GuardExtras) -> Result<(), BackendError> {
    run("nft", &["-f", "-"], Some(&ruleset(mode, extras, own_gid()))).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTRAS: GuardExtras = GuardExtras {
        peer: Some(std::net::Ipv4Addr::new(187, 13, 199, 173)),
        lan: false,
    };
    const GID: Option<u32> = Some(987);

    fn chain(rules: &str, name: &str) -> String {
        let start = rules.find(&format!("chain {name} {{")).expect(name);
        rules[start..start + rules[start..].find("\n  }").unwrap()].to_owned()
    }

    #[test]
    fn off_only_removes_the_table() {
        let r = ruleset(GuardMode::Off, EXTRAS, GID);
        assert_eq!(
            r,
            format!("table inet {TABLE}\ndelete table inet {TABLE}\n")
        );
    }

    #[test]
    fn everything_is_blocked_but_the_handshake_and_the_daemon() {
        let r = ruleset(GuardMode::BlockAll, EXTRAS, GID);
        let out = chain(&r, "output");
        assert!(out.contains("policy drop"));
        assert!(out.contains(&format!(
            "ip daddr 187.13.199.173 udp dport 51820 meta mark {FWMARK} accept"
        )));
        assert!(out.contains("meta skgid 987 accept"));
        assert!(!out.contains(INTERFACE));
        assert!(!out.contains("192.168.0.0"));
        assert!(chain(&r, "input").contains("policy drop"));
        assert!(chain(&r, "forward").contains("policy drop"));
    }

    #[test]
    fn connected_adds_the_tunnel_only() {
        let r = ruleset(GuardMode::Tunnel, EXTRAS, GID);
        assert!(chain(&r, "output").contains(&format!("oifname \"{INTERFACE}\" accept")));
        assert!(!r.contains("192.168.0.0"));
    }

    #[test]
    fn local_network_comes_after_the_dns_block() {
        let extras = GuardExtras {
            lan: true,
            ..EXTRAS
        };
        for mode in [GuardMode::BlockAll, GuardMode::Tunnel] {
            let r = ruleset(mode, extras, GID);
            for name in ["output", "forward"] {
                let c = chain(&r, name);
                let dns = c.find("dport { 53, 853 } reject").unwrap();
                assert!(dns < c.find("192.168.0.0/16").unwrap(), "{c}");
                assert!(dns < c.find("fe80::/10").unwrap(), "{c}");
            }
        }
    }

    #[test]
    fn without_kill_switch_only_ipv6_is_blocked() {
        let r = ruleset(GuardMode::BlockIpv6, EXTRAS, GID);
        for name in ["output", "input", "forward"] {
            let c = chain(&r, name);
            assert!(c.contains("policy accept"), "{c}");
            assert!(c.contains("meta nfproto ipv6"), "{c}");
        }
    }
}
