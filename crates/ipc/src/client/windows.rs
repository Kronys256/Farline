//! Named pipe transport (Windows). The server is authenticated by its process
//! id: it must be the manager service as the service control manager knows it.

#![allow(unsafe_code)]

use std::os::windows::io::AsRawHandle;
use std::time::Duration;

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_STATUS_PROCESS,
};
use windows::core::{HSTRING, PCWSTR};

use super::ClientError;
use crate::{MANAGER_SERVICE, PIPE_NAME};

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

pub type Stream = NamedPipeClient;

/// Where the manager listens.
pub fn default_address() -> &'static str {
    PIPE_NAME
}

/// Process id of a running service, from the service control manager.
pub fn service_pid(name: &str) -> Option<u32> {
    struct Handle(SC_HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: handle opened below.
            let _ = unsafe { CloseServiceHandle(self.0) };
        }
    }
    let name = HSTRING::from(name);
    // SAFETY: plain SCM calls; handles are closed by `Handle`; the buffer is
    // exactly one SERVICE_STATUS_PROCESS.
    unsafe {
        let scm = Handle(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).ok()?);
        let svc = Handle(OpenServiceW(scm.0, &name, SERVICE_QUERY_STATUS).ok()?);
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0u32;
        let buf = std::slice::from_raw_parts_mut(
            (&raw mut status).cast::<u8>(),
            std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
        );
        QueryServiceStatusEx(svc.0, SC_STATUS_PROCESS_INFO, Some(buf), &raw mut needed).ok()?;
        (status.dwCurrentState == SERVICE_RUNNING && status.dwProcessId != 0)
            .then_some(status.dwProcessId)
    }
}

fn server_pid(pipe: &NamedPipeClient) -> std::io::Result<u32> {
    let mut pid = 0u32;
    // SAFETY: the handle is owned by `pipe` and valid for the call.
    unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &raw mut pid) }
        .map_err(std::io::Error::other)?;
    Ok(pid)
}

pub async fn open(name: &str) -> Result<NamedPipeClient, ClientError> {
    for _ in 0..50 {
        match ClientOptions::new().open(name) {
            Ok(p) => return Ok(p),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => {
                return Err(ClientError::ServiceNotRunning);
            }
            Err(e) => return Err(e.into()),
        }
    }
    Err(ClientError::Io(std::io::Error::other(
        "the pipe stayed busy",
    )))
}

/// Checks that the pipe is served by the running manager service.
pub fn verify(pipe: &Stream) -> Result<(), ClientError> {
    let server = server_pid(pipe)?;
    let expected = service_pid(MANAGER_SERVICE);
    if expected == Some(server) {
        Ok(())
    } else {
        Err(ClientError::UntrustedServer {
            reason: format!("pid {server}, expected {expected:?}"),
        })
    }
}
