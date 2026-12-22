//! Detection of a connected official NordVPN app. Read only: nothing that
//! belongs to it is ever modified. Its interfaces exist only while it is
//! connected, so an idle app does not get in the way (unlike on Windows).

use std::net::Ipv4Addr;

use app_core::conf::NORDLYNX_ADDRESS;
use app_ipc::Conflict;
use serde::Deserialize;

use super::paths::INTERFACE;
use super::run;

const OFFICIAL_INTERFACES: [&str; 2] = ["nordlynx", "nordtun"];

#[derive(Debug, Deserialize)]
struct Link {
    #[serde(default)]
    ifname: String,
    #[serde(default)]
    addr_info: Vec<Address>,
}

#[derive(Debug, Deserialize)]
struct Address {
    local: Option<Ipv4Addr>,
}

fn find(json: &str) -> Option<String> {
    let links: Vec<Link> = serde_json::from_str(json).ok()?;
    links
        .into_iter()
        .filter(|l| l.ifname != INTERFACE)
        .find(|l| {
            OFFICIAL_INTERFACES.contains(&l.ifname.as_str())
                || l.addr_info
                    .iter()
                    .any(|a| a.local == Some(NORDLYNX_ADDRESS))
        })
        .map(|l| l.ifname)
}

pub fn detect() -> Option<Conflict> {
    let json = run("ip", &["-4", "-json", "address", "show", "up"], None).ok()?;
    let interface = find(&json)?;
    tracing::info!(%interface, "the official app is connected");
    Some(Conflict::OfficialAppConnected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_official_interface_and_ignores_ours() {
        let link = |name: &str, ip: &str| {
            format!(r#"{{"ifname":"{name}","addr_info":[{{"family":"inet","local":"{ip}"}}]}}"#)
        };
        let list = |links: &[String]| format!("[{}]", links.join(","));
        let eth = link("eth0", "192.168.1.20");
        assert_eq!(
            find(&list(&[eth.clone(), link(INTERFACE, "10.5.0.2")])),
            None
        );
        assert_eq!(
            find(&list(&[eth.clone(), link("nordlynx", "10.5.0.2")])).as_deref(),
            Some("nordlynx")
        );
        assert_eq!(
            find(&list(&[eth, link("wg0", "10.5.0.2")])).as_deref(),
            Some("wg0")
        );
    }
}
