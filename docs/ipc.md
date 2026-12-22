# IPC between the UI and the manager service

The UI runs as the signed-in user and never with administrator rights. Every
privileged operation goes through the **Farline manager**, a Windows service
running as LocalSystem, over a local named pipe.

The protocol is small on purpose: it is easy to audit, and the service accepts
only structured, validated requests: never a configuration file, a path or a
script.

## Transport

| | |
|---|---|
| Pipe (Windows) | `\\.\pipe\farline-manager` |
| Socket (Linux) | `/run/farline/manager.sock` |
| Server | `farline-service.exe /manager`, service `FarlineManager` |
| Pipe flags | `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS`, byte mode |
| Security descriptor | `D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;0x0012019B;;;IU)` |

The access rules:

- **SYSTEM and Administrators** get full control.
- **The owner** (OW) gets full control so that the manager can create further pipe instances.
- **Interactive users** (IU) can read and write, but cannot create pipe instances (`FILE_CREATE_PIPE_INSTANCE`) or change permissions.
- **Network logons and other services** get no access.

### Authenticating the server

A process could try to create `\\.\pipe\farline-manager` before the manager does
(for example while the service restarts) and receive the private key sent with
`connect`. Two checks prevent that:

1. The manager creates the pipe with `FILE_FLAG_FIRST_PIPE_INSTANCE`. If the name is already taken, it refuses to start and logs an error. It never serves behind a squatter.
2. Before sending anything, the client compares two process IDs:
   - the pipe server's, from `GetNamedPipeServerProcessId`;
   - the running `FarlineManager` service's, from `QueryServiceStatusEx`.

   If they differ, the client stops. The connection is opened with `SECURITY_IDENTIFICATION`, so the server cannot impersonate the user either.

## Framing

Each message is a frame: a little-endian `u32` length, then that many bytes of
UTF-8 JSON. Frames are 1 to 65,536 bytes. Anything else (empty, too large,
truncated or invalid JSON) closes the connection after an `invalidRequest`
error. Read buffers are zeroized because `connect` frames carry a private key.

## Conversation

1. The client sends `hello`. The service answers `helloAck`, or a `protocolMismatch` error if the versions differ.
2. The client sends requests, each with an `id` it chooses. Responses come back in order with the same `id`.
3. After `subscribe`, the service also pushes `event` messages on the same connection: the current state right away, then each state change and, once a second while connected, traffic statistics. Requests can still be sent; events may arrive between a request and its response.
4. Either side may close the pipe at any time. Closing it does not disconnect the VPN.

### Client messages

```jsonc
{"type": "hello", "protocol": 1, "client": "farline-ui 1.1.0"}

{"type": "request", "id": 7, "request": {
  "command": "connect",
  "serverId": 1009800,
  "endpoint": "187.13.199.173",
  "peerPublicKey": "fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ=",
  "privateKey": "<44 base64 characters>",
  "options": {"killSwitch": true, "dns": {"kind": "nord"}, "allowLan": false}
}}
// dns can also be {"kind": "custom", "servers": ["9.9.9.9"]}: 1 or 2 public IPv4 addresses
// allowLan (optional, false by default): private, link-local and multicast
// addresses stay reachable outside the tunnel, DNS excepted

{"type": "request", "id": 8, "request": {"command": "disconnect"}}
{"type": "request", "id": 9, "request": {"command": "status"}}
{"type": "request", "id": 10, "request": {"command": "subscribe"}}
```

Unknown fields are rejected everywhere. In particular, `connect` has no field
for a port, a configuration or a file path.

### Service messages

```jsonc
{"type": "helloAck", "protocol": 1, "serviceVersion": "1.1.0"}

{"type": "response", "id": 7, "result": {"ok": {"kind": "accepted"}}}
{"type": "response", "id": 9, "result": {"ok": {"kind": "status", "value": { /* StatusReport */ }}}}
{"type": "response", "id": 10, "result": {"ok": {"kind": "subscribed"}}}
{"type": "response", "id": 7, "result": {"error": {"code": "conflictOfficialApp", "message": "..."}}}

{"type": "event", "event": {"kind": "state", "value": {
  "state": "connected",
  "server": {"id": 1009800, "hostname": "fr1282.nordvpn.com", "endpoint": "187.13.199.173"},
  "sinceUnixMs": 1766300000000,
  "trafficBlocked": true,
  "conflict": null,
  "error": null
}}}
{"type": "event", "event": {"kind": "stats", "value": {
  "rxBytes": 1048576, "txBytes": 65536,
  "lastHandshakeUnixMs": 1766300042000, "atUnixMs": 1766300050000
}}}
```

