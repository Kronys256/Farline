#!/bin/bash
# Runs crates/service/tests/linux_system.rs (root): the real Linux backend
# against a WireGuard server, without NordVPN and without touching the host's
# network. Two namespaces: `client`, and `world`, which is at once the router
# (192.168.77.1), the WireGuard server (203.0.113.10) and the Internet
# (198.51.100.1, 2001:db8::1).
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(id -u)" = 0 ] || { echo "run as root"; exit 2; }
if [ -d "/var/lib/$(sed -n 's/^ *"id": "\(.*\)",$/\1/p' brand.json)" ]; then
  systemctl is-active -q "$(sed -n 's/^ *"id": "\(.*\)",$/\1/p' brand.json)" 2>/dev/null &&
    { echo "stop the service first: the test uses its state directory"; exit 2; }
fi
BIN=$(cargo test -p app-service --test linux_system --no-run --message-format=json 2>/dev/null |
  sed -n 's/.*"executable":"\([^"]*linux_system[^"]*\)".*/\1/p' | tail -1)
[ -x "$BIN" ] || { echo "the test did not build"; exit 1; }

C=vpntest-client W=vpntest-world
cleanup() {
  kill "${SERVERS:-}" 2>/dev/null || true
  ip netns del $C 2>/dev/null || true
  ip netns del $W 2>/dev/null || true
}
trap cleanup EXIT
cleanup
ip netns add $C; ip netns add $W
ip -n $C link add eth0 type veth peer name eth0 netns $W
c() { ip -n $C "$@"; }; w() { ip -n $W "$@"; }
c link set lo up; w link set lo up; c link set eth0 up; w link set eth0 up
c addr add 192.168.77.2/24 dev eth0; w addr add 192.168.77.1/24 dev eth0
c route add default via 192.168.77.1
c -6 addr add 2001:db8:1::2/64 dev eth0 nodad; w -6 addr add 2001:db8:1::1/64 dev eth0 nodad
c -6 route add default via 2001:db8:1::1
w addr add 203.0.113.10/32 dev lo; w addr add 198.51.100.1/32 dev lo; w -6 addr add 2001:db8::1/128 dev lo

CLIENT_KEY=$(wg genkey) SERVER_KEY=$(wg genkey)
SERVER_PUB=$(wg pubkey <<<"$SERVER_KEY"); export CLIENT_KEY SERVER_PUB
w link add wg0 type wireguard
ip netns exec $W wg set wg0 listen-port 51820 private-key /dev/stdin \
  peer "$(wg pubkey <<<"$CLIENT_KEY")" allowed-ips 10.5.0.2/32 <<<"$SERVER_KEY"
w addr add 10.5.0.1/16 dev wg0; w link set wg0 up

ip netns exec $W python3 - <<'PY' &
import socket, threading
def tcp(family, address):
    s = socket.socket(family); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind((address, 80)); s.listen()
    while True:
        c, peer = s.accept(); c.sendall(peer[0].encode()); c.close()
def udp(address, port):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind((address, port))
    while True:
        data, peer = s.recvfrom(64); s.sendto(data, peer)
jobs = [(tcp, (socket.AF_INET, "198.51.100.1")), (tcp, (socket.AF_INET6, "2001:db8::1")),
        (udp, ("192.168.77.1", 53)), (udp, ("192.168.77.1", 5000)), (udp, ("203.0.113.10", 5000))]
threads = [threading.Thread(target=f, args=a) for f, a in jobs]
[t.start() for t in threads]; [t.join() for t in threads]
PY
SERVERS=$!
sleep 1
# Private /etc (copy) and /var/lib: the test rewrites resolv.conf and keeps a key.
export BIN
nsenter --net=/run/netns/$C unshare --mount bash -euc '
  t=$(mktemp -d); mount -t tmpfs none "$t"; cp -a /etc "$t/etc"; rm -f "$t/etc/resolv.conf"
  echo "nameserver 192.168.77.1" >"$t/etc/resolv.conf"
  mount --bind "$t/etc" /etc; mkdir -p "$t/state"
  id=$(sed -n "s/^ *\"id\": \"\(.*\)\",$/\1/p" brand.json)
  mkdir -p "/var/lib/$id"; mount --bind "$t/state" "/var/lib/$id"
  mount -t sysfs none /sys
  "$BIN" --ignored --nocapture'
