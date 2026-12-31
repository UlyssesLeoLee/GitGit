//! REST endpoints for C1 and C2: a repository's rules, its branches and
//! its merge requests (ADR-0032).
//!
//! The router has checked that the caller may read the repository. What
//! else they may do is decided by [`crate::project::service`].

use std::path::PathBuf;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::{GitGitError, Result};
use crate::identity::Principal;
use crate::project::commit::{NewCommit, Restore};
use crate::project::mr::State as MrState;
use crate::project::service::{
    Changes, MergeOptions, NewMergeRequest, NewThread, Project, Projects, Resolution, Review,
    SuggestionRef,
};
use crate::server::api::{api_error, normalize_repo_name, resolve_repo};
use crate::server::http::AppState;

/// A commit with its content in the request; more than this is uploaded.
const MAX_COMMIT_BYTES: usize = 32 * 1024 * 1024;

/// Routes behind the reporter layer.
pub(crate) fn reader_routes() -> Router<AppState> {
    const MR: &str = "/repos/:name/merge_requests/:iid";
    let at = |rest: &str| format!("{MR}{rest}");
    Router::new()
        .route("/repos/:name/settings", get(get_settings))
        .route("/repos/:name/branches", get(branches).delete(delete_branch))
        .route("/repos/:name/merge_requests", get(list_mrs).post(create_mr))
        .route(MR, get(get_mr).patch(update_mr))
        .route(&at("/commits"), get(commits))
        .route(&at("/diff"), get(diff))
        .route(&at("/threads"), post(comment))
        .route(&at("/threads/:thread"), put(resolve_thread).post(reply))
        .route(
            &at("/threads/:thread/notes/:note"),
            put(edit_note).delete(delete_note),
        )
        .route(&at("/suggestions"), post(apply_suggestions))
        .route(&at("/approval"), put(approve).delete(unapprove))
        .route(&at("/review"), post(review))
        .route(&at("/rebase"), post(rebase))
        .route(&at("/conflicts"), get(conflicts).post(resolve_conflicts))
        .route(&at("/merge"), post(merge))
}

/// Routes behind the maintainer layer.
pub(crate) fn maintainer_routes() -> Router<AppState> {
    Router::new().route("/repos/:name/settings/:section", put(put_settings))
}

/// Routes behind the developer layer (ADR-0035).
pub(crate) fn developer_routes() -> Router<AppState> {
    Router::new()
        .route("/repos/:name/commits", post(commit_files))
        .route("/repos/:name/restore", post(restore))
        .layer(DefaultBodyLimit::max(MAX_COMMIT_BYTES))
}

/// Run something on the repository, off the async threads: it takes a file
/// lock and starts processes.
async fn on_project<T, F>(
    state: AppState,
    who: Principal,
    name: String,
    status: StatusCode,
    f: F,
) -> Response
where
    T: Serialize + Send + 'static,
    F: FnOnce(&Project<'_>) -> Result<T> + Send + 'static,
{
    in_project(state, name, status, move |projects, name, path| {
        projects.open(&who, name, path).and_then(|p| f(&p))
    })
    .await
}

async fn in_project<T, F>(state: AppState, name: String, status: StatusCode, f: F) -> Response
where
    T: Serialize + Send + 'static,
    F: FnOnce(&Projects, &str, PathBuf) -> Result<T> + Send + 'static,
{
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let path = match resolve_repo(&state.config, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let done = tokio::task::spawn_blocking(move || f(&state.projects, &name, path))
        .await
        .unwrap_or_else(|e| Err(GitGitError::Http(format!("project task: {e}"))));
    match done {
        Ok(body) => (status, Json(body)).into_response(),
        Err(e) => {
            if !matches!(
                e,
                GitGitError::Forbidden(_)
                    | GitGitError::InvalidRequest(_)
                    | GitGitError::NotFound(_)
                    | GitGitError::Conflict(_)
            ) {
                tracing::error!(error = %e, "a project request failed");
            }
            api_error(e)
        }
    }
}

type Repo = Path<String>;
type Mr = Path<(String, u64)>;

// ─── Files ────────────────────────────────────────────────────────────────

async fn commit_files(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Repo,
    Json(body): Json<NewCommit>,
) -> Response {
    in_project(state, name, StatusCode::OK, move |projects, name, path| {
        let (project, _pushing) = projects.open_to_commit(&who, name, path)?;
        project.commit_files(body)
    })
    .await
}

async fn restore(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Repo,
    Json(body): Json<Restore>,
) -> Response {
    in_project(state, name, StatusCode::OK, move |projects, name, path| {
        let (project, _pushing) = projects.open_to_commit(&who, name, path)?;
        project.restore(body)
    })
    .await
}

// ─── Rules ────────────────────────────────────────────────────────────────

async fn get_settings(State(state): State<AppState>, Path(name): Repo) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    match state.projects.store.settings(&name) {
        Ok(s) => Json(s).into_response(),
        Err(e) => api_error(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutSettings {
    /// The `revision` the caller read.
    revision: u64,
    value: serde_json::Value,
}

/// Replace one section: `protected_branches`, `protected_tags`,
/// `push_rules`, `merge_requests` or `lfs`.
async fn put_settings(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, section)): Path<(String, String)>,
    Json(body): Json<PutSettings>,
) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    if let Err(resp) = resolve_repo(&state.config, &name) {
        return resp;
    }
    fn read<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Result<T> {
        serde_json::from_value(v).map_err(|e| GitGitError::InvalidRequest(e.to_string()))
    }
    let what = section.clone();
    let result = state.projects.store.update_settings(
        &state.identity,
        who.name(),
        &name,
        Some(body.revision),
        &what,
        |s| {
            match section.as_str() {
                "protected_branches" => s.protected_branches = read(body.value)?,
                "protected_tags" => s.protected_tags = read(body.value)?,
                "push_rules" => s.push_rules = read(body.value)?,
                "merge_requests" => s.merge_requests = read(body.value)?,
                "lfs" => s.lfs = read(body.value)?,
                other => {
                    return Err(GitGitError::NotFound(format!("settings section `{other}`")));
                }
            }
            Ok(())
        },
    );
    match result {
        Ok(s) => Json(s).into_response(),
        Err(e) => api_error(e),
    }
}

async fn branches(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Repo,
) -> Response {
    on_project(state, who, name, StatusCode::OK, |p| p.branches()).await
}

#[derive(Deserialize)]
struct BranchQuery {
    branch: String,
}

async fn delete_branch(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Repo,
    Query(q): Query<BranchQuery>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.delete_branch(&q.branch)
    })
    .await
}

