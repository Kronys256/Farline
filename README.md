# Farline

A lightweight, open-source Windows client that connects to NordVPN servers over WireGuard (NordLynx), with a map you can click.

> **Unofficial client, not affiliated with Nord Security. NordVPN is a trademark of Nord Security.**

[Français](README.fr.md)

For Windows and Linux.

## What it does

- Connects in one click to the best server NordVPN recommends at that moment: anywhere, in a country, in a city, or a specific server (`fr1282`).
- A chart of the world: click a city to choose it, double-click to connect or to move there. A country list with flags and a filter does the same.
- Kill switch on by default: nothing leaves the PC outside the tunnel, IPv6 included, even while switching servers or after a tunnel crash.
- DNS through Nord, or one or two public resolvers of your choice.
- Optional local network access (printers, NAS, casting) while connected, with DNS kept in the tunnel.
- Connect when the app starts (quick connect or last place), a preferred place for quick connect, a notification each time the connection is made or lost, hide virtual locations, desktop and Start menu shortcuts that can be changed at any time.
- Favourites, recent places, a P2P filter, start with Windows (in the notification area or not), tray icon with favourites, recent places and server change, light, dark or system theme, in English, French, German, Spanish, Italian and Brazilian Portuguese (the Windows language by default).
- Updates: the app offers each new release with its changes and shows what changed once updated. On Windows it installs it itself, after verifying its signature; on Linux it links to the package. It can be turned off.
- No telemetry. Network calls go to the NordVPN API (server list, recommendations, your WireGuard key, your public IP) and, unless you turn update checks off, to GitHub (`latest.json` of this repository's releases, then the installer).

## Requirements

- Windows 10 or 11, x64, or an x64 Linux with systemd, kernel 5.6 or later and glibc 2.35 or later: Ubuntu 22.04, Debian 12, Fedora 36 and later.
- An active NordVPN subscription and an **access token**, created in Nord Account under NordVPN > [Access tokens](https://my.nordaccount.com/dashboard/nordvpn/access-tokens/). The app opens that page for you.
- Administrator rights once, to install the background service.

The official NordVPN app is not needed. It can stay installed: Farline only refuses to connect while the official app is connected, and never touches it.

## Install on Windows

1. Download `Farline_<version>_x64-setup.exe` from the [latest release](https://github.com/Kronys256/Farline/releases/latest).
2. Optionally check it against `SHA256SUMS` from the same release:

   ```powershell
   (Get-FileHash .\Farline_1.1.0_x64-setup.exe -Algorithm SHA256).Hash
   ```

3. Run it. The binaries are not signed yet, so Windows SmartScreen may warn about an unknown publisher: choose **More info**, then **Run anyway**. Windows then asks for administrator rights, for the service.
4. Click **Open Nord Account**, generate an access token and copy it: Farline picks it up. You can also paste it.

The token is kept in the Windows Credential Manager, for your Windows account only. If you choose **Stay signed in**, your WireGuard key is kept there too: the app goes on working when the token expires, and revoking the token at Nord is not enough to cut the PC off ([details](SECURITY.md#the-token-and-the-key)). **Settings > Forget the token** erases both from the PC. The token stays valid at Nord until you revoke it in Nord Account.

## Install on Linux

Download the package from the [latest release](https://github.com/Kronys256/Farline/releases/latest), then:

```bash
sudo apt install ./Farline_1.1.0_amd64.deb        # Ubuntu, Debian, Mint
sudo dnf install ./Farline-1.1.0-1.x86_64.rpm     # Fedora
```

The service starts by itself. Updating is the same command with the new package; a connection that is up survives it.

- The token (and the key) are kept in the system keyring (GNOME Keyring or KWallet), which must be installed and unlocked.
- On GNOME, the tray icon needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) (already there on Ubuntu). Without it, start the app again to bring its window back.
- With the kill switch on, containers and virtual machines go through the tunnel. Reaching them from the PC needs **Local network access**.

## Uninstall

**Linux**: `sudo apt remove farline` or `sudo dnf remove farline`. This removes the tunnel, the firewall rules, the DNS settings and the service's data. Use **Forget the token** first to erase it from the keyring.

**Windows**: Windows Settings > Apps > Farline > Uninstall. This removes the service, the network adapter, the firewall rules and the service's data. To also erase the token, use **Forget the token** first, or delete the `farline/nord-access-token` and `farline/wireguard-key` entries in the Credential Manager (Windows credentials).

## How it works

| Part | Runs as | Role |
|---|---|---|
| `farline.exe` | You | The interface (Tauri, Vue). Talks to NordVPN for the server list and your WireGuard key, and to the service through a local named pipe. Never runs as administrator. |
| `farline-service.exe` | LocalSystem | The manager service. Checks with NordVPN that the server you asked for is a real one, writes the WireGuard configuration (encrypted with DPAPI), starts the tunnel, holds the firewall guard and reports the state. |
| `tunnel.dll`, `wireguard.dll` | LocalSystem | The official WireGuard tunnel service and WireGuardNT driver, unmodified. |

On Linux, the interface is `/usr/bin/farline` and the service one root daemon, `farline.service`, limited by systemd to network administration. WireGuard is in the kernel; the daemon sets the routes, the DNS (systemd-resolved, or `/etc/resolv.conf` without it) and an nftables table, `inet farline`. The interface reaches it through a Unix socket.

The interface cannot make the service connect to anything but a NordVPN server: the service looks the server up itself and rejects any address or key that does not match. More in [docs/ipc.md](docs/ipc.md) and [SECURITY.md](SECURITY.md).

## Limitations

- x64 only. No Flatpak or AppImage: the service needs a system package.
- IPv4 only: NordLynx servers have no IPv6, so IPv6 is blocked while connected.
- No obfuscated, Double VPN, Onion or dedicated IP servers.
- Unsigned binaries (see Install).

## Build from source

Prerequisites: Rust (the version in `rust-toolchain.toml`), Node.js 24, pnpm, Visual Studio Build Tools with the C++ workload, Git.

```powershell
# WireGuard binaries, from pinned upstream sources (downloads its own Go toolchain)
.\scripts\build-wireguard-deps.ps1
pnpm install
pnpm tauri build          # installer in target\release\bundle\nsis\
```

On Linux, the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/#linux) replace Visual Studio, and nothing else is needed: `pnpm install`, then `pnpm tauri build` (packages in `target/release/bundle/`). `sudo scripts/test-linux-net.sh` tests the service against a WireGuard server in isolated network namespaces.

For development:

```powershell
cargo build --release -p app-service
.\scripts\dev-install.ps1     # elevated: installs the service from target\release
pnpm tauri dev                # the interface, with hot reload
pnpm --dir ui dev:mock        # the interface alone in a browser, with fake data
```

Checks: `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `pnpm --dir ui lint`, `pnpm --dir ui test`, `pnpm --dir ui screenshots` (Playwright). Before a release, go through [docs/leak-checklist.md](docs/leak-checklist.md).

## Licence

[MIT](LICENSE). Third-party components and their licences: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). WireGuard is a registered trademark of Jason A. Donenfeld.
