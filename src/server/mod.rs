//! HTTP server for the `gitgit` MVP.

pub mod access;
pub mod api;
pub mod auth;
pub mod http;
mod identity_api;
pub mod smart;
pub mod subprocess;
pub mod vault;
pub mod vault_versioned;

pub use http::{build_router, AppState, ProtocolMode, RECEIVE_PACK_ENV, UPLOAD_PACK_ENV};
