# Farline

A lightweight, open-source Windows client that connects to NordVPN servers over WireGuard (NordLynx), with a map you can click.

> **Unofficial client, not affiliated with Nord Security. NordVPN is a trademark of Nord Security.**

[Français](README.fr.md)

## What it does

- Connects in one click to the best server NordVPN recommends at that moment: anywhere, in a country, in a city, or a specific server (`fr1282`).
- A chart of the world: click a city to choose it, double-click to connect or to move there. A country list with flags and a filter does the same.
- Kill switch on by default: nothing leaves the PC outside the tunnel, IPv6 included, even while switching servers or after a tunnel crash.
- DNS through Nord, or one or two public resolvers of your choice.
- Optional local network access (printers, NAS, casting) while connected, with DNS kept in the tunnel.
- Connect when the app starts (quick connect or last place), Windows notifications, hide virtual locations, desktop and Start menu shortcuts that can be changed at any time.
- Favourites, recent places, a P2P filter, start with Windows (in the notification area or not), tray icon, light, dark or system theme, in English, French, German, Spanish, Italian and Brazilian Portuguese (the Windows language by default).
- Automatic updates: the app offers each new release with its changes, verifies its signature, and shows what changed once updated. It can be turned off.
- No telemetry. Network calls go to the NordVPN API (server list, recommendations, your WireGuard key, your public IP) and, unless you turn update checks off, to GitHub (`latest.json` of this repository's releases, then the installer).

## Requirements

- Windows 10 or 11, x64. Developed and tested on Windows 11.
- An active NordVPN subscription and an **access token**, created in Nord Account under NordVPN > [Access tokens](https://my.nordaccount.com/dashboard/nordvpn/access-tokens/). The app opens that page for you.
- Administrator rights once, to install the background service.

The official NordVPN app is not needed. It can stay installed: Farline only refuses to connect while the official app is connected, and never touches it.

## Install

1. Download `Farline_<version>_x64-setup.exe` from the [latest release](https://github.com/Kronys256/Farline/releases/latest).
2. Optionally check it against `SHA256SUMS` from the same release:

   ```powershell
   (Get-FileHash .\Farline_0.9.0_x64-setup.exe -Algorithm SHA256).Hash
   ```

3. Run it. The binaries are not signed yet, so Windows SmartScreen may warn about an unknown publisher: choose **More info**, then **Run anyway**. Windows then asks for administrator rights, for the service.
4. Paste your access token on the first screen.

The token is kept in the Windows Credential Manager, for your Windows account only. **Settings > Forget the token** erases it from the PC. It stays valid at Nord until you revoke it in Nord Account.

## Uninstall

Windows Settings > Apps > Farline > Uninstall. This removes the service, the network adapter, the firewall rules and the service's data. To also erase the token, use **Forget the token** first, or delete the `farline/nord-access-token` entry in the Credential Manager (Windows credentials).

## How it works

| Part | Runs as | Role |
|---|---|---|
| `farline.exe` | You | The interface (Tauri, Vue). Talks to NordVPN for the server list and your WireGuard key, and to the service through a local named pipe. Never runs as administrator. |
| `farline-service.exe` | LocalSystem | The manager service. Checks with NordVPN that the server you asked for is a real one, writes the WireGuard configuration (encrypted with DPAPI), starts the tunnel, holds the firewall guard and reports the state. |
| `tunnel.dll`, `wireguard.dll` | LocalSystem | The official WireGuard tunnel service and WireGuardNT driver, unmodified. |

The interface cannot make the service connect to anything but a NordVPN server: the service looks the server up itself and rejects any address or key that does not match. More in [docs/ipc.md](docs/ipc.md) and [SECURITY.md](SECURITY.md).

## Limitations

- Windows x64 only for now. A Linux version is possible later: most of the code is not tied to Windows.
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
