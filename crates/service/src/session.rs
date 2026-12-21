//! One client connection on the IPC channel (named pipe on Windows).
//!
//! After `Hello`, requests and their responses flow in order. Once the client
//! sends `Subscribe`, state and statistics events are interleaved with the
//! responses on the same connection.

use farline_ipc::{
    ClientMessage, ErrorCode, Event, FrameError, IpcError, PROTOCOL_VERSION, Request, Response,
    ServerMessage, read_frame, write_frame,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::backend::{ServerDirectory, TunnelBackend};
use crate::manager::Manager;

type Incoming = Result<Option<ClientMessage>, FrameError>;

/// Serves one client until it disconnects or breaks the protocol.
pub async fn serve<S, B, D>(stream: S, manager: Manager<B, D>) -> Result<(), FrameError>
where
    S: AsyncRead + AsyncWrite + Send + 'static,
    B: TunnelBackend,
    D: ServerDirectory,
{
    let (mut reader, mut writer) = tokio::io::split(stream);

    // Handshake.
    match read_frame::<_, ClientMessage>(&mut reader).await {
        Ok(Some(ClientMessage::Hello { protocol, client })) if protocol == PROTOCOL_VERSION => {
            info!(%client, "client connected");
            write_frame(
                &mut writer,
                &ServerMessage::HelloAck {
                    protocol: PROTOCOL_VERSION,
                    service_version: env!("CARGO_PKG_VERSION").into(),
                },
            )
            .await?;
        }
        Ok(Some(ClientMessage::Hello { protocol, .. })) => {
            warn!(protocol, "protocol mismatch");
            return reply_error(
                &mut writer,
                0,
                ErrorCode::ProtocolMismatch,
                "unsupported protocol version",
            )
            .await;
        }
        Ok(Some(ClientMessage::Request { id, .. })) => {
            return reply_error(
                &mut writer,
                id,
                ErrorCode::InvalidRequest,
                "hello expected first",
            )
            .await;
        }
        Ok(None) => return Ok(()),
        Err(e) => {
            warn!(error = %e, "invalid first frame");
            return reply_error(&mut writer, 0, ErrorCode::InvalidRequest, &e.to_string()).await;
        }
    }

    // `read_frame` is not cancellation safe (a frame could be cut in half by
    // `select!`), so frames are read by a dedicated task.
    let (tx, mut incoming) = mpsc::channel::<Incoming>(4);
    let reader_task = tokio::spawn(async move {
        loop {
            let frame = read_frame::<_, ClientMessage>(&mut reader).await;
            let last = !matches!(frame, Ok(Some(_)));
            if tx.send(frame).await.is_err() || last {
                break;
            }
        }
    });

    let mut events: Option<broadcast::Receiver<Event>> = None;
    let result = loop {
        tokio::select! {
            frame = incoming.recv() => {
                let message = match frame {
                    None | Some(Ok(None)) => break Ok(()),
                    Some(Ok(Some(m))) => m,
                    Some(Err(FrameError::Io(e))) => break Err(FrameError::Io(e)),
                    Some(Err(e)) => {
                        warn!(error = %e, "invalid frame");
                        break reply_error(&mut writer, 0, ErrorCode::InvalidRequest, &e.to_string()).await;
                    }
                };
                let ClientMessage::Request { id, request } = message else {
                    break reply_error(&mut writer, 0, ErrorCode::InvalidRequest, "unexpected hello").await;
                };
                if let Err(e) = handle(&mut writer, &manager, &mut events, id, request).await {
                    break Err(e);
                }
            }
            event = next_event(&mut events) => match event {
                Ok(event) => {
                    if let Err(e) = write_frame(&mut writer, &ServerMessage::Event { event }).await {
                        break Err(e);
                    }
                }
                Err(RecvError::Lagged(n)) => {
                    debug!(n, "subscriber lagged: resending state");
                    let event = Event::State(manager.status());
                    if let Err(e) = write_frame(&mut writer, &ServerMessage::Event { event }).await {
                        break Err(e);
                    }
                }
                Err(RecvError::Closed) => break Ok(()),
            },
        }
    };
    reader_task.abort();
    result
}

async fn handle<W, B, D>(
    writer: &mut W,
    manager: &Manager<B, D>,
    events: &mut Option<broadcast::Receiver<Event>>,
    id: u64,
    request: Request,
) -> Result<(), FrameError>
where
    W: AsyncWrite + Unpin,
    B: TunnelBackend,
    D: ServerDirectory,
{
    let result = match request {
        Request::Connect(req) => {
            debug!(server_id = req.server_id, "connect requested");
            manager.connect(req).await.map(|()| Response::Accepted)
        }
        Request::Disconnect => {
            manager.disconnect().await;
            Ok(Response::Accepted)
        }
        Request::Status => Ok(Response::Status(manager.status_with_conflict().await)),
        Request::Subscribe => {
            let first = events.is_none();
            if first {
                *events = Some(manager.subscribe());
            }
            write_frame(
                writer,
                &ServerMessage::Response {
                    id,
                    result: Ok(Response::Subscribed),
                },
            )
            .await?;
            if first {
                let event = Event::State(manager.status());
                write_frame(writer, &ServerMessage::Event { event }).await?;
            }
            return Ok(());
        }
    };
    write_frame(writer, &ServerMessage::Response { id, result }).await
}

/// Next event of the subscription, or never when not subscribed.
async fn next_event(events: &mut Option<broadcast::Receiver<Event>>) -> Result<Event, RecvError> {
    match events {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn reply_error<W: AsyncWrite + Unpin>(
    writer: &mut W,
    id: u64,
    code: ErrorCode,
    message: &str,
) -> Result<(), FrameError> {
    write_frame(
        writer,
        &ServerMessage::Response {
            id,
            result: Err(IpcError::new(code, message)),
        },
    )
    .await
}
