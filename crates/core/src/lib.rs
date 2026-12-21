//! Platform-independent core of the client: NordVPN API client, domain models,
//! server catalog and WireGuard configuration generation.
//!
//! Nothing in this crate depends on Windows, so it can be reused as is by a
//! future Linux service.

pub mod api;
pub mod catalog;
pub mod conf;
pub mod key;
pub mod model;
pub mod secret;

pub use api::{AccessToken, ApiClient, ApiError, RecommendFilter};
pub use key::{PrivateKey, WgKey};
pub use secret::Secret;
