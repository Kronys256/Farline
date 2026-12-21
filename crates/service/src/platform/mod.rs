//! Operating system backends. Only Windows for now; a Linux backend will
//! implement the same [`crate::backend::TunnelBackend`] trait.

pub mod windows;
