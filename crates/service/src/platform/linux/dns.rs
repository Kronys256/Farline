//! Name resolution while connected.
//!
//! With systemd-resolved, the tunnel's DNS servers are attached to its
//! interface and take every name (`~.`); they vanish with the interface.
//! Without it, `/etc/resolv.conf` is replaced, and put back afterwards. Some
//! network managers rewrite that file on their own (a renewed lease):
//! [`keep`] notices and takes it over again.

use std::fmt::Write as _;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::paths::{self, INTERFACE};
use super::{run, write_private};
use crate::backend::BackendError;

const RESOLV_CONF: &str = "/etc/resolv.conf";
const RESOLVED_DIR: &str = "/run/systemd/resolve";
/// The upstream servers known to systemd-resolved, one list for all links.
const RESOLVED_UPSTREAM: &str = "/run/systemd/resolve/resolv.conf";
const RESOLVED_STUB: &str = "127.0.0.53";

/// `/etc/resolv.conf` before the tunnel, and the servers that replace it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Backup {
    /// Where it pointed, if it was a symbolic link.
    link: Option<PathBuf>,
    content: Option<String>,
    servers: Vec<IpAddr>,
}

fn header() -> String {
    format!(
        "# Written by {} while connected; the previous file comes back afterwards.\n",
        app_brand::NAME
    )
}

fn ours(servers: &[IpAddr]) -> String {
    let mut text = header();
    for s in servers {
        let _ = writeln!(text, "nameserver {s}");
    }
    text
}

/// Whether names go through systemd-resolved, given `/etc/resolv.conf`.
fn through_resolved(target: Option<&Path>, content: &str) -> bool {
    target.is_some_and(|t| t.starts_with(RESOLVED_DIR))
        || content.lines().any(|l| {
            l.strip_prefix("nameserver")
                .is_some_and(|s| s.trim() == RESOLVED_STUB)
        })
}

fn uses_resolved() -> bool {
    let target = std::fs::canonicalize(RESOLV_CONF).ok();
    let content = std::fs::read_to_string(RESOLV_CONF).unwrap_or_default();
    through_resolved(target.as_deref(), &content)
}

pub fn apply(servers: &[IpAddr]) -> Result<(), BackendError> {
    if uses_resolved() {
        let list: Vec<String> = servers.iter().map(ToString::to_string).collect();
        let mut args = vec!["dns", INTERFACE];
        args.extend(list.iter().map(String::as_str));
        run("resolvectl", &args, None)?;
        run("resolvectl", &["domain", INTERFACE, "~."], None)?;
        run("resolvectl", &["default-route", INTERFACE, "yes"], None)?;
        // Answers learnt outside the tunnel.
        let _ = run("resolvectl", &["flush-caches"], None);
        return Ok(());
    }
    take_over(servers).map_err(|e| BackendError::new(format!("{RESOLV_CONF}: {e}")))
}

fn take_over(servers: &[IpAddr]) -> std::io::Result<()> {
    let path = Path::new(RESOLV_CONF);
    let backup = Backup {
        link: std::fs::read_link(path).ok(),
        content: std::fs::read_to_string(path).ok(),
        servers: servers.to_vec(),
    };
    let json = serde_json::to_vec(&backup).map_err(std::io::Error::other)?;
    write_private(&paths::resolv_backup_path(), &json)?;
    replace(path, &ours(servers))
}

/// Replaces the file (or the link) itself, never what a link points to.
fn replace(path: &Path, content: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let tmp = path.with_extension(format!("conf.{}", app_brand::ID));
    std::fs::write(&tmp, content)?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644))?;
    std::fs::rename(&tmp, path)
}

