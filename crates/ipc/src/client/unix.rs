//! Unix socket transport (Linux). The manager's socket lives in a directory
//! that systemd creates for it (`RuntimeDirectory=`), owned by root and
//! writable by root only, so no other user can put a socket there. Before
//! anything is sent, the client checks that directory, the socket itself and
//! the credentials of the process serving it.

use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::Path;

use tokio::net::UnixStream;

use super::ClientError;

pub type Stream = UnixStream;

/// Where the manager listens.
pub fn default_address() -> &'static str {
    app_brand::LINUX_SOCKET
}

pub async fn open(path: &str) -> Result<Stream, ClientError> {
    match UnixStream::connect(path).await {
        Ok(s) => Ok(s),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            Err(ClientError::ServiceNotRunning)
        }
        Err(e) => Err(e.into()),
    }
}

fn untrusted(reason: impl Into<String>) -> ClientError {
    ClientError::UntrustedServer {
        reason: reason.into(),
    }
}

/// Owner, mode and type checks of the socket and of the directory holding it.
pub fn check_path(path: &Path) -> Result<(), ClientError> {
    let dir = path
        .parent()
        .ok_or_else(|| untrusted("the socket has no parent directory"))?;
    let dir_meta = std::fs::metadata(dir)?;
    if !dir_meta.is_dir() || dir_meta.uid() != 0 {
        return Err(untrusted(format!(
            "{} is not a directory owned by root",
            dir.display()
        )));
    }
    if dir_meta.mode() & 0o022 != 0 {
        return Err(untrusted(format!(
            "{} is writable by other users",
            dir.display()
        )));
    }
    // symlink_metadata: the socket itself, not what a link would point to.
    let sock_meta = std::fs::symlink_metadata(path)?;
    if !sock_meta.file_type().is_socket() || sock_meta.uid() != 0 {
        return Err(untrusted(format!(
            "{} is not a socket owned by root",
            path.display()
        )));
    }
    Ok(())
}

/// Checks the socket's place and that the process serving it runs as root.
pub fn verify(stream: &Stream) -> Result<(), ClientError> {
    check_path(Path::new(app_brand::LINUX_SOCKET))?;
    let cred = stream.peer_cred()?;
    if cred.uid() != 0 {
        return Err(untrusted(format!(
            "served by uid {} (pid {:?}), not root",
            cred.uid(),
            cred.pid()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_root_socket_in_a_root_only_directory_is_trusted() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir =
            std::env::temp_dir().join(format!("{}-ipc-test-{}", app_brand::ID, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = dir.join("manager.sock");
        let _ = std::fs::remove_file(&path);
        let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let as_root = std::fs::metadata(&dir).unwrap().uid() == 0;
        // Created by an ordinary user: refused. By root: trusted.
        assert_eq!(check_path(&path).is_ok(), as_root);
        // Writable by others: refused whoever owns it.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(matches!(
            check_path(&path),
            Err(ClientError::UntrustedServer { .. })
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_socket_means_the_service_is_not_running() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let r = rt.block_on(open("/nonexistent-dir/manager.sock"));
        assert!(matches!(r, Err(ClientError::ServiceNotRunning)));
    }
}
