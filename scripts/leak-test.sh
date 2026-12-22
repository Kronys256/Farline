#!/bin/bash
# Leak test on Linux (root), while connected. Counterpart of leak-test.ps1.
#
#   sudo scripts/leak-test.sh [--no-kill-switch] [--lan <router address>] [--crash]
#
#   --no-kill-switch  the connection was made without the kill switch
#   --lan <address>   local network access is on: the router must answer, but
#                     not as a DNS server
#   --crash           removes the tunnel, then kills the daemon: nothing may
#                     get out meanwhile, and the connection must come back
set -u
cd "$(dirname "$0")/.." || exit 2
ID=$(sed -n 's/^ *"id": "\(.*\)",$/\1/p' brand.json)
IF=$(sed -n 's/^ *"tunnel": "\(.*\)",$/\1/p' brand.json)
KILL_SWITCH=1 CRASH=0 LAN=
while [ $# -gt 0 ]; do
  case $1 in
    --no-kill-switch) KILL_SWITCH=0 ;;
    --lan) LAN=$2; shift ;;
    --crash) CRASH=1 ;;
    *) sed -n '2,12p' "$0"; exit 2 ;;
  esac
  shift
done
[ "$(id -u)" = 0 ] || { echo "run as root"; exit 2; }
[ -e "/sys/class/net/$IF" ] || { echo "not connected: no $IF interface"; exit 2; }

FAILED=0
pass() { echo "[pass] $1"; }
fail() { echo "[FAIL] $1"; FAILED=1; }
# expect <0: must succeed | 1: must fail> <description> <command...>
expect() {
  local want=$1 what=$2; shift 2
  if "$@" >/dev/null 2>&1; then [ "$want" = 0 ] && pass "$what" || fail "$what"
  else [ "$want" = 1 ] && pass "$what" || fail "$what"; fi
}
get() { curl -sS --max-time "${T:-6}" "$@"; }
insights() { get https://api.nordvpn.com/v1/helpers/ips/insights 2>/dev/null; }
# The interface leading outside the tunnel.
OUT=$(ip -json route show default table main | sed -n 's/.*"dev": *"\([^"]*\)".*/\1/p' | head -1)

echo "== Public address"
R=$(insights)
if echo "$R" | grep -q '"protected":true'; then
  pass "seen as a NordVPN address ($(echo "$R" | sed -n 's/.*"country":"\([^"]*\)".*/\1/p'))"
else fail "not seen as protected"; fi

echo "== DNS"
CAPTURE=$(mktemp)
timeout 12 tcpdump -n -i "$OUT" 'port 53 or port 853' >"$CAPTURE" 2>/dev/null &
TCPDUMP=$!
sleep 1
for i in 1 2 3; do getent ahostsv4 "leak-$RANDOM-$i.example.com" >/dev/null; done
expect 0 "names resolve" getent ahostsv4 example.com
sleep 1; kill "$TCPDUMP" 2>/dev/null; wait "$TCPDUMP" 2>/dev/null
if grep -q . "$CAPTURE"; then fail "DNS queries on $OUT:"; head -5 "$CAPTURE"; else pass "no DNS query on $OUT"; fi
rm -f "$CAPTURE"

echo "== IPv6"
expect 1 "no IPv6 connection" get -6 'https://[2606:4700:4700::1111]/'
if [ $KILL_SWITCH = 1 ]; then
  echo "== Kill switch"
  expect 1 "nothing gets out through $OUT" get --interface "$OUT" https://1.1.1.1/
fi
if [ -n "$LAN" ]; then
  echo "== Local network"
  expect 0 "$LAN answers" ping -c1 -W2 "$LAN"
  expect 1 "$LAN is not reachable as a DNS server" dig +time=2 +tries=1 @"$LAN" example.com
fi

if [ $CRASH = 1 ]; then
  # Anything answering during 4 s must still be seen as protected.
  watch_out() {
    local end=$((SECONDS + 4)) r leak=0
    while [ $SECONDS -lt $end ]; do
      r=$(T=1 insights); echo "$r" | grep -q '"protected":false' && leak=1
    done
    [ $leak = 0 ] && pass "$1" || fail "$1"
  }
  back() {
    for _ in $(seq 15); do insights | grep -q '"protected":true' && { pass "$1"; return; }; sleep 1; done
    fail "$1"
  }
  echo "== Tunnel removed"
  ip link del "$IF"
  watch_out "no unprotected traffic"
  back "the tunnel comes back"
  echo "== Daemon killed"
  systemctl kill -s KILL "$ID"
  expect 0 "the firewall rules are still there" nft list table inet "$ID"
  expect 1 "nothing gets out through $OUT" get --interface "$OUT" https://1.1.1.1/
  watch_out "no unprotected traffic"
  back "still connected"
  expect 0 "the daemon is back" systemctl is-active "$ID"
fi

echo
[ $FAILED = 0 ] && echo "All checks passed." || echo "Some checks FAILED."
exit $FAILED
