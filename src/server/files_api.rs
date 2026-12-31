//! REST endpoints for browsing files, their versions, and file locks.
//!
//! The router has checked that the caller may read the repository, and for
//! [`developer_routes`] that they may write to it.

use std::io::ErrorKind;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::{GitGitError, Result};
use crate::identity::Principal;
use crate::lfs::{FileLock, LfsStore, Usage};
use crate::project::files;
use crate::project::git::Git;
use crate::server::api::{api_error, normalize_repo_name, resolve_repo};
use crate::server::http::AppState;
use crate::server::lfs::{lock_file, receive, unlock_file, Refused};

const DEFAULT_VERSIONS: usize = 50;

pub(crate) fn reader_routes() -> Router<AppState> {
    Router::new()
        .route("/repos/:name/tree", get(tree))
        .route("/repos/:name/file", get(file))
        .route("/repos/:name/versions", get(versions))
        .route("/repos/:name/media", get(media))
        .route("/repos/:name/lfs", get(overview))
}

pub(crate) fn developer_routes() -> Router<AppState> {
    Router::new()
        .route("/repos/:name/locks", post(lock))
        .route("/repos/:name/locks/:id", delete(unlock))
        .route("/repos/:name/uploads", post(upload))
}

/// Keep the request's body as a large file, for a commit to name.
async fn upload(State(state): State<AppState>, Path(name): Path<String>, body: Body) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    if let Err(resp) = resolve_repo(&state.config, &name) {
        return resp;
    }
    let store = &state.projects.store;
    let settings = match store.settings(&name) {
        Ok(s) if s.lfs.enabled => s.lfs,
        Ok(_) => {
            return api_error(GitGitError::Conflict(
                "Git LFS is turned off for this repository".into(),
            ));
        }
        Err(e) => return api_error(e),
    };
    let to = match store.lfs(&name).and_then(|lfs| lfs.upload_any()) {
        Ok(to) => to,
        Err(e) => return api_error(e),
    };
    let refuse = |status: StatusCode, code: &str, error: String| {
        (status, Json(json!({ "error": error, "code": code }))).into_response()
    };
    match receive(to, body, &settings).await {
        Ok(pointer) => (StatusCode::CREATED, Json(pointer)).into_response(),
        Err(Refused::TooLarge) => {
            let m = format!("larger than {} MB", settings.max_file_size_mb);
            refuse(StatusCode::PAYLOAD_TOO_LARGE, "too_large", m)
        }
        Err(Refused::Incomplete) => {
            api_error(GitGitError::InvalidRequest("the file is incomplete".into()))
        }
        Err(Refused::Failed(GitGitError::Io(e))) if e.kind() == ErrorKind::StorageFull => {
            tracing::error!(error = %e, "no room for a large file");
            let m = "the server's disk is full".to_string();
            refuse(StatusCode::INSUFFICIENT_STORAGE, "disk_full", m)
        }
        Err(Refused::Failed(e)) => api_error(e),
    }
}

/// Open the repository off the async threads: this reads files and starts
/// processes. It takes no lock, so reading never waits for a merge.
async fn on_files<T, F>(state: AppState, name: String, f: F) -> Response
where
    T: Serialize + Send + 'static,
    F: FnOnce(&AppState, &str, &Git, &LfsStore) -> Result<T> + Send + 'static,
{
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let path = match resolve_repo(&state.config, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let done = tokio::task::spawn_blocking(move || {
        let lfs = state.projects.store.lfs(&name)?;
        f(&state, &name, &Git::open(&path)?, &lfs)
    })
    .await
    .unwrap_or_else(|e| Err(GitGitError::Http(format!("files task: {e}"))));
    match done {
        Ok(body) => Json(body).into_response(),
        Err(e) => api_error(e),
    }
}

#[derive(Deserialize)]
struct At {
    /// A branch, a tag or a commit id; empty is the default branch.
    #[serde(default, rename = "ref")]
    reference: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    skip: usize,
    limit: Option<usize>,
}

async fn tree(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(at): Query<At>,
) -> Response {
    on_files(state, name, move |_, _, git, lfs| {
        files::list(git, lfs, &at.reference, &at.path)
    })
    .await
}

async fn file(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(at): Query<At>,
) -> Response {
    on_files(state, name, move |_, _, git, lfs| {
        files::view(git, lfs, &at.reference, &at.path)
    })
    .await
}

async fn versions(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(at): Query<At>,
) -> Response {
    on_files(state, name, move |_, _, git, lfs| {
        let limit = at.limit.unwrap_or(DEFAULT_VERSIONS);
        files::versions(git, lfs, &at.reference, &at.path, at.skip, limit)
    })
    .await
}

/// An address under `/api` where the files of one commit can be read for a
/// while without signing in: see [`crate::server::media`].
async fn media(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(at): Query<At>,
    headers: HeaderMap,
) -> Response {
    let Some(credential) = headers.get(header::AUTHORIZATION).cloned() else {
        return api_error(GitGitError::Unauthenticated);
    };
    on_files(state, name, move |state, name, git, _| {
        let commit = files::commit_of(git, &at.reference)?
            .ok_or_else(|| GitGitError::NotFound("a commit".into()))?;
        let ticket = state.tickets.issue(name, &commit, &credential);
        Ok(json!({ "base": format!("/media/{ticket}/"), "commit": commit }))
    })
    .await
}

#[derive(Serialize)]
struct Overview {
    enabled: bool,
    max_file_size_mb: u64,
    #[serde(flatten)]
    usage: Usage,
    locks: Vec<FileLock>,
}

async fn overview(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    on_files(state, name, |state, name, _, lfs| {
        let settings = state.projects.store.settings(name)?.lfs;
        Ok(Overview {
            enabled: settings.enabled,
            max_file_size_mb: settings.max_file_size_mb,
            usage: lfs.usage()?,
            locks: lfs.locks()?,
        })
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewLock {
    path: String,
}

async fn lock(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Path<String>,
    Json(body): Json<NewLock>,
) -> Response {
    on_files(state, name, move |state, name, _, _| {
        if !state.projects.store.settings(name)?.lfs.enabled {
            return Err(GitGitError::Conflict(
                "Git LFS is turned off for this repository".into(),
            ));
        }
        lock_file(state, &who, name, &body.path)?.map_err(|held| {
            GitGitError::Conflict(format!("`{}` is locked by `{}`", held.path, held.owner))
        })
    })
    .await
}

#[derive(Deserialize)]
struct UnlockQuery {
    #[serde(default)]
    force: bool,
}

async fn unlock(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, id)): Path<(String, String)>,
    Query(q): Query<UnlockQuery>,
) -> Response {
    let done = on_files(state, name, move |state, name, _, _| {
        unlock_file(state, &who, name, &id, q.force)
    })
    .await;
    if done.status().is_success() {
        return StatusCode::NO_CONTENT.into_response();
    }
    done
}
