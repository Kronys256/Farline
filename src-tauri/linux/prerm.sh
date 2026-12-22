#!/bin/sh
# Before a removal, not an upgrade: `remove` for dpkg, 0 for rpm. Takes away
# the tunnel, the routes, the DNS settings, the firewall rules and the state.
case "$1" in
  remove | 0) ;;
  *) exit 0 ;;
esac
if [ -d /run/systemd/system ]; then
  systemctl disable --now farline.service || true
fi
/usr/libexec/farline/farline-service uninstall || true