fn load_backup() -> Option<Backup> {
    let bytes = std::fs::read(paths::resolv_backup_path()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Puts `/etc/resolv.conf` back, if it was replaced. With systemd-resolved
/// there is nothing to undo.
pub fn restore() {
    let Some(backup) = load_backup() else { return };
    let path = Path::new(RESOLV_CONF);
    // Someone else has written it since: theirs is newer than our backup.
    let current = std::fs::read_to_string(path).unwrap_or_default();
    let result = if current.starts_with(&header()) {
        put_back(path, &backup)
    } else {
        Ok(())
    };
    match result {
        Ok(()) => {
            let _ = std::fs::remove_file(paths::resolv_backup_path());
        }
        Err(e) => tracing::warn!(error = %e, "could not restore {RESOLV_CONF}"),
    }
}

fn put_back(path: &Path, backup: &Backup) -> std::io::Result<()> {
    if let Some(target) = &backup.link {
        let tmp = path.with_extension(format!("conf.{}", app_brand::ID));
        let _ = std::fs::remove_file(&tmp);
        std::os::unix::fs::symlink(target, &tmp)?;
        std::fs::rename(&tmp, path)
    } else if let Some(content) = &backup.content {
        replace(path, content)
    } else {
        std::fs::remove_file(path)
    }
}

/// Called regularly while the tunnel runs: takes `/etc/resolv.conf` over again
/// if it was rewritten.
pub fn keep() {
    let Some(backup) = load_backup() else { return };
    let current = std::fs::read_to_string(RESOLV_CONF).unwrap_or_default();
    if current.starts_with(&header()) {
        return;
    }
    tracing::info!("{RESOLV_CONF} was rewritten: taking it over again");
    if let Err(e) = take_over(&backup.servers) {
        tracing::warn!(error = %e, "could not take {RESOLV_CONF} over again");
    }
}

/// Resolves `host` with the upstream DNS servers directly, without a local
/// stub: only this process gets through the firewall guard.
pub async fn resolve_upstream(host: &str) -> Result<Vec<IpAddr>, BackendError> {
    let file = if uses_resolved() {
        RESOLVED_UPSTREAM
    } else {
        RESOLV_CONF
    };
    let failed = |e: String| BackendError::new(format!("{host} through {file}: {e}"));
    let text = tokio::fs::read(file)
        .await
        .map_err(|e| failed(e.to_string()))?;
    let (config, options) = hickory_resolver::system_conf::parse_resolv_conf(text)
        .map_err(|e| failed(e.to_string()))?;
    let mut builder = hickory_resolver::Resolver::builder_with_config(
        config,
        hickory_resolver::net::runtime::TokioRuntimeProvider::default(),
    );
    *builder.options_mut() = options;
    let resolver = builder.build().map_err(|e| failed(e.to_string()))?;
    let answer = tokio::time::timeout(
        Duration::from_secs(5),
        resolver.lookup_ip(format!("{host}.")),
    )
    .await
    .map_err(|_| failed("no answer within 5 s".into()))?
    .map_err(|e| failed(e.to_string()))?;
    // IPv6 is blocked while connected.
    let ips: Vec<IpAddr> = answer.iter().filter(IpAddr::is_ipv4).collect();
    if ips.is_empty() {
        return Err(failed("no IPv4 address".into()));
    }
    Ok(ips)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_systemd_resolved() {
        let stub = Path::new("/run/systemd/resolve/stub-resolv.conf");
        assert!(through_resolved(Some(stub), ""));
        assert!(through_resolved(
            None,
            "# x\nnameserver 127.0.0.53\noptions edns0\n"
        ));
        assert!(!through_resolved(
            Some(Path::new("/etc/resolv.conf")),
            "nameserver 192.168.1.1\n"
        ));
    }

    #[test]
    fn replaces_a_link_and_puts_it_back() {
        let dir =
            std::env::temp_dir().join(format!("{}-dns-{}", app_brand::ID, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (target, path) = (dir.join("managed"), dir.join("resolv.conf"));
        std::fs::write(&target, "nameserver 192.168.1.1\n").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        let backup = Backup {
            link: std::fs::read_link(&path).ok(),
            content: std::fs::read_to_string(&path).ok(),
            servers: vec![],
        };
        replace(&path, &ours(&["9.9.9.9".parse().unwrap()])).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .ends_with("nameserver 9.9.9.9\n")
        );
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "nameserver 192.168.1.1\n"
        );
        put_back(&path, &backup).unwrap();
        assert_eq!(std::fs::read_link(&path).unwrap(), target);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
