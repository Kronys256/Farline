//! Privileged service: manager and WireGuard tunnel host.
//!
//! - [`manager`]: platform-independent connection state machine;
//! - [`session`]: one IPC client connection;
//! - [`backend`]: traits for the operating system and the NordVPN API;
//! - `platform::windows`: service control manager, `tunnel.dll`,
//!   `wireguard.dll`, WFP firewall guard, DPAPI and the named pipe.

pub mod backend;
pub mod manager;
pub mod session;

#[cfg(windows)]
pub mod platform;
