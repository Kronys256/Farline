//! Windows backend.

pub mod acl;
pub mod backend;
pub mod conflict;
pub mod dpapi;
pub mod install;
pub mod paths;
pub mod pipe;
pub mod scm;
pub mod service_main;
pub mod tunnel_dll;
pub mod wfp;
pub mod wgnt;

/// Converts a string to a NUL-terminated UTF-16 buffer.
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}