// ─── Merge requests ───────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ListQuery {
    state: Option<MrState>,
}

async fn list_mrs(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Repo,
    Query(q): Query<ListQuery>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.list(q.state)).await
}

async fn create_mr(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Repo,
    Json(body): Json<NewMergeRequest>,
) -> Response {
    on_project(state, who, name, StatusCode::CREATED, |p| p.create(body)).await
}

async fn get_mr(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.view(iid)).await
}

async fn update_mr(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(body): Json<Changes>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.update(iid, body)
    })
    .await
}

async fn commits(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.commits(iid)).await
}

#[derive(Deserialize)]
struct DiffQuery {
    /// An index into the merge request's `versions`.
    version: Option<usize>,
}

async fn diff(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Query(q): Query<DiffQuery>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.diff(iid, q.version)
    })
    .await
}

async fn comment(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(body): Json<NewThread>,
) -> Response {
    on_project(state, who, name, StatusCode::CREATED, move |p| {
        p.comment(iid, body)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BodyOnly {
    body: String,
}

async fn reply(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid, thread)): Path<(String, u64, u64)>,
    Json(b): Json<BodyOnly>,
) -> Response {
    on_project(state, who, name, StatusCode::CREATED, move |p| {
        p.reply(iid, thread, b.body)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveBody {
    resolved: bool,
}

async fn resolve_thread(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid, thread)): Path<(String, u64, u64)>,
    Json(b): Json<ResolveBody>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.resolve_thread(iid, thread, b.resolved)
    })
    .await
}

async fn edit_note(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid, thread, note)): Path<(String, u64, u64, u64)>,
    Json(b): Json<BodyOnly>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.edit_note(iid, thread, note, b.body)
    })
    .await
}

async fn delete_note(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid, thread, note)): Path<(String, u64, u64, u64)>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.delete_note(iid, thread, note)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyBody {
    suggestions: Vec<SuggestionRef>,
    message: Option<String>,
}

async fn apply_suggestions(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(b): Json<ApplyBody>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.apply_suggestions(iid, &b.suggestions, b.message)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveBody {
    /// The commit that was reviewed.
    head_sha: String,
}

async fn approve(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(b): Json<ApproveBody>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.approve(iid, Some(&b.head_sha))
    })
    .await
}

async fn unapprove(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.unapprove(iid)).await
}

async fn review(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(b): Json<Review>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.review(iid, b)).await
}

async fn rebase(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.rebase(iid)).await
}

async fn conflicts(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.conflicts(iid)).await
}

async fn resolve_conflicts(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(b): Json<Resolution>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| {
        p.resolve_conflicts(iid, b)
    })
    .await
}

async fn merge(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, iid)): Mr,
    Json(b): Json<MergeOptions>,
) -> Response {
    on_project(state, who, name, StatusCode::OK, move |p| p.merge(iid, b)).await
}
