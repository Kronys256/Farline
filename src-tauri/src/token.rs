//! The NordVPN access token, kept in the Windows Credential Manager of the
//! current user (a generic credential, readable only by that user's session).
//! It never goes to disk in clear text, to the logs or to the web view.

use app_core::AccessToken;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum TokenStoreError {
    #[error("the credential store failed: {0}")]
    Os(String),
    #[error("the stored token is not usable")]
    Corrupt,
}

/// Name of the generic credential, for example `farline/nord-access-token`.
fn target() -> String {
    format!("{}/nord-access-token", app_brand::ID)
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
    use windows::Win32::Security::Credentials::{
        CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
        CredFree, CredReadW, CredWriteW,
    };
    use windows::core::{HSTRING, PWSTR};
    use zeroize::Zeroizing;

    use super::TokenStoreError;

    fn os(e: &windows::core::Error) -> TokenStoreError {
        TokenStoreError::Os(e.message())
    }

    pub fn write(target: &str, secret: &[u8]) -> Result<(), TokenStoreError> {
        let mut name: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
        let mut user: Vec<u16> = "token".encode_utf16().chain(Some(0)).collect();
        let mut blob = Zeroizing::new(secret.to_vec());
        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: u32::try_from(blob.len()).map_err(|_| TokenStoreError::Corrupt)?,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(user.as_mut_ptr()),
        };
        // SAFETY: every pointer in `cred` points into buffers that outlive the call.
        unsafe { CredWriteW(&raw const cred, 0) }.map_err(|e| os(&e))
    }

    pub fn read(target: &str) -> Result<Option<Zeroizing<Vec<u8>>>, TokenStoreError> {
        let name = HSTRING::from(target);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `cred` receives a buffer allocated by the system, freed below.
        match unsafe { CredReadW(&name, CRED_TYPE_GENERIC, None, &raw mut cred) } {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
            Err(e) => return Err(os(&e)),
        }
        // SAFETY: on success `cred` is a valid CREDENTIALW whose blob holds
        // `CredentialBlobSize` bytes; it is copied, wiped and freed once.
        unsafe {
            let c = &*cred;
            let len = c.CredentialBlobSize as usize;
            let bytes = if len == 0 || c.CredentialBlob.is_null() {
                Zeroizing::new(Vec::new())
            } else {
                let src = std::slice::from_raw_parts_mut(c.CredentialBlob, len);
                let copy = Zeroizing::new(src.to_vec());
                src.fill(0);
                copy
            };
            CredFree(cred.cast());
            Ok(Some(bytes))
        }
    }

    pub fn delete(target: &str) -> Result<(), TokenStoreError> {
        let name = HSTRING::from(target);
        // SAFETY: plain call with a valid, NUL-terminated name.
        match unsafe { CredDeleteW(&name, CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
            Err(e) => Err(os(&e)),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    //! Linux and macOS stores come with v2.
    use zeroize::Zeroizing;

    use super::TokenStoreError;

    pub fn write(_: &str, _: &[u8]) -> Result<(), TokenStoreError> {
        Err(TokenStoreError::Os(
            "no credential store on this platform yet".into(),
        ))
    }
    pub fn read(_: &str) -> Result<Option<Zeroizing<Vec<u8>>>, TokenStoreError> {
        Ok(None)
    }
    pub fn delete(_: &str) -> Result<(), TokenStoreError> {
        Ok(())
    }
}

pub fn store(token: &AccessToken) -> Result<(), TokenStoreError> {
    imp::write(&target(), token.expose().as_bytes())
}

pub fn load() -> Result<Option<AccessToken>, TokenStoreError> {
    let Some(bytes) = imp::read(&target())? else {
        return Ok(None);
    };
    let text =
        Zeroizing::new(String::from_utf8(bytes.to_vec()).map_err(|_| TokenStoreError::Corrupt)?);
    AccessToken::parse(&text)
        .map(Some)
        .map_err(|_| TokenStoreError::Corrupt)
}

pub fn exists() -> bool {
    matches!(imp::read(&target()), Ok(Some(_)))
}

pub fn delete() -> Result<(), TokenStoreError> {
    imp::delete(&target())
}
