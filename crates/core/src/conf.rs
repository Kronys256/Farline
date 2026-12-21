//! WireGuard configuration for a NordLynx tunnel: validation and rendering.
//!
//! The rendered text is the `wg-quick` format read by `tunnel.dll`. It is only
//! ever built from validated, typed values: there is no way to inject a raw
//! line, a script hook (`PostUp`, ...) or another peer.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr};

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::key::{PrivateKey, WgKey};
use crate::secret::Secret;

/// WireGuard port of NordVPN servers. Fixed: never taken from user input.
pub const WIREGUARD_PORT: u16 = 51820;
/// Interface address used by NordLynx for every client.
pub const NORDLYNX_ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 5, 0, 2);
/// Prefix length of [`NORDLYNX_ADDRESS`], as in the configuration Nord Account
/// generates for manual setups (`Address = 10.5.0.2/16`).
pub const NORDLYNX_PREFIX: u8 = 16;
/// NordVPN DNS servers.
pub const NORD_DNS: [Ipv4Addr; 2] = [
    Ipv4Addr::new(103, 86, 96, 100),
    Ipv4Addr::new(103, 86, 99, 100),
];
pub const PERSISTENT_KEEPALIVE: u16 = 25;
pub const MAX_CUSTOM_DNS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "servers", rename_all = "camelCase")]
pub enum DnsChoice {
    Nord,
    Custom(Vec<IpAddr>),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfError {
    #[error("the endpoint {0} is not a public unicast IPv4 address")]
    EndpointNotPublic(Ipv4Addr),
    #[error("between 1 and {MAX_CUSTOM_DNS} custom DNS servers are allowed")]
    DnsCount,
    #[error(
        "the DNS server {0} must be a public unicast IPv4 address (IPv6 is blocked while connected)"
    )]
    DnsNotAllowed(IpAddr),
    #[error("the server public key is the same as the client key")]
    SameKeys,
}

/// Everything needed to build a tunnel configuration.
#[derive(Debug, Clone)]
pub struct TunnelSpec {
    pub private_key: PrivateKey,
    pub peer_public_key: WgKey,
    pub endpoint: Ipv4Addr,
    pub dns: DnsChoice,
    /// When `true`, `AllowedIPs` contains `/0` routes, which makes WireGuard for
    /// Windows block all traffic outside the tunnel (see wireguard-windows
    /// `docs/netquirk.md`).
    pub kill_switch: bool,
    /// Local network reachable outside the tunnel. WireGuard's own blocking
    /// rules would forbid it, so they are not requested: the manager's
    /// firewall guard is then the kill switch on its own.
    pub allow_lan: bool,
}

impl TunnelSpec {
    pub fn validate(&self) -> Result<(), ConfError> {
        if !is_public_unicast_v4(self.endpoint) {
            return Err(ConfError::EndpointNotPublic(self.endpoint));
        }
        validate_dns(&self.dns)?;
        if self.private_key.expose() == &self.peer_public_key {
            return Err(ConfError::SameKeys);
        }
        Ok(())
    }

    pub fn dns_servers(&self) -> Vec<IpAddr> {
        match &self.dns {
            DnsChoice::Nord => NORD_DNS.iter().copied().map(IpAddr::V4).collect(),
            DnsChoice::Custom(list) => list.clone(),
        }
    }

    /// `AllowedIPs` value. Without the kill switch, or with the local network
    /// allowed, the default route is split in halves so that WireGuard does not
    /// install its blocking firewall rules. The local subnets keep their more
    /// specific on-link routes either way.
    pub fn allowed_ips(&self) -> &'static str {
        if self.kill_switch && !self.allow_lan {
            "0.0.0.0/0, ::/0"
        } else {
            "0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1"
        }
    }

    /// Renders the configuration. The result holds the private key and is
    /// therefore returned as a [`Secret`].
    pub fn render(&self) -> Result<Secret<String>, ConfError> {
        self.validate()?;
        let dns = self
            .dns_servers()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let mut out = String::with_capacity(512);
        let mut private_b64 = self.private_key.expose().to_base64();
        // Writing into a String never fails.
        let _ = write!(
            out,
            "[Interface]\nPrivateKey = {private_b64}\nAddress = {NORDLYNX_ADDRESS}/{NORDLYNX_PREFIX}\nDNS = {dns}\n\n\
             [Peer]\nPublicKey = {peer}\nAllowedIPs = {allowed}\nEndpoint = {endpoint}:{WIREGUARD_PORT}\nPersistentKeepalive = {PERSISTENT_KEEPALIVE}\n",
            peer = self.peer_public_key,
            allowed = self.allowed_ips(),
            endpoint = self.endpoint,
        );
        private_b64.zeroize();
        Ok(Secret::new(out))
    }
}

