//! WireGuard keys (Curve25519, 32 bytes, standard base64 with padding).

use std::fmt;
use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zeroize::Zeroize;

use crate::secret::Secret;

pub const KEY_LEN: usize = 32;
/// Length of a 32-byte key encoded in standard base64 with padding.
pub const KEY_B64_LEN: usize = 44;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("the key is not valid base64")]
    InvalidBase64,
    #[error("the key must be {KEY_LEN} bytes, got {0}")]
    WrongLength(usize),
    #[error("the key is all zeros")]
    AllZero,
}

/// A WireGuard key. Public keys are displayed as base64; private keys must always
/// be wrapped in [`Secret`] (see [`PrivateKey`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Zeroize)]
pub struct WgKey([u8; KEY_LEN]);

/// A WireGuard private key, redacted in logs and wiped on drop.
pub type PrivateKey = Secret<WgKey>;

impl WgKey {
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Result<Self, KeyError> {
        if bytes.iter().all(|b| *b == 0) {
            return Err(KeyError::AllZero);
        }
        Ok(Self(bytes))
    }

    /// Parses a key from standard base64. Surrounding whitespace is ignored.
    pub fn from_base64(input: &str) -> Result<Self, KeyError> {
        let trimmed = input.trim();
        if trimmed.len() != KEY_B64_LEN {
            // Decode anyway to report the decoded length when possible.
            return match STANDARD.decode(trimmed) {
                Ok(mut v) => {
                    let len = v.len();
                    v.zeroize();
                    Err(KeyError::WrongLength(len))
                }
                Err(_) => Err(KeyError::InvalidBase64),
            };
        }
        let mut decoded = STANDARD
            .decode(trimmed)
            .map_err(|_| KeyError::InvalidBase64)?;
        let result = <[u8; KEY_LEN]>::try_from(decoded.as_slice())
            .map_err(|_| KeyError::WrongLength(decoded.len()))
            .and_then(Self::from_bytes);
        decoded.zeroize();
        result
    }

    pub fn to_base64(&self) -> String {
        STANDARD.encode(self.0)
    }

    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl fmt::Debug for WgKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WgKey({})", self.to_base64())
    }
}

impl fmt::Display for WgKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_base64())
    }
}

impl FromStr for WgKey {
    type Err = KeyError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_base64(s)
    }
}

impl Serialize for WgKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_base64())
    }
}

impl<'de> Deserialize<'de> for WgKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut s = String::deserialize(deserializer)?;
        let parsed = Self::from_base64(&s);
        s.zeroize();
        // The error message never contains the input.
        parsed.map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "fBDBNyQwzgoMplxv42RcI9apIEhUNpFEZ13JPDL4WQQ=";

    #[test]
    fn roundtrip() {
        let k = WgKey::from_base64(SAMPLE).unwrap();
        assert_eq!(k.to_base64(), SAMPLE);
        assert_eq!(SAMPLE.parse::<WgKey>().unwrap(), k);
    }

    #[test]
    fn trims_whitespace() {
        assert!(WgKey::from_base64(&format!("  {SAMPLE}\n")).is_ok());
    }

    #[test]
    fn rejects_wrong_length() {
        // 31 bytes
        let short = STANDARD.encode([7u8; 31]);
        assert_eq!(WgKey::from_base64(&short), Err(KeyError::WrongLength(31)));
        let long = STANDARD.encode([7u8; 33]);
        assert_eq!(WgKey::from_base64(&long), Err(KeyError::WrongLength(33)));
    }

    #[test]
    fn rejects_garbage_and_zero() {
        assert_eq!(
            WgKey::from_base64("not a key"),
            Err(KeyError::InvalidBase64)
        );
        assert_eq!(
            WgKey::from_base64(&"!".repeat(KEY_B64_LEN)),
            Err(KeyError::InvalidBase64)
        );
        let zero = STANDARD.encode([0u8; 32]);
        assert_eq!(WgKey::from_base64(&zero), Err(KeyError::AllZero));
    }

    #[test]
    fn private_key_is_redacted() {
        let pk: PrivateKey = Secret::new(WgKey::from_base64(SAMPLE).unwrap());
        assert!(!format!("{pk:?}").contains(&SAMPLE[..10]));
    }

    #[test]
    fn serde_error_does_not_leak_input() {
        let err = serde_json::from_str::<WgKey>("\"c2VjcmV0LXZhbHVlLXRoYXQtaXMtdG9vLXNob3J0\"")
            .unwrap_err()
            .to_string();
        assert!(!err.contains("c2VjcmV0"), "{err}");
    }
}
