//! DPAPI encryption of the tunnel configuration, in the exact form that
//! wireguard-windows `conf.LoadFromPath` decrypts for `*.conf.dpapi` files:
//! `CryptProtectData(data, description = tunnel name, no entropy,
//! CRYPTPROTECT_UI_FORBIDDEN)` in the context of the calling account (SYSTEM).

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
};
use windows::core::PCWSTR;

use super::wide;

pub fn encrypt(plaintext: &[u8], description: &str) -> windows::core::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plaintext.len()).map_err(|_| windows::core::Error::empty())?,
        pbData: plaintext.as_ptr().cast_mut(),
    };
    let desc = wide(description);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input and description outlive the call; the output buffer is
    // allocated by DPAPI and freed below with LocalFree.
    unsafe {
        CryptProtectData(
            &raw const input,
            PCWSTR(desc.as_ptr()),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(bytes)
    }
}