`state` is one of `disconnected`, `connecting`, `connected`, `reconnecting`,
`disconnecting` or `error`.

`trafficBlocked` says whether the kill switch currently blocks traffic outside
the tunnel. It can stay true in `error`, after a tunnel failure with the kill
switch on, until the user disconnects or connects again.

`conflict` reports the official NordVPN app getting in the way. Farline never
touches that app; the UI tells the user what to do:

- `"officialAppConnected"`: the route to the Internet goes through one of its adapters. The user disconnects it.
- `"tunnelAddressInUse"`: another adapter holds 10.5.0.2, the address every NordLynx client must use. In practice this is the official app's NordLynx adapter, which stays up while the app runs, even disconnected. Windows refuses the address on a second adapter, so the user has to quit the app.

### Error codes

| Code | Meaning |
|---|---|
| `protocolMismatch` | Client and service versions differ |
| `invalidRequest` | Malformed frame or message, or `hello` missing |
| `endpointNotPublic` | The endpoint is not a public unicast IPv4 address |
| `invalidDns` | Custom DNS is not 1 or 2 public IPv4 addresses |
| `serverUnknown` | The NordVPN API does not know `serverId` |
| `serverMismatch` | The endpoint or public key differs from what the API says for `serverId` |
| `serverOffline` | The server is not online |
| `apiUnreachable` | The service could not reach the NordVPN API to verify the server |
| `conflictOfficialApp` | The official NordVPN app is connected |
| `handshakeTimeout` | No WireGuard handshake within 15 s |
| `tunnelFailed` | The tunnel service could not be started, or kept failing |
| `busy`, `internal` | Reserved, not sent by protocol version 1 |

A `connect` received while another one is in progress replaces it: the most
recent request wins.

## What the service does with `connect`

1. **Validation** (synchronous, before `accepted`):
   - the keys must be valid 32-byte Curve25519 keys and not all zeros;
   - the endpoint must be a public unicast IPv4 address;
   - custom DNS servers must be 1 or 2 public IPv4 addresses;
   - the official app must not be connected.
2. **Verification**: the service asks the NordVPN API for `serverId` over HTTPS. The server's `station` must equal `endpoint`, its `wireguard_udp` public key must equal `peerPublicKey`, and it must be online. A local process can therefore steer the tunnel only to a genuine NordVPN server, never to an arbitrary endpoint.
3. **Configuration**: the service writes the WireGuard configuration itself:
   - address `10.5.0.2/16` (as in Nord Account's own WireGuard configuration), port 51820, keepalive 25;
   - routes `0.0.0.0/0, ::/0` with the kill switch, or `0.0.0.0/1, 128.0.0.0/1, ::/1, 8000::/1` without it;
   - the file is encrypted with DPAPI as SYSTEM into `%ProgramData%\Farline\tunnels\farline0.conf.dpapi`, a directory only SYSTEM and Administrators can open.
4. **Tunnel**: the service creates and starts `WireGuardTunnel$farline0` (`farline-service.exe /service <conf>`, hosted by `tunnel.dll`).
5. **Handshake**: the state becomes `connected` only once WireGuard reports a handshake newer than the start of the attempt.

The private key exists in the service's memory only for the time of step 3. It
is never logged: the `Debug` output of secrets is redacted.

## Firewall guard

WireGuard's kill switch lives in a dynamic WFP session of the tunnel process:
its rules disappear the moment that process stops or crashes. The manager
therefore keeps its own dynamic WFP session.

| Mode | When | Allows |
|---|---|---|
| `blockAll` | While connecting and after a tunnel crash, with the kill switch | Loopback, DHCP, the service executable, UDP 51820 to the chosen server |
| `tunnel` | While connected with the kill switch | Same as `blockAll`, plus all traffic through the `farline0` adapter |
| `blockIpv6` | While connected without the kill switch | Everything except IPv6 outside loopback (NordLynx has no IPv6) |
| off | Disconnected | Everything |

Being dynamic, the session vanishes if the manager itself stops. The SCM then
restarts the manager within seconds, and it restores the guard from
`%ProgramData%\Farline\state.json`. A persistent, boot-time block is planned for
a later version.

## On Linux

The protocol is the same, over a Unix socket. The daemon runs as root, started
by systemd, which creates `/run/farline` for it: owned by root and writable by
root only, so nobody else can put a socket there. Any local user may connect
(mode 0666), like any interactive user on Windows.

Before sending anything, a client checks that the directory belongs to root and
that nobody else can write to it, that the socket is a socket owned by root,
and that the process serving it runs as root (`SO_PEERCRED`).
