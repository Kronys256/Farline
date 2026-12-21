//! Errors as the web view receives them: a stable code it translates into a
//! sentence, and an English detail for the developer. Never a secret.

use app_core::ApiError;
use app_ipc::client::ClientError;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    /// One of `ErrorCode` in `ui/src/backend/types.ts`.
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl From<ApiError> for AppError {
    fn from(e: ApiError) -> Self {
        let code = match e {
            ApiError::Unauthorized => "tokenRejected",
            ApiError::Format { .. } => "internal",
            _ => "apiUnreachable",
        };
        Self::new(code, e.to_string())
    }
}

impl From<ClientError> for AppError {
    fn from(e: ClientError) -> Self {
        match &e {
            ClientError::ServiceNotRunning => Self::new("serviceNotRunning", e.to_string()),
            ClientError::UntrustedServer { .. } => Self::new("untrustedService", e.to_string()),
            ClientError::ProtocolMismatch(_) => Self::new("protocolMismatch", e.to_string()),
            ClientError::Service(ipc) => {
                // ErrorCode serializes to the same camelCase names the UI knows.
                let code = serde_json::to_value(ipc.code)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_else(|| "internal".into());
                Self {
                    code,
                    message: ipc.message.clone(),
                }
            }
            _ => Self::new("internal", e.to_string()),
        }
    }
}

impl From<crate::token::TokenStoreError> for AppError {
    fn from(e: crate::token::TokenStoreError) -> Self {
        Self::new("internal", e.to_string())
    }
}

impl From<crate::store::SettingsError> for AppError {
    fn from(e: crate::store::SettingsError) -> Self {
        let code = if matches!(e, crate::store::SettingsError::Dns(_)) {
            "invalidDns"
        } else {
            "invalidRequest"
        };
        Self::new(code, e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::new("internal", e.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        Self::new("internal", e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;
    use app_ipc::{ErrorCode, IpcError};

    #[test]
    fn service_codes_keep_their_names() {
        let e: AppError =
            ClientError::Service(IpcError::new(ErrorCode::HandshakeTimeout, "x")).into();
        assert_eq!(e.code, "handshakeTimeout");
        let e: AppError = ClientError::ServiceNotRunning.into();
        assert_eq!(e.code, "serviceNotRunning");
        let e: AppError = ApiError::Unauthorized.into();
        assert_eq!(e.code, "tokenRejected");
    }
}