pub fn validate_dns(dns: &DnsChoice) -> Result<(), ConfError> {
    match dns {
        DnsChoice::Nord => Ok(()),
        DnsChoice::Custom(list) => {
            if list.is_empty() || list.len() > MAX_CUSTOM_DNS {
                return Err(ConfError::DnsCount);
            }
            for ip in list {
                match ip {
                    IpAddr::V4(v4) if is_public_unicast_v4(*v4) => {}
                    other => return Err(ConfError::DnsNotAllowed(*other)),
                }
            }
            Ok(())
        }
    }
}

/// `true` for a globally routable unicast IPv4 address.
pub fn is_public_unicast_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0                                   // 0.0.0.0/8 "this network"
        || (a == 100 && (64..=127).contains(&b))    // 100.64.0.0/10 shared (CGNAT)
        || (a == 192 && b == 0 && c == 0)           // 192.0.0.0/24 protocol assignments
        || (a == 198 && (b == 18 || b == 19))       // 198.18.0.0/15 benchmarking
        || a >= 240) // 240.0.0.0/4 reserved
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER_PUB: &str = "fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ=";
    // Fake private key used only in tests.
    const FAKE_PRIV: &str = "UFJJVkFURS1LRVktRk9SLVRFU1RTLU9OTFktMDAwMDA=";

    fn spec() -> TunnelSpec {
        TunnelSpec {
            private_key: Secret::new(WgKey::from_base64(FAKE_PRIV).unwrap()),
            peer_public_key: WgKey::from_base64(SERVER_PUB).unwrap(),
            endpoint: Ipv4Addr::new(187, 13, 199, 173),
            dns: DnsChoice::Nord,
            kill_switch: true,
            allow_lan: false,
        }
    }

    #[test]
    fn renders_expected_config() {
        let rendered = spec().render().unwrap();
        let expected = format!(
            "[Interface]\nPrivateKey = {FAKE_PRIV}\nAddress = 10.5.0.2/16\nDNS = 103.86.96.100, 103.86.99.100\n\n\
             [Peer]\nPublicKey = {SERVER_PUB}\nAllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = 187.13.199.173:51820\nPersistentKeepalive = 25\n"
        );
        assert_eq!(rendered.expose(), &expected);
        assert_eq!(format!("{rendered:?}"), "[redacted]");
    }

    #[test]
    fn kill_switch_off_splits_routes() {
        let mut s = spec();
        s.kill_switch = false;
        let r = s.render().unwrap();
        assert!(
            r.expose()
                .contains("AllowedIPs = 0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1\n")
        );
        assert!(!r.expose().contains("/0"));
    }

    #[test]
    fn local_network_turns_wireguard_blocking_off() {
        let mut s = spec();
        s.allow_lan = true;
        let r = s.render().unwrap();
        assert!(r.expose().contains(
            "AllowedIPs = 0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1
"
        ));
    }

    #[test]
    fn custom_dns() {
        let mut s = spec();
        s.dns = DnsChoice::Custom(vec!["9.9.9.9".parse().unwrap()]);
        assert!(s.render().unwrap().expose().contains("DNS = 9.9.9.9\n"));
    }

    #[test]
    fn rejects_bad_dns() {
        for bad in [
            vec![],
            vec!["192.168.1.1".parse().unwrap()],
            vec!["2606:4700:4700::1111".parse().unwrap()],
            vec![
                "1.1.1.1".parse().unwrap(),
                "8.8.8.8".parse().unwrap(),
                "9.9.9.9".parse().unwrap(),
            ],
        ] {
            let mut s = spec();
            s.dns = DnsChoice::Custom(bad);
            assert!(s.render().is_err());
        }
    }

    #[test]
    fn rejects_non_public_endpoints() {
        for ip in [
            "10.0.0.1",
            "127.0.0.1",
            "169.254.1.1",
            "192.168.0.1",
            "172.16.5.4",
            "100.64.0.1",
            "0.1.2.3",
            "224.0.0.1",
            "255.255.255.255",
            "203.0.113.5",
            "198.18.0.1",
            "240.0.0.1",
        ] {
            let mut s = spec();
            s.endpoint = ip.parse().unwrap();
            assert_eq!(
                s.validate(),
                Err(ConfError::EndpointNotPublic(s.endpoint)),
                "{ip}"
            );
        }
    }

    #[test]
    fn accepts_public_endpoint() {
        assert!(is_public_unicast_v4("185.65.135.1".parse().unwrap()));
    }

    #[test]
    fn rejects_identical_keys() {
        let mut s = spec();
        s.peer_public_key = *s.private_key.expose();
        assert_eq!(s.validate(), Err(ConfError::SameKeys));
    }
}
