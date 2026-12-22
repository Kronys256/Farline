//! Privileged service: manager and WireGuard tunnel host.
//!
//! - [`manager`]: platform-independent connection state machine;
//! - [`session`]: one IPC client connection;
//! - [`backend`]: traits for the operating system and the NordVPN API;
//! - `platform::windows`: service control manager, `tunnel.dll`,
//!   `wireguard.dll`, WFP firewall guard, DPAPI and the named pipe;
//! - `platform::linux`: kernel WireGuard, policy routing, nftables guard, DNS
//!   and the Unix socket, in one systemd daemon.

pub mod backend;
pub mod manager;
pub mod session;

#[cfg(any(windows, target_os = "linux"))]
pub mod platform;
