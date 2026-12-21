//! Named pipe client of the manager (Windows).
//!
//! Before sending anything, the client checks that the process serving the
//! pipe is the manager service as registered in the service control
//! manager. A process that managed to create the pipe first could otherwise
//! receive the private key sent with `connect`.

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;

use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_STATUS_PROCESS,
};
use windows::core::{HSTRING, PCWSTR};

use crate::{
    ClientMessage, Event, FrameError, IpcError, MANAGER_SERVICE, PIPE_NAME, PROTOCOL_VERSION,
    Request, Response, ServerMessage, read_frame, write_frame,
};

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_BUSY: i32 = 231;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("the {} service is not running", app_brand::NAME)]
    ServiceNotRunning,
    #[error(
        "the pipe is not served by the {} service (pid {server_pid}, expected {expected:?})",
        app_brand::NAME
    )]
    UntrustedServer {
        server_pid: u32,
        expected: Option<u32>,
    },
    #[error("protocol version mismatch: service speaks {0}, client {PROTOCOL_VERSION}")]
    ProtocolMismatch(u32),
    #[error("the service closed the connection")]
    Closed,
    #[error("unexpected message from the service")]
    Unexpected,
    #[error("service error {code:?}: {message}", code = .0.code, message = .0.message)]
    Service(IpcError),
    #[error(transparent)]
    Frame(#[from] FrameError),
    #[error("pipe: {0}")]
    Io(#[from] std::io::Error),
}

/// How the server end of the pipe is authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerCheck {
    /// The server must be the running manager service. Always use this
    /// outside development.
    Service,
    /// No check. Only for a manager started by hand in a console
    /// (`<service exe> console`) during development.
    Unverified,
}

#[derive(Debug)]
pub struct ManagerClient {
    reader: ReadHalf<NamedPipeClient>,
    writer: WriteHalf<NamedPipeClient>,
    next_id: u64,
    pending_events: VecDeque<Event>,
    pub service_version: String,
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

async fn open_pipe(name: &str) -> Result<NamedPipeClient, ClientError> {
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

impl ManagerClient {
    /// Opens the pipe, authenticates the server and exchanges `Hello`.
    pub async fn connect(client_name: &str, check: ServerCheck) -> Result<Self, ClientError> {
        Self::connect_at(PIPE_NAME, client_name, check).await
    }

    /// [`ManagerClient::connect`] on another pipe name (tests).
    pub async fn connect_at(
        pipe_name: &str,
        client_name: &str,
        check: ServerCheck,
    ) -> Result<Self, ClientError> {
        let pipe = open_pipe(pipe_name).await?;
        if check == ServerCheck::Service {
            let server = server_pid(&pipe)?;
            let expected = service_pid(MANAGER_SERVICE);
            if expected != Some(server) {
                return Err(ClientError::UntrustedServer {
                    server_pid: server,
                    expected,
                });
            }
        }
        let (reader, writer) = tokio::io::split(pipe);
        let mut client = Self {
            reader,
            writer,
            next_id: 1,
            pending_events: VecDeque::new(),
            service_version: String::new(),
        };
        write_frame(
            &mut client.writer,
            &ClientMessage::Hello {
                protocol: PROTOCOL_VERSION,
                client: client_name.to_owned(),
            },
        )
        .await?;
        match client.read().await? {
            ServerMessage::HelloAck {
                protocol,
                service_version,
            } => {
                if protocol != PROTOCOL_VERSION {
                    return Err(ClientError::ProtocolMismatch(protocol));
                }
                client.service_version = service_version;
                Ok(client)
            }
            ServerMessage::Response { result: Err(e), .. } => Err(ClientError::Service(e)),
            _ => Err(ClientError::Unexpected),
        }
    }

    async fn read(&mut self) -> Result<ServerMessage, ClientError> {
        read_frame(&mut self.reader)
            .await?
            .ok_or(ClientError::Closed)
    }

    /// Sends a request and waits for its response. Events received meanwhile
    /// are kept for [`ManagerClient::next_event`].
    pub async fn request(&mut self, request: Request) -> Result<Response, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(&mut self.writer, &ClientMessage::Request { id, request }).await?;
        loop {
            match self.read().await? {
                ServerMessage::Response { id: rid, result } if rid == id => {
                    return result.map_err(ClientError::Service);
                }
                ServerMessage::Event { event } => self.pending_events.push_back(event),
                _ => return Err(ClientError::Unexpected),
            }
        }
    }

    /// Next event of a subscription.
    pub async fn next_event(&mut self) -> Result<Event, ClientError> {
        if let Some(e) = self.pending_events.pop_front() {
            return Ok(e);
        }
        match self.read().await? {
            ServerMessage::Event { event } => Ok(event),
            _ => Err(ClientError::Unexpected),
        }
    }
}
