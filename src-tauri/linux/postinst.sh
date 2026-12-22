#!/bin/sh
# After an install or an upgrade (.deb and .rpm): the daemon's group, then the
# daemon itself. A tunnel that is up survives the restart.
set -e
systemd-sysusers /usr/lib/sysusers.d/farline.conf
# Not in a container or a chroot.
if [ -d /run/systemd/system ]; then
  systemctl daemon-reload
  systemctl enable farline.service
  systemctl restart farline.service
fi
