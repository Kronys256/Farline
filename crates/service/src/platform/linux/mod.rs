//! Linux backend. WireGuard runs in the kernel, so one daemon does it all:
//!
//! - [`tunnel`]: the interface and its policy routing, through `ip` and `wg`;
//! - [`nft`]: the firewall guard, one nftables table replaced atomically;
//! - [`dns`]: systemd-resolved, or `/etc/resolv.conf` without it;
//! - [`socket`]: the IPC socket;
//! - [`daemon`]: entry points.
//!
//! The system's own tools are used rather than raw netlink: they are small,
//! audited, present on every distribution, and secrets reach them on standard
//! input only, never as arguments.

pub mod backend;
pub mod conflict;
pub mod daemon;
pub mod dns;
pub mod nft;
pub mod paths;
pub mod socket;
pub mod tunnel;

use std::io::Write as _;
use std::process::{Command, Stdio};

use zeroize::Zeroizing;

use crate::backend::BackendError;

/// Runs a system tool and returns its output, wiped once dropped. `input` goes
/// to its standard input. Errors carry the tool's message, never the input.
fn run(
    program: &str,
    args: &[&str],
    input: Option<&str>,
) -> Result<Zeroizing<String>, BackendError> {
    let failed = |what: String| BackendError::new(format!("{program} {}: {what}", args.join(" ")));
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        // A tool that stops early reports why on its error output.
        let _ = stdin.write_all(text.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| failed(e.to_string()))?;
    let stdout = Zeroizing::new(String::from_utf8_lossy(&output.stdout).into_owned());
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

/// Writes a file readable by root only, through a temporary file.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt as _;

    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}
