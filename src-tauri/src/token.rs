//! The NordVPN access token and, if the user chose to stay signed in, their
//! WireGuard key, kept in the user's own credential store: the Windows Credential Manager (generic credentials of that user's session), or on Linux
//! the desktop keyring through the Secret Service API (GNOME Keyring,
//! `KWallet`). They never go to disk in clear text, to the logs or back to the
//! web view.

use app_core::{AccessToken, PrivateKey, WgKey};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum TokenStoreError {
    #[error("the credential store failed: {0}")]
    Os(String),
    #[error("the stored token is not usable")]
    Corrupt,
}

#[derive(Debug, Clone, Copy)]
enum Item {
    Token,
    Key,
}

impl Item {
    /// Name of the generic credential, for example `farline/nord-access-token`.
    /// The uninstaller (`windows/hooks.nsh`) erases the same names.
    fn target(self) -> String {
        let name = match self {
            Self::Token => "nord-access-token",
            Self::Key => "wireguard-key",
        };
        format!("{}/{name}", app_brand::ID)
    }

    /// What a keyring browser shows.
    #[cfg_attr(windows, allow(dead_code))]
    fn label(self) -> String {
        let what = match self {
            Self::Token => "NordVPN access token",
            Self::Key => "WireGuard key",
        };
        format!("{} — {what}", app_brand::NAME)
    }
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

    pub fn write(target: &str, _label: &str, secret: &[u8]) -> Result<(), TokenStoreError> {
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

#[cfg(target_os = "linux")]
mod imp {
    //! Secret Service through `oo7`, whose API is async only. Each call runs
    //! on a thread of its own with a small runtime: callers may themselves be
    //! on a runtime thread, where blocking on another future would panic.
    use zeroize::Zeroizing;

    use super::TokenStoreError;

    fn os(e: &oo7::Error) -> TokenStoreError {
        TokenStoreError::Os(e.to_string())
    }

    fn run<T: Send>(
        f: impl AsyncFnOnce(oo7::Keyring) -> Result<T, TokenStoreError> + Send,
    ) -> Result<T, TokenStoreError> {
        std::thread::scope(|s| {
            s.spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| TokenStoreError::Os(e.to_string()))?;
                rt.block_on(async {
                    let keyring = oo7::Keyring::new().await.map_err(|e| os(&e))?;
                    f(keyring).await
                })
            })
            .join()
            .unwrap_or_else(|_| Err(TokenStoreError::Os("keyring thread panicked".into())))
        })
    }

    fn attributes(target: &str) -> [(&'static str, &str); 2] {
        [("application", app_brand::ID), ("target", target)]
    }

    pub fn write(target: &str, label: &str, secret: &[u8]) -> Result<(), TokenStoreError> {
        let secret = Zeroizing::new(secret.to_vec());
        run(async |keyring| {
            keyring
                .create_item(label, &attributes(target), secret.to_vec(), true)
                .await
                .map_err(|e| os(&e))
        })
    }

    pub fn read(target: &str) -> Result<Option<Zeroizing<Vec<u8>>>, TokenStoreError> {
        run(async |keyring| {
            let items = keyring
                .search_items(&attributes(target))
                .await
                .map_err(|e| os(&e))?;
            let Some(item) = items.first() else {
                return Ok(None);
            };
            let secret = item.secret().await.map_err(|e| os(&e))?;
            Ok(Some(Zeroizing::new(secret.as_bytes().to_vec())))
        })
    }

    pub fn delete(target: &str) -> Result<(), TokenStoreError> {
        run(async |keyring| {
            keyring
                .delete(&attributes(target))
                .await
                .map_err(|e| os(&e))
        })
    }
}

fn write(item: Item, secret: &[u8]) -> Result<(), TokenStoreError> {
    imp::write(&item.target(), &item.label(), secret)
}

fn read(item: Item) -> Result<Option<Zeroizing<String>>, TokenStoreError> {
    let Some(bytes) = imp::read(&item.target())? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| TokenStoreError::Corrupt)?;
    Ok(Some(Zeroizing::new(text.to_owned())))
}

pub fn store(token: &AccessToken) -> Result<(), TokenStoreError> {
    write(Item::Token, token.expose().as_bytes())
}

pub fn load() -> Result<Option<AccessToken>, TokenStoreError> {
    let Some(text) = read(Item::Token)? else {
        return Ok(None);
    };
    AccessToken::parse(&text)
        .map(Some)
        .map_err(|_| TokenStoreError::Corrupt)
}

pub fn exists() -> bool {
    matches!(imp::read(&Item::Token.target()), Ok(Some(_)))
}

pub fn store_key(key: &PrivateKey) -> Result<(), TokenStoreError> {
    let text = Zeroizing::new(key.expose().to_base64());
    write(Item::Key, text.as_bytes())
}

pub fn load_key() -> Result<Option<PrivateKey>, TokenStoreError> {
    let Some(text) = read(Item::Key)? else {
        return Ok(None);
    };
    WgKey::from_base64(&text)
        .map(|k| Some(PrivateKey::new(k)))
        .map_err(|_| TokenStoreError::Corrupt)
}

pub fn key_exists() -> bool {
    matches!(imp::read(&Item::Key.target()), Ok(Some(_)))
}

pub fn delete_key() -> Result<(), TokenStoreError> {
    imp::delete(&Item::Key.target())
}

/// Erases both, even if one of them fails.
pub fn delete_all() -> Result<(), TokenStoreError> {
    let key = delete_key();
    imp::delete(&Item::Token.target())?;
    key
}
