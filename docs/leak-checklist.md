# Leak checklist

Run it on every release candidate, on a real Windows 11 machine. Steps marked
**(admin)** need an elevated PowerShell. Never paste your access token or the
generated configuration into an issue: the scripts never print them.

## Setup

Install the release candidate with its installer (`target\release\bundle\nsis\Farline_<version>_x64-setup.exe`, or the draft release's asset). The checks below drive the service with `devcli`, built from the same commit:

```powershell
cargo build --release -p app-devcli
```

Then:

1. Disconnect the official NordVPN app if it is installed. It may stay installed: Farline refuses to connect while it is connected.
2. Note your real public IP, so you can check later that it no longer shows:

   ```powershell
   (Invoke-RestMethod https://api.nordvpn.com/v1/helpers/ips/insights).ip
   ```

3. Set your token for `devcli` once. It is typed hidden and stored in your user environment:

   ```powershell
   [Environment]::SetEnvironmentVariable('NORD_TOKEN', (Read-Host 'NordVPN token' -MaskInput), 'User')
   ```

   Open a new terminal afterwards so that it sees the variable.

## 1. Connection

- [ ] `target\release\devcli svc connect --country France` prints `Connected fr… [kill switch]`.
- [ ] `target\release\devcli svc status` shows the same server.
- [ ] In another terminal, `target\release\devcli svc watch` shows `rx`/`tx` growing and a recent handshake.

## 2. Automated leak test (admin)

```powershell
.\scripts\leak-test.ps1 -BaselineIp <your real IP> -CrashTest
```

- [ ] **Adapter and route**: `farline0` is up and 1.1.1.1 is routed through it.
- [ ] **Public IP**: NordVPN's insights say `protected = true`, and the IP differs from your real one.
- [ ] **DNS**: while resolving names, every port 53 packet comes from or goes to the tunnel address (pktmon capture). The tunnel adapter itself shows DNS in clear before encryption: that is expected.
- [ ] **IPv6**: a TCP connection to a public IPv6 address fails.
- [ ] **Kill switch**: once the tunnel process is killed, nothing leaves the machine.
- [ ] **Recovery**: the manager restarts the tunnel within 45 s.

The script writes details to `%TEMP%\farline-leak-test`.

## 3. Manual checks

- [ ] **DNS leak site**: open dnsleaktest.com and run the extended test. Every resolver shown belongs to NordVPN, not your ISP.
- [ ] **Without kill switch**: run `devcli svc connect --country France --no-kill-switch`, then `leak-test.ps1` without `-CrashTest`. Public IP, DNS and IPv6 must still pass.
- [ ] **Network change**: while connected, switch Wi-Fi networks or unplug and replug Ethernet. `svc watch` shows the handshake coming back, and `leak-test.ps1` passes again.
- [ ] **Sleep**: put the PC to sleep for a few minutes, then wake it. The connection comes back to `Connected`, or stays `Reconnecting` with traffic blocked. It never shows `Connected` while traffic leaks.
- [ ] **Reboot while connected (kill switch on)**: after the reboot, `svc status` shows `Connected` or `Reconnecting` before any browser can load a page outside the tunnel.
- [ ] **Manager restart (admin)**: run `Restart-Service FarlineManager` while connected. The tunnel survives, and `svc status` shows `Connected` again.
- [ ] **Official app conflict**: connect the official app, then try `svc connect`. It is refused with `conflictOfficialApp`, and nothing of the official app is changed.
- [ ] **Local network access** (setting on, kill switch on, then connect from the app): the router answers `ping` (its address is in `ipconfig`), a printer or NAS of the network is reachable, `Resolve-DnsName example.com -Server <router address>` fails, `leak-test.ps1 -CrashTest` passes (traffic to the Internet stays blocked while the tunnel is down), and dnsleaktest.com shows only NordVPN resolvers.
- [ ] **Disconnect**: `svc disconnect` gives the real IP back. In an elevated terminal, `netsh wfp show filters` written to a file contains no `Farline guard` entry.

## 4. Interface

- [ ] The interface opens without administrator rights (Task Manager, Details tab: the `Elevated` column says No for `farline.exe`), including when started from the installer's last page.
- [ ] Pasting the token, connecting from the map, the country list and the search, switching countries and disconnecting all work, and the tray icon follows the state.
- [ ] Each connection, cut and interruption shows a notification with the place (setting on), window in front or not.
- [ ] Copying a token after "Open Nord Account" signs in, brings the window back and empties the clipboard.
- [ ] With "Stay signed in", the app connects after a restart without a valid token; "Forget the token" removes both `farline/` entries of the Credential Manager.
- [ ] The tray menu connects to a favourite and a recent place, changes server within the country and opens the settings.
- [ ] The desktop and Start menu shortcut switches add and remove `Farline.lnk` in the user's Desktop and Start menu Programs folders; the app pinned from either shows a single taskbar button when running.
- [ ] "Start with Windows" plus "Start in the notification area": after signing in again, only the tray icon appears. "When the app starts: Quick connect" connects once the service answers.
- [ ] "Hide virtual locations": virtual cities disappear from the chart, the list and the search, and a country connection never picks a virtual server.

## 5. Linux

`sudo scripts/test-linux-net.sh` first (no account needed, service stopped). Then install the package and connect from the app, or with `devcli svc connect --country France`.

- [ ] `sudo scripts/leak-test.sh --crash` passes with the kill switch.
- [ ] `sudo scripts/leak-test.sh --no-kill-switch` passes without it.
- [ ] `sudo scripts/leak-test.sh --lan <router address>` passes with local network access on.
- [ ] Reboot while connected with the kill switch on: the connection comes back, and nothing gets out before it does.
- [ ] `sudo systemctl restart farline` while connected: the tunnel survives.
- [ ] Installing the same package again while connected: the tunnel survives.
- [ ] The interface runs as the user (`ps -o user= -C farline`), the token survives a restart of the app, and the tray icon follows the state.
- [ ] After `sudo apt remove farline`: `ip link show farline0`, `sudo nft list table inet farline`, `ls /var/lib/farline` and `systemctl status farline` all find nothing, and names still resolve.

## 6. Uninstall on Windows leaves no trace (admin)

Uninstall Farline from Windows Settings > Apps.

- [ ] `sc.exe query FarlineManager` and `sc.exe query 'WireGuardTunnel$farline0'` both report that the service does not exist.
- [ ] `Get-NetAdapter farline0` finds nothing.
- [ ] `netsh wfp show filters` contains no `Farline` entry.
- [ ] `%ProgramData%\Farline` and `%ProgramFiles%\Farline` are gone.
