//! One client connection on the IPC channel (named pipe on Windows).

use krovpn_ipc::{
    ClientMessage, ErrorCode, FrameError, IpcError, PROTOCOL_VERSION, Request, Response,
    ServerMessage, read_frame, write_frame,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast::error::RecvError;
use tracing::{debug, info, warn};

use crate::backend::{ServerDirectory, TunnelBackend};
use crate::manager::Manager;

/// Serves one client until it disconnects or breaks the protocol.
pub async fn serve<S, B, D>(stream: S, manager: Manager<B, D>) -> Result<(), FrameError>
where
    S: AsyncRead + AsyncWrite + Unpin,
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

    loop {
        let message = match read_frame::<_, ClientMessage>(&mut reader).await {
            Ok(Some(m)) => m,
            Ok(None) => return Ok(()),
            Err(FrameError::Io(e)) => return Err(FrameError::Io(e)),
            Err(e) => {
                warn!(error = %e, "invalid frame");
                return reply_error(&mut writer, 0, ErrorCode::InvalidRequest, &e.to_string())
                    .await;
            }
        };
        let ClientMessage::Request { id, request } = message else {
            return reply_error(
                &mut writer,
                0,
                ErrorCode::InvalidRequest,
                "unexpected hello",
            )
            .await;
        };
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
                write_frame(
                    &mut writer,
                    &ServerMessage::Response {
                        id,
                        result: Ok(Response::Subscribed),
                    },
                )
                .await?;
                return stream_events(&mut reader, &mut writer, &manager).await;
            }
        };
        write_frame(&mut writer, &ServerMessage::Response { id, result }).await?;
    }
}

async fn stream_events<R, W, B, D>(
    reader: &mut R,
    writer: &mut W,
    manager: &Manager<B, D>,
) -> Result<(), FrameError>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    B: TunnelBackend,
    D: ServerDirectory,
{
    let mut rx = manager.subscribe();
    write_frame(
        writer,
        &ServerMessage::Event {
            event: krovpn_ipc::Event::State(manager.status()),
        },
    )
    .await?;
    loop {
        tokio::select! {
            event = rx.recv() => match event {
                Ok(event) => write_frame(writer, &ServerMessage::Event { event }).await?,
                Err(RecvError::Lagged(n)) => {
                    debug!(n, "subscriber lagged: resending state");
                    write_frame(writer, &ServerMessage::Event {
                        event: krovpn_ipc::Event::State(manager.status()),
                    }).await?;
                }
                Err(RecvError::Closed) => return Ok(()),
            },
            // A subscriber sends nothing more: any frame or EOF ends the stream.
            incoming = read_frame::<_, ClientMessage>(reader) => {
                return match incoming {
                    Ok(None) => Ok(()),
                    Ok(Some(_)) => reply_error(writer, 0, ErrorCode::InvalidRequest, "subscription is read-only").await,
                    Err(e) => Err(e),
                };
            }
        }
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
