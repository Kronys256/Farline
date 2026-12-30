# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/). The app shows these notes when it offers an update and after it is updated.

## [1.2.0] - 2026-12-30

### Added

- Stay signed in: Farline can keep your WireGuard key next to the token, in the credential store of the system. An expired token then no longer stops the app, and the code Nord sends by email is not asked again on this PC. Or keep the token only, as before. The choice is made when signing in and can be changed in the settings.
- The token is picked up by itself once you copy it in Nord Account, then removed from the clipboard. Pasting it still works.
- Renew the token from the settings, without losing them.
- Preferred place: quick connect goes to the country or the city of your choice, or to the fastest server.
- Recent places as cards under the map: one click connects.
- Tray menu: current place and server, change server within the same country, favourites, recent places and settings.

### Changed

- Notifications show each time the connection is made, cut or interrupted, even with the window in front, and name the place. A connection from the tray menu or at launch that fails is announced too.
- The connection at launch waits for the network when it is not there yet.

## [1.1.0] - 2026-12-22

### Added

- Linux version: `.deb` (Ubuntu, Debian, Mint) and `.rpm` (Fedora, openSUSE) packages, x64, with the same features. The background service is a systemd daemon using the kernel's WireGuard and an nftables firewall guard that holds even if the daemon crashes. The access token is kept in the system keyring. New versions are announced in the app, with a link to download the package.

### Changed

- A connection with the kill switch on now fails if the firewall rules cannot be applied, instead of going on without them.

### Fixed

- With the kill switch on, a restart of the background service while connected cut the connection: its firewall blocked the tunnel itself.

## [1.0.1] - 2026-12-22

### Changed

- Chart (Relevé), Farline's own palette, is the default again, and comes first among the colours.

## [1.0.0] - 2026-12-22

First release.

> **Unofficial client, not affiliated with Nord Security. NordVPN is a trademark of Nord Security.**

### Added

- Connection to NordVPN servers over WireGuard (NordLynx): quick connect, by country, by city or to a specific server, using NordVPN's own recommendation of the moment.
- A world chart with borders and country names: click a city to choose it, double-click to connect or move there.
- A country list with flags and a filter: one click connects to the best server of that country.
- Search by country, city or server name (`fr1282`), favourites and recent places, P2P filter.
- Kill switch on by default, kept during server switches and after a tunnel crash; IPv6 blocked while connected.
- Optional local network access (printers, NAS, casting) while connected, with DNS kept in the tunnel.
- Nord DNS or custom public resolvers.
- Hide virtual locations: never offered nor picked.
- A look in the spirit of Lasso: light, dark or system mode, and seven colour palettes: Clay (the default), Cosmic, Arcade, Control room, Sage, Rainbow and Chart.
- English, French, German, Spanish, Italian and Brazilian Portuguese; the Windows display language by default, English otherwise.
- Tray icon, start with Windows (in the notification area or not), connect when the app starts (quick connect or last place).
- Windows notifications on connection changes while the window is hidden.
- Desktop and Start menu shortcuts: chosen in the installer, changed at any time in the settings.
- Automatic updates from GitHub releases, signed and verified before they install, with the changes shown before and after an update. Can be turned off.
- Detection of the official NordVPN app: Farline refuses to connect while it is connected, and never touches it.
- Installer that sets up the background service, and removes it with everything it created on uninstall.

### Known limitations

- Windows x64 only. The binaries are not code-signed: SmartScreen warns on first run.
- IPv4 only; no obfuscated, Double VPN, Onion or dedicated IP servers.
- The VPN connection is cut while an update installs.
