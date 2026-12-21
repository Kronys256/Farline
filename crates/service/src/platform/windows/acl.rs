//! Security descriptors from SDDL strings, and protected directories.

use std::path::Path;

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SetFileSecurityW,
};
use windows::core::PCWSTR;

use super::wide;

/// Owner Administrators; full control for SYSTEM and Administrators only;
/// inherited by files and subfolders; parent permissions are not inherited.
///
/// The owner is the Administrators group rather than SYSTEM: an elevated
/// administrator (the installer) may only assign itself or a group it belongs
/// to as owner, unless it enables `SeRestorePrivilege`.
pub const SYSTEM_ONLY_DIR_SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Logs and state: SYSTEM and Administrators can write, users can read
/// (diagnostics without elevation; no secret is ever written there).
pub const READABLE_DIR_SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FR;;;BU)";

/// Named pipe of the manager:
/// - SYSTEM and Administrators: full control;
/// - interactive users (IU): read/write data and attributes, but not
///   `FILE_CREATE_PIPE_INSTANCE` (0x4), so a user process cannot create a
///   competing instance of the pipe; no `WRITE_DAC` / `WRITE_OWNER`.
///   0x0012019B = SYNCHRONIZE | `READ_CONTROL` | `FILE_WRITE_ATTRIBUTES` |
///   `FILE_READ_ATTRIBUTES` | `FILE_WRITE_EA` | `FILE_READ_EA` | `FILE_WRITE_DATA` |
///   `FILE_READ_DATA`.
///
/// - owner rights (OW): full control for the creator of the pipe, so that it can
///   create further instances. The creator is the manager (SYSTEM); a process
///   that created the pipe before it would own it anyway, which the manager
///   detects (`first_pipe_instance`) and clients detect (server PID check).
///
/// Network logons and services other than SYSTEM get no access; remote
/// clients are also rejected by the pipe flags.
pub const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;0x0012019B;;;IU)";

/// A self-relative security descriptor allocated by Windows, freed on drop.
pub struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

// The descriptor is immutable once built and only read by Windows.
unsafe impl Send for SecurityDescriptor {}
unsafe impl Sync for SecurityDescriptor {}

impl std::fmt::Debug for SecurityDescriptor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecurityDescriptor")
    }
}

impl SecurityDescriptor {
    pub fn from_sddl(sddl: &str) -> windows::core::Result<Self> {
        let w = wide(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `w` is a NUL-terminated UTF-16 string that outlives the call;
        // `sd` receives a LocalAlloc'd buffer freed in `Drop`.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(w.as_ptr()),
                SDDL_REVISION_1,
                &raw mut sd,
                None,
            )?;
        }
        Ok(Self(sd))
    }

    pub fn as_ptr(&self) -> PSECURITY_DESCRIPTOR {
        self.0
    }

    /// `SECURITY_ATTRIBUTES` pointing at this descriptor. Valid as long as
    /// `self` lives.
    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// Creates `path` if needed and applies `sddl` to it (replacing any existing
/// DACL, without inheriting from the parent).
pub fn ensure_dir_with_sddl(path: &Path, sddl: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    let sd = SecurityDescriptor::from_sddl(sddl).map_err(std::io::Error::other)?;
    let w = wide(path);
    let set = |info| {
        // SAFETY: valid NUL-terminated path and descriptor for the duration of the call.
        let ok = unsafe { SetFileSecurityW(PCWSTR(w.as_ptr()), info, sd.as_ptr()) };
        if ok.as_bool() {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    };
    let dacl = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    match set(OWNER_SECURITY_INFORMATION | dacl) {
        // The caller may not assign that owner: the access list alone is what
        // protects the directory, so apply it anyway.
        Err(e) if e.raw_os_error() == Some(ERROR_INVALID_OWNER) => {
            tracing::warn!(path = %path.display(), "cannot set the directory owner: applying the access list only");
            set(dacl)
        }
        other => other,
    }
}

/// `ERROR_INVALID_OWNER`.
const ERROR_INVALID_OWNER: i32 = 1307;
