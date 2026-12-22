//! Client of the manager: the protocol (hello, requests, events) over a
//! platform transport, whose server is authenticated before anything is sent
//! (the private key travels with `connect`).
//!
//! - Windows ([`windows`]): the manager's named pipe; the server must be the
//!   process of the manager service, as the service control manager knows it.
//! - Linux ([`unix`]): the manager's Unix socket in a root-only directory; the
//!   server must run as root.

use std::collections::VecDeque;

use tokio::io::{ReadHalf, WriteHalf};

use crate::{
    ClientMessage, Event, FrameError, IpcError, PROTOCOL_VERSION, Request, Response, ServerMessage,
    read_frame, write_frame,
};

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

#[cfg(unix)]
use unix as transport;
#[cfg(windows)]
use windows as transport;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("the {} service is not running", app_brand::NAME)]
    ServiceNotRunning,
    #[error(
        "the manager endpoint is not served by the {} service: {reason}",
        app_brand::NAME
    )]
    UntrustedServer { reason: String },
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
    #[error("connection to the service: {0}")]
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
    reader: ReadHalf<transport::Stream>,
    writer: WriteHalf<transport::Stream>,
    next_id: u64,
    pending_events: VecDeque<Event>,
    pub service_version: String,
}

impl ManagerClient {
    /// Connects to the manager, authenticates it and exchanges `Hello`.
    pub async fn connect(client_name: &str, check: ServerCheck) -> Result<Self, ClientError> {
        Self::connect_at(transport::default_address(), client_name, check).await
    }

    /// [`ManagerClient::connect`] at another address: pipe name or socket path (tests).
    pub async fn connect_at(
        address: &str,
        client_name: &str,
        check: ServerCheck,
    ) -> Result<Self, ClientError> {
        let stream = transport::open(address).await?;
        if check == ServerCheck::Service {
            transport::verify(&stream)?;
        }
        let (reader, writer) = tokio::io::split(stream);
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
