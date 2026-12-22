//! The real Linux backend against a real WireGuard server, in isolated network
//! namespaces. Needs root: run by `scripts/test-linux-net.sh`, which builds the
//! namespaces and says who is where.
#![cfg(target_os = "linux")]

use std::io::Read as _;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::Duration;

use app_core::Secret;
use app_service::backend::{GuardExtras, GuardMode, TunnelBackend as _};
use app_service::platform::linux::backend::LinuxBackend;

const SERVER: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 10);
const TIMEOUT: Duration = Duration::from_millis(1500);

/// Who a host sees us as: its test server answers with the client's address.
fn seen_by(host: &str) -> Option<String> {
    let addr: SocketAddr = format!("{host}:80").parse().unwrap();
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    Some(answer)
}

/// Whether a UDP echo server answers.
fn echo(host: &str, port: u16) -> bool {
    let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket.send_to(b"ping", (host, port)).is_ok() && socket.recv(&mut [0; 16]).is_ok()
}

fn conf(allowed: &str) -> Secret<String> {
    let var = |name| std::env::var(name).expect("run by scripts/test-linux-net.sh");
    Secret::new(format!(
        "[Interface]\nPrivateKey = {}\nAddress = 10.5.0.2/16\nDNS = 103.86.96.100\n\n[Peer]\nPublicKey = {}\nAllowedIPs = {allowed}\nEndpoint = {SERVER}:51820\nPersistentKeepalive = 25\n",
        var("CLIENT_KEY"),
        var("SERVER_PUB"),
    ))
}

const INTERNET: &str = "198.51.100.1";
const INTERNET_V6: &str = "[2001:db8::1]";
const ROUTER: &str = "192.168.77.1";
const OUTSIDE: Option<&str> = Some("192.168.77.2");
const INSIDE: Option<&str> = Some("10.5.0.2");

#[test]
#[ignore = "needs root and scripts/test-linux-net.sh"]
fn tunnel_and_guard() {
    let backend = LinuxBackend;
    let extras = |lan| GuardExtras {
        peer: Some(SERVER),
        lan,
    };
    let resolv = || std::fs::read_to_string("/etc/resolv.conf").unwrap();
    let original = resolv();

    // The bench itself: everything reachable directly.
    assert_eq!(seen_by(INTERNET).as_deref(), OUTSIDE);
    assert!(seen_by(INTERNET_V6).is_some());
    assert!(echo(ROUTER, 53) && echo(ROUTER, 5000));

    // Connecting: nothing gets out, not even to the server's other ports.
    backend
        .set_guard(GuardMode::BlockAll, extras(false))
        .unwrap();
    assert_eq!(seen_by(INTERNET), None);
    assert_eq!(seen_by(INTERNET_V6), None);
    assert!(!echo(ROUTER, 5000));
    assert!(!echo(&SERVER.to_string(), 5000));

    // The tunnel comes up behind the block, its traffic does not get through yet.
    backend.start_tunnel(&conf("0.0.0.0/0, ::/0")).unwrap();
    assert!(backend.tunnel_running());
    assert!(resolv().contains("nameserver 103.86.96.100"));
    assert_eq!(seen_by(INTERNET), None);

    // Connected: through the tunnel only.
    backend.set_guard(GuardMode::Tunnel, extras(false)).unwrap();
    assert_eq!(seen_by(INTERNET).as_deref(), INSIDE);
    assert_eq!(seen_by(INTERNET_V6), None);
    assert!(
        !echo(ROUTER, 5000),
        "the local network is closed by default"
    );
    let stats = backend.stats().unwrap();
    assert!(stats.last_handshake.is_some() && stats.rx_bytes > 0);

    // Something rewrites resolv.conf: taken over again at the next check.
    std::fs::write("/etc/resolv.conf", "nameserver 192.168.77.1\n").unwrap();
    assert!(backend.tunnel_running());
    assert!(resolv().contains("103.86.96.100"));
    std::fs::write("/etc/resolv.conf", &original).unwrap();
    assert!(backend.tunnel_running());

    // Local network allowed: reachable, except for DNS.
    backend.set_guard(GuardMode::Tunnel, extras(true)).unwrap();
    assert!(echo(ROUTER, 5000));
    assert!(!echo(ROUTER, 53), "DNS must stay in the tunnel");
    assert_eq!(seen_by(INTERNET).as_deref(), INSIDE);

    // The interface disappears: the guard alone holds, local network or not.
    std::process::Command::new("ip")
        .args(["link", "del", app_brand::TUNNEL])
        .status()
        .unwrap();
    assert!(!backend.tunnel_running());
    assert_eq!(seen_by(INTERNET), None);
    backend.set_guard(GuardMode::Tunnel, extras(false)).unwrap();
    assert_eq!(seen_by(INTERNET), None);
    backend.restart_tunnel().unwrap();
    assert_eq!(seen_by(INTERNET).as_deref(), INSIDE);

    // Without the kill switch: same path, IPv6 closed, local network open.
    backend
        .start_tunnel(&conf("0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1"))
        .unwrap();
    backend
        .set_guard(GuardMode::BlockIpv6, extras(false))
        .unwrap();
    assert_eq!(seen_by(INTERNET).as_deref(), INSIDE);
    assert_eq!(seen_by(INTERNET_V6), None);
    assert!(echo(ROUTER, 5000));

    // Disconnected: as if nothing had happened.
    backend.stop_tunnel().unwrap();
    backend.set_guard(GuardMode::Off, extras(false)).unwrap();
    assert_eq!(seen_by(INTERNET).as_deref(), OUTSIDE);
    assert!(seen_by(INTERNET_V6).is_some());
    assert_eq!(resolv(), original);
    let rules = std::process::Command::new("ip")
        .arg("rule")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&rules.stdout).lines().count(), 3);
}
