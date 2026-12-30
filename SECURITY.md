# Security

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting: the **Security** tab of this repository, then **Report a vulnerability**. You should get an answer within a week.

Never include your NordVPN access token, your WireGuard private key or a generated tunnel configuration in a report: none of them is needed to describe a problem.

## Supported versions

Only the latest release gets fixes.

## Threat model

Farline has two parts: the interface, which runs as the signed-in user and never as administrator, and a manager service running as LocalSystem, which starts the WireGuard tunnel and holds a firewall guard. They talk over a local named pipe ([docs/ipc.md](docs/ipc.md)).

| Threat | What Farline does |
|---|---|
| Someone on the local network (public Wi-Fi) | The kill switch blocks everything outside the tunnel, IPv6 included. DNS goes only to the configured servers. A firewall guard of the service keeps blocking during transitions and after a tunnel crash. The NordVPN API is reached over HTTPS only. |
| A non-elevated process of the same Windows user | It can read the token, and the WireGuard key if it is kept, like any process of that session can (a Windows limit). It can drive the pipe, but only with validated requests: no configuration file, path or script, and only a real NordVPN server, which the service looks up itself. No elevation, no redirection of traffic. |
| Another local user | Same limits. They cannot read your token or your key: the Credential Manager is per user. They can disconnect the VPN, or connect it to a NordVPN server with their own key. |
| A fake service or a squatted pipe | The pipe is created first by the service, other users cannot create instances of it, and the interface checks that the pipe belongs to the real service before it sends the private key. |
| DLL hijacking | The service loads its DLLs only from its own folder in Program Files, which only administrators can change. |
| A tampered update | The app installs an update only if its signature matches the public key built into it; the private key exists only as a secret of this repository's release workflow. Update checks can be turned off. |
| Supply chain | WireGuard is built from a pinned tag and commit; WireGuardNT is checked against a pinned SHA-256. Rust and JavaScript dependencies are locked. |
| Secrets in logs | Keys and tokens use types whose debug output is masked; the tunnel configuration is written encrypted (DPAPI) and deleted on disconnect. |

### On Linux

The same parts, with these differences:

| Threat | What Farline does |
|---|---|
| The service itself | One root daemon, limited by systemd: network administration is its only capability, home directories are hidden, system files are read-only except `/etc` (for `resolv.conf`). |
| A fake service | The socket is in `/run/farline`, which only root can write to. The interface checks that, and that the process serving it is root, before it sends the private key. |
| Another local user or service | Any local account can reach the socket, with the same limits as on Windows. The token, and the key if it is kept, are in the keyring of the user's session. |
| A crash of the daemon | The nftables rules stay: nothing opens until it is back. |
| The key at rest | While connected, the tunnel configuration is in `/var/lib/farline`, readable by root only, not encrypted. It is deleted on disconnect. |
| Rules of the firewall guard | While everything is blocked, only the daemon (told apart by a group of its own, `farline`) and the encrypted packets to the chosen server get out. |

### The token and the key

Farline needs your access token only to ask NordVPN for your WireGuard key. When signing in, you choose what the PC keeps, in the Windows Credential Manager or the Linux keyring:

- **Stay signed in**: the token and the key. The key keeps working when the token expires, so **revoking the token in Nord Account does not cut this PC off**. Use **Forget the token** on that PC: it erases both.
- **The token only**: the key stays in memory and is asked again at each start. Once the token is revoked, the app can no longer connect after it restarts.

After you click **Open Nord Account**, Farline reads the clipboard for at most five minutes. It ignores what was there before and keeps nothing but a text shaped exactly like a token (64 hexadecimal characters), which it sends to NordVPN only, then clears from the clipboard. The Windows clipboard history (Win+V), if you turned it on, may still hold a copy.

Out of scope: malware already running as administrator, SYSTEM or root, and physical access to an unlocked PC.

## Known limits

- On Windows, if the manager service itself crashes, its firewall guard is gone until Windows restarts it (a few seconds). WireGuard's own kill switch stays in place as long as the tunnel runs, except with **local network access** on: WireGuard's rules would block the local network, so they are not used and the service's guard is then the only kill switch.
- With local network access on, devices of the local network can reach the PC and the PC can reach them (DNS excepted: name lookups outside the tunnel stay blocked). Leave it off on networks you do not trust.
- There is no blocking at boot before the service starts (no "lockdown mode" yet).
- The binaries are not code-signed yet.
