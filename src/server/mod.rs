//! HTTP server for the `gitgit` MVP.

pub mod access;
pub mod api;
pub mod auth;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod commit_tests;
mod console;
mod files_api;
pub mod http;
mod identity_api;
mod lfs;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod lfs_tests;
pub mod media;
mod project_api;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod project_tests;
mod push;
pub mod smart;
pub mod subprocess;
pub mod vault;
pub mod vault_versioned;

pub use http::{build_router, AppState, ProtocolMode, RECEIVE_PACK_ENV, UPLOAD_PACK_ENV};
