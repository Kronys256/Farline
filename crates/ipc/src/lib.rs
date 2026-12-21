//! Local IPC between the unprivileged UI (or dev CLI) and the privileged
//! Farline manager service.
//!
//! The protocol is deliberately small (see `docs/ipc.md`):
//! - a frame is a little-endian `u32` length followed by UTF-8 JSON, at most
//!   [`MAX_FRAME_LEN`] bytes;
//! - the client starts with [`ClientMessage::Hello`];
//! - requests are `connect`, `disconnect`, `status` and `subscribe`;
//! - `connect` carries keys and an endpoint, never a raw configuration or a file
//!   path. Unknown fields are rejected.
//!
//! Messages and framing are transport agnostic. On Windows, [`client`] opens the
//! manager's named pipe; a Unix socket can be used on Linux later.

#[cfg(windows)]
pub mod client;
pub mod codec;
pub mod messages;

pub use codec::{FrameError, MAX_FRAME_LEN, read_frame, write_frame};
pub use messages::*;

/// Bumped on any incompatible change of [`messages`].
pub const PROTOCOL_VERSION: u32 = 1;

/// Name of the manager's named pipe on Windows.
pub const PIPE_NAME: &str = r"\\.\pipe\farline-manager";

/// Name of the manager service. Clients check that the pipe is served by it.
pub const MANAGER_SERVICE: &str = "FarlineManager";
