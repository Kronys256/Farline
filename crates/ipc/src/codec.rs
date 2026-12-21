//! Length-prefixed JSON framing.

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroize;

/// Largest accepted frame. Real messages are well under 4 KiB.
pub const MAX_FRAME_LEN: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("I/O error on the IPC channel")]
    Io(#[from] std::io::Error),
    #[error("frame of {0} bytes exceeds the {MAX_FRAME_LEN} byte limit")]
    TooLarge(usize),
    #[error("empty frame")]
    Empty,
    /// The message does not match the protocol. The detail never quotes the
    /// payload, which may contain a private key.
    #[error("malformed message: {0}")]
    Malformed(String),
}

/// Writes one frame. The serialized buffer is wiped afterwards: it may hold a
/// private key.
pub async fn write_frame<W, T>(writer: &mut W, message: &T) -> Result<(), FrameError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let mut payload =
        serde_json::to_vec(message).map_err(|e| FrameError::Malformed(category(&e)))?;
    let result = async {
        if payload.len() > MAX_FRAME_LEN {
            return Err(FrameError::TooLarge(payload.len()));
        }
        let len = u32::try_from(payload.len()).map_err(|_| FrameError::TooLarge(payload.len()))?;
        writer.write_all(&len.to_le_bytes()).await?;
        writer.write_all(&payload).await?;
        writer.flush().await?;
        Ok(())
    }
    .await;
    payload.zeroize();
    result
}

/// Reads one frame. Returns `Ok(None)` on a clean end of stream before a frame
/// starts.
pub async fn read_frame<R, T>(reader: &mut R) -> Result<Option<T>, FrameError>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 {
        return Err(FrameError::Empty);
    }
    if len > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge(len));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await?;
    let parsed = serde_json::from_slice(&payload).map_err(|e| FrameError::Malformed(category(&e)));
    payload.zeroize();
    parsed.map(Some)
}

/// Describes a serde error without its message, which can quote input data.
fn category(e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    let kind = match e.classify() {
        Category::Io => "i/o",
        Category::Syntax => "invalid JSON",
        Category::Data => "unexpected structure or value",
        Category::Eof => "truncated JSON",
    };
    format!("{kind} at line {} column {}", e.line(), e.column())
}
