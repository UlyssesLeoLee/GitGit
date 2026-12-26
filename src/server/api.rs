//! REST API surface for the gm-console web UI (V0.1).
//!
//! Mounted at `/api/*` alongside the existing smart-HTTP routes under
//! `/repos/*`. The two surfaces do not share any path segment, so the
//! Git protocol is unaffected.
//!
//! V0 endpoints (all return JSON unless noted):
//! - `GET    /api/health`
//! - `GET    /api/repos`
//! - `GET    /api/repos/{name}`
//! - `GET    /api/repos/{name}/refs`
//! - `GET    /api/repos/{name}/log`
//! - `GET    /api/repos/{name}/status`   (working-tree status)
//! - `GET    /api/repos/{name}/diff`     (`?target=&path=`)
//! - `GET    /api/vault/keys`
//! - `GET    /api/vault/keys/{key}`
//! - `POST   /api/vault/keys/{key}/versions`     (body: `{value, change_note?}`)
//! - `GET    /api/vault/keys/{key}/versions`
//! - `GET    /api/vault/keys/{key}/diff?base=&head=`
//! - `POST   /api/vault/keys/{key}/restore`      (body: `{target_version}`)
//! - `DELETE /api/vault/keys/{key}`
//!
//! C0 adds users, tokens, teams, members, visibility and the audit log;
//! those handlers live in `identity_api` (ADR-0031).
//!
//! Every route except `GET /api/health` requires a signed-in caller,
//! enforced as axum middleware on the sub-router
//! ([`build_api_router`]) rather than per-handler.
//!
//! ## The working-tree endpoints
//!
//! `[FACT]` `status` and `diff` read a **working tree** — a checkout with
//! an index and a working directory — while every other `/api/repos/*`
//! endpoint reads the **bare** repository under the repos directory. The
//! two are different things in different places, so the working tree is
//! located by a server-side setting ([`crate::config::Config::worktree_root`]),
//! never by a client-supplied path.
//!
//! `[FACT]` A client-supplied path would be an arbitrary-path read
//! primitive for anyone who can authenticate, and this repository is
//! strict about paths everywhere else ([`crate::repo::status::validate_rel_path`]
//! rejects `..`, backslashes and drive-letter colons). So the working
//! tree is resolved as `<worktree root>/<name>` — a direct child of a
//! directory the operator named — and the name goes through the same
//! validation the bare repositories go through.
//!
//! `[FACT]` With no working-tree root configured the endpoints answer
//! **501** with a typed error naming the setting, not 500 and not an
//! empty answer. See [`resolve_worktree_dir`].
//!
//! ## Why middleware and not per-handler
//!
//! Per-handler enforcement is how the next endpoint gets forgotten. A
//! route added to the list below without a `require_basic` call is
//! silently public, and the test that would have caught it has to be
//! written by the same person who forgot the check. A `route_layer` over
//! the protected sub-router means the default for a new route is
//! "protected", and opting out is a deliberate act.
//!
//! ## Why `/api/health` stays open
//!
//! It is the documented liveness probe. It returns a status string, the
//! crate version, the backend name, and one boolean — no repo names, no
//! paths, no key material. Requiring credentials on it would mean a
//! probe has to hold the admin password to learn whether the process is
//! alive, which is the worse failure: an unauthenticated probe that
//! reports "auth required" is indistinguishable from a dead server, so
//! it either flaps the service or gets special-cased into a second,
//! weaker endpoint. See the `api_health_stays_open_without_credentials`
//! test for the pinned behaviour.
//!
//! ## What replaced `auth_optional`
//!
//! `[FACT]` This module used to carry a function whose doc comment
//! claimed "V0 ships the parser but skips the enforcement", with a body
//! of `Ok(())`, called from nowhere, under `#[allow(dead_code)]`. There
//! was no parser. It has been deleted rather than implemented: the real
//! check lives in [`crate::server::auth`] and is applied by
//! [`require_api_auth`], so there is no second, driftable copy of the
//! rules to keep in sync.

use std::path::PathBuf;
use std::process::Stdio;

use axum::extract::{Path, Query, RawPathParams, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::config::{validate_repo_name, Config, WORKTREE_ROOT_ENV};
use crate::error::{GitGitError, Result as CoreResult};
use crate::identity::{Decision, Principal, Role, Scope};
use crate::repo;
use crate::repo::DiffTarget;
use crate::server::access;
use crate::server::http::AppState;
use crate::server::identity_api;
use crate::server::project_api;
use crate::server::vault_versioned::{VaultVersionDiff, VaultVersionSummary};

// ─── Response / request DTOs ──────────────────────────────────────────────

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
    backend: &'static str,
    vault_online: bool,
}

#[derive(Debug, Serialize)]
struct RepoSummaryDto {
    name: String,
    /// Absolute on-disk path to `<name>.git/`. Empty unless the caller is
    /// an administrator: the server's layout is nobody else's business.
    path: String,
    /// Symbolic HEAD target, e.g. `refs/heads/main`. `None` if the repo
    /// has a detached HEAD.
    head_ref: Option<String>,
    /// HEAD commit SHA (full 40 chars). `None` if the repo is empty.
    head_sha: Option<String>,
    /// Number of refs reported by `git show-ref`.
    ref_count: u64,
}

#[derive(Debug, Serialize)]
struct RepoDetailDto {
    name: String,
    path: String,
    head_ref: Option<String>,
    head_sha: Option<String>,
    ref_count: u64,
    refs: Vec<RefDto>,
    log: Vec<LogDto>,
}

#[derive(Debug, Serialize)]
struct RefDto {
    name: String,
    sha: String,
}

#[derive(Debug, Serialize)]
struct LogDto {
    sha: String,
    short_sha: String,
    subject: String,
}

/// The working-tree status of one repository.
///
/// `[FACT]` The shape is a **superset** of the desktop shell's
/// `RepoStatus` (`apps/gm-desktop/src-tauri/src/commands/repos.rs`):
/// everything the shell reports is here, plus the repository's name and
/// the working tree the answer was read from - the shell's caller
/// supplies the tree itself, so it has no need to be told which one was
/// used. A consumer that talks to both does not have to learn two
/// vocabularies for the same data.
#[derive(Debug, Serialize)]
struct RepoStatusDto {
    name: String,
    /// Absolute path of the working tree the answer was read from.
    ///
    /// `[FACT]` The server picked this directory; the client cannot see
    /// it otherwise. Naming it is what makes the answer auditable.
    worktree: String,
    branch: Option<String>,
    /// Short `HEAD` sha, when the repository has a commit.
    head: Option<String>,
    upstream: Option<String>,
    ahead: u32,
    behind: u32,
    /// `entries` is empty. A clean working tree is an answer, not an
    /// error.
    is_clean: bool,
    entries: Vec<StatusEntryDto>,
}

/// One changed path in the status list.
#[derive(Debug, Serialize)]
struct StatusEntryDto {
    path: String,
    orig_path: Option<String>,
    /// `"M"`, `"A"`, … or `null` when the column is blank.
    index_status: Option<String>,
    worktree_status: Option<String>,
    staged: bool,
    unstaged: bool,
    untracked: bool,
    /// `true` only when the caller asked for ignored entries, which this
    /// surface does not — so it is always `false` today.
    ignored: bool,
}

/// The diff text for one comparison.
///
/// `[FACT]` The shape is a **superset** of the desktop shell's
/// `RepoDiff`: the shell's caller supplies the working tree, so it has
/// no need to be told which one was read.
#[derive(Debug, Serialize)]
struct RepoDiffDto {
    name: String,
    /// `"staged"`, `"worktree"` or `"head"`.
    target: String,
    /// The repository-relative path the diff was scoped to, if any.
    path: Option<String>,
    /// Unified diff text, `--no-color`, bounded by
    /// [`repo::MAX_DIFF_BYTES`].
    text: String,
    /// True when `text` was cut at the byte cap.
    truncated: bool,
    /// True when the scoped path is untracked and the text was
    /// synthesized, because `git diff` reports nothing for such a file.
    untracked: bool,
    /// Number of `diff --git` headers in `text`.
    files: usize,
}

#[derive(Debug, Serialize)]
struct VaultKeyDto {
    key: String,
    /// Number of recorded versions. `0` if the key has never been
    /// written via the versioned surface.
    version_count: u32,
    /// `None` when the key has no recorded versions.
    current_version: Option<i32>,
    /// Byte length of the most-recent value (or `None` if the key
    /// is empty / unknown).
    byte_len: Option<u64>,
}

#[derive(Debug, Serialize)]
struct VaultKeyDetailDto {
    key: String,
    /// Current value as plaintext. **Never** log this — see the
    /// hard ban on env-var printing (8/27 JST) for the same rule.
    value: Option<String>,
    current_version: Option<i32>,
    byte_len: Option<u64>,
    bytes_sha256: Option<String>,
    created_at_unix_ms: Option<i64>,
    change_note: Option<String>,
}

#[derive(Debug, Serialize)]
struct VersionsDto {
    key: String,
    versions: Vec<VaultVersionSummary>,
}

#[derive(Debug, Serialize)]
struct SetVersionResponse {
    key: String,
    version: i32,
}

#[derive(Debug, Serialize)]
struct RestoreResponse {
    key: String,
    target_version: i32,
    new_version: i32,
}

#[derive(Debug, Deserialize)]
struct SetVersionBody {
    value: String,
    #[serde(default)]
    change_note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RestoreBody {
    target_version: i32,
}

#[derive(Debug, Deserialize)]
struct DiffQuery {
    base: i32,
    head: i32,
}

/// Query parameters of `GET /api/repos/:name/diff`.
#[derive(Debug, Deserialize)]
struct RepoDiffQuery {
    /// Which comparison to answer: `staged`, `worktree` or `head`.
    ///
    /// `[FACT]` `worktree` is the default because it is the question a
    /// status view asks by default — "what changed and is not staged
    /// yet". An unknown value is refused rather than silently treated
    /// as one of the three.
    #[serde(default)]
    target: Option<String>,
    /// Repository-relative path to scope the diff to.
    ///
    /// `[FACT]` It is validated by the library
    /// ([`repo::status::validate_rel_path`]), which rejects `..`,
    /// backslashes and drive-letter colons — a git pathspec is always
    /// `/`-separated, and a colon on Windows is a drive prefix or an
    /// ADS separator.
    path: Option<String>,
}

// ─── Error envelope ───────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
struct ApiErrorBody {
    error: String,
    /// Optional machine-readable code; handlers set this when the
    /// 4xx/5xx has a fixed-cause interpretation (e.g. `repo_not_found`).
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
}

/// Map a [`GitGitError`] into an HTTP response with a stable shape.
/// Centralized so every handler returns errors the same way; the
/// trade-off is a small allocation per error, which is acceptable for
/// an admin-style API.
pub(crate) fn api_error(err: GitGitError) -> Response {
    let (status, code): (StatusCode, Option<&'static str>) = match &err {
        GitGitError::InvalidRepoName(_) => (StatusCode::BAD_REQUEST, Some("invalid_repo_name")),
        GitGitError::InvalidReposDir(_) => (StatusCode::NOT_FOUND, Some("repos_dir_missing")),
        GitGitError::Unauthenticated => (StatusCode::UNAUTHORIZED, Some("unauthenticated")),
        GitGitError::Forbidden(_) => (StatusCode::FORBIDDEN, Some("forbidden")),
        GitGitError::Identity(_) => (StatusCode::INTERNAL_SERVER_ERROR, Some("identity_store")),
        GitGitError::InvalidRequest(_) => (StatusCode::BAD_REQUEST, Some("bad_request")),
        GitGitError::NotFound(_) => (StatusCode::NOT_FOUND, Some("not_found")),
        GitGitError::Conflict(_) => (StatusCode::CONFLICT, Some("conflict")),
        // `[FACT]` The working-tree endpoints have their own causes, and
        // each one deserves its own status: a server that was never told
        // where the checkouts live cannot serve them (501), a repository
        // with no checkout is not there (404), a path that is a bare
        // repository is the wrong kind of thing (409), and an unknown
        // diff target is a bad request (400).
        //
        // `[FACT]` 501 rather than 500 for the first one is the whole
        // point: 500 says "the server tried and failed", which sends
        // the reader looking for a fault. The server did not try; this
        // deployment does not offer the capability.
        GitGitError::WorktreeRootNotConfigured(_, _) => (
            StatusCode::NOT_IMPLEMENTED,
            Some("worktree_root_not_configured"),
        ),
        GitGitError::WorktreeNotFound { .. } => (StatusCode::NOT_FOUND, Some("worktree_not_found")),
        GitGitError::NotAWorkTree(_) => (StatusCode::CONFLICT, Some("not_a_work_tree")),
        GitGitError::InvalidDiffTarget(_) => (StatusCode::BAD_REQUEST, Some("invalid_diff_target")),
        GitGitError::InvalidDiffPath(_) => (StatusCode::BAD_REQUEST, Some("invalid_diff_path")),
        // `Http(_)` covers both "bad request payload" (e.g. empty
        // vault value) and "response build" failures. We split by
        // message content: anything mentioning "value must not" or
        // "invalid" is a 400, anything else is a 500. Keeping a
        // single error variant avoids adding new variants for what is
        // really a parser/validation distinction.
        GitGitError::Http(msg) if msg.contains("must") || msg.contains("invalid") => {
            (StatusCode::BAD_REQUEST, Some("bad_request"))
        }
        GitGitError::Http(_) => (StatusCode::INTERNAL_SERVER_ERROR, None),
        GitGitError::Vault(_) => (StatusCode::BAD_GATEWAY, Some("vault_error")),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, None),
    };
    // The store error names files on the server, and it can happen before
    // anybody is authenticated: the details go to the log only.
    let error = if let GitGitError::Identity(_) = &err {
        tracing::error!(error = %err, "identity store");
        "a settings file on the server cannot be read; see the server log".to_string()
    } else {
        format!("{err}")
    };
    let body = ApiErrorBody { error, code };
    (status, Json(body)).into_response()
}

#[allow(clippy::result_large_err)]
fn map_core<T>(r: CoreResult<T>) -> std::result::Result<T, Response> {
    r.map_err(api_error)
}

// ─── Router ───────────────────────────────────────────────────────────────

/// Sub-router for `/api/*`. Merged into [`crate::server::http::build_router`].
///
/// All routes except `/health` are wrapped in a `route_layer` running
/// [`require_api_auth`]. `/health` is mounted outside that layer on
/// purpose — see the module docs for why the liveness probe stays open.
///
/// Takes the [`AppState`] because the auth layer needs the cached
/// credential out of it, and `middleware::from_fn` hardcodes the
/// extractor state to `()` — reaching `AppState` from a `from_fn`
/// middleware requires `from_fn_with_state`.
pub fn build_api_router(state: AppState) -> Router<AppState> {
    // Each group carries the layer that decides who gets in, for the same
    // reason authentication is a layer: a route added to a group cannot
    // forget the check.
    let with_role = |routes: Router<AppState>, role: Role| {
        routes.route_layer(middleware::from_fn_with_state(
            (state.clone(), role),
            require_repo_role,
        ))
    };
    let code = Router::new()
        .route("/repos/:name", get(get_repo))
        .route("/repos/:name/refs", get(get_repo_refs))
        .route("/repos/:name/log", get(get_repo_log));
    // These read a checkout on the **server**, uncommitted changes
    // included, which is more than having read access to the repository.
    let worktree = Router::new()
        .route("/repos/:name/status", get(get_repo_status))
        .route("/repos/:name/diff", get(get_repo_diff));
    let admin = Router::new()
        .route("/vault/keys", get(list_vault_keys))
        .route(
            "/vault/keys/:key",
            get(get_vault_key).delete(delete_vault_key),
        )
        .route(
            "/vault/keys/:key/versions",
            get(get_vault_versions).post(post_vault_version),
        )
        .route("/vault/keys/:key/diff", get(get_vault_diff))
        .route("/vault/keys/:key/restore", post(post_vault_restore))
        .route_layer(middleware::from_fn(require_vault_scope))
        .merge(identity_api::admin_routes())
        .route_layer(middleware::from_fn(require_admin));

    let protected = Router::new()
        .route("/repos", get(list_repos).post(identity_api::create_repo))
        .merge(with_role(
            code.merge(project_api::reader_routes()),
            Role::Reporter,
        ))
        .merge(with_role(
            worktree
                .merge(identity_api::maintainer_routes())
                .merge(project_api::maintainer_routes()),
            Role::Maintainer,
        ))
        .merge(with_role(identity_api::owner_routes(), Role::Owner))
        .merge(identity_api::account_routes())
        .merge(admin)
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_api_auth,
        ));

    Router::new().route("/health", get(health)).merge(protected)
}

// ─── Auth enforcement ──────────────────────────────────────────────────────

/// Middleware guarding every `/api` route except `/health`.
///
/// Returns 401 with a `WWW-Authenticate` challenge and the same JSON
/// error envelope the handlers use, so a client sees one error shape on
/// this surface rather than two.
///
/// Also checks that a token may use the API at all — reading needs
/// `read_api`, anything else `api` — and hands the caller to the handlers
/// as an [`Extension`].
async fn require_api_auth(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let who = match access::authenticate(&state, request.headers()) {
        Ok(Principal::Anonymous) | Err(GitGitError::Unauthenticated) => {
            let mut resp = api_error(GitGitError::Unauthenticated);
            resp.headers_mut().insert(
                axum::http::header::WWW_AUTHENTICATE,
                axum::http::HeaderValue::from_static(r#"Basic realm="gitgit""#),
            );
            return resp;
        }
        Ok(who) => who,
        Err(e) => return api_error(e),
    };
    let needed = if request.method().is_safe() {
        Scope::ReadApi
    } else {
        Scope::Api
    };
    if !who.has_scope(needed) {
        return missing_scope(needed);
    }
    request.extensions_mut().insert(who);
    next.run(request).await
}

fn missing_scope(needed: Scope) -> Response {
    api_error(GitGitError::Forbidden(format!(
        "this token needs the `{}` scope",
        needed.as_str()
    )))
}

async fn require_admin(
    Extension(who): Extension<Principal>,
    request: Request,
    next: Next,
) -> Response {
    if !who.is_admin() {
        return api_error(GitGitError::Forbidden("administrators only".to_string()));
    }
    next.run(request).await
}

/// The vault answers a **read** with plaintext secrets, so `read_api` is
/// not enough for it.
async fn require_vault_scope(
    Extension(who): Extension<Principal>,
    request: Request,
    next: Next,
) -> Response {
    if !who.has_scope(Scope::Api) {
        return missing_scope(Scope::Api);
    }
    next.run(request).await
}

/// Check the caller's role in the repository named by `:name`.
async fn require_repo_role(
    State((state, role)): State<(AppState, Role)>,
    Extension(who): Extension<Principal>,
    params: RawPathParams,
    request: Request,
    next: Next,
) -> Response {
    let raw = params.iter().find(|(k, _)| *k == "name").map(|(_, v)| v);
    let name = match normalize_repo_name(raw.unwrap_or_default()) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    // The scope was checked by `require_api_auth`, for the method in use.
    match access::decide(&state, &who, &name, role, Scope::ReadApi) {
        Ok(Decision::Allow) => next.run(request).await,
        Ok(Decision::Forbidden) => api_error(GitGitError::Forbidden(format!(
            "this needs the {} role in `{name}`",
            role.as_str()
        ))),
        Ok(Decision::Hidden | Decision::Authenticate) => {
            api_error(GitGitError::NotFound(format!("repository `{name}`")))
        }
        Err(e) => api_error(e),
    }
}

// ─── Handlers ─────────────────────────────────────────────────────────────

async fn health(State(state): State<AppState>) -> Response {
    // Cheap: don't run a subprocess. We only report whether the vault
    // backend responds to `list()` — this catches a misconfigured
    // vault_file_root without doing real I/O on the hot path.
    let vault_online = state.vault.list().await.is_ok();
    let body = HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        backend: "versioned",
        vault_online,
    };
    Json(body).into_response()
}

async fn list_repos(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
) -> Response {
    // The bootstrap administrator does not depend on the identity store.
    let directory = match &who {
        Principal::Root { .. } => None,
        _ => match map_core(state.identity.load()) {
            Ok(d) => Some(d),
            Err(resp) => return resp,
        },
    };
    let names = match map_core(repo::list_repos(&state.config.repos_dir)) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let role = match &directory {
            None => Some(Role::Owner),
            Some(d) => d.effective_role(&who, &name),
        };
        let Some(role) = role else { continue };
        match summarize_repo(&state.config, &name).await {
            Ok(mut s) => {
                if !who.is_admin() {
                    s.path.clear();
                }
                if role < Role::Reporter {
                    // A guest knows it exists, not what is in it.
                    s.head_ref = None;
                    s.head_sha = None;
                    s.ref_count = 0;
                }
                out.push(s);
            }
            // A single broken repo should not poison the entire list.
            // Fall back to a partial summary; the detail endpoint will
            // surface the precise error.
            Err(e) => tracing::warn!(repo = %name, error = %e, "skip summary"),
        }
    }
    Json(out).into_response()
}

async fn get_repo(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Path<String>,
) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let repo_path = match resolve_repo(&state.config, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let refs = match run_show_ref(&repo_path).await {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let log = match run_log(&repo_path, 20).await {
        Ok(l) => l,
        Err(resp) => return resp,
    };
    let head_ref = read_head_target(&repo_path).await;
    let head_sha = read_head_sha(&repo_path).await;
    let path = if who.is_admin() {
        repo_path.display().to_string()
    } else {
        String::new()
    };
    let body = RepoDetailDto {
        name,
        path,
        head_ref,
        head_sha,
        ref_count: refs.len() as u64,
        refs,
        log,
    };
    Json(body).into_response()
}

async fn get_repo_refs(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let repo_path = match resolve_repo(&state.config, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match run_show_ref(&repo_path).await {
        Ok(refs) => Json(refs).into_response(),
        Err(resp) => resp,
    }
}

async fn get_repo_log(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let repo_path = match resolve_repo(&state.config, &name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    match run_log(&repo_path, 20).await {
        Ok(log) => Json(log).into_response(),
        Err(resp) => resp,
    }
}

/// Locate the working tree of `name` under the configured working-tree
/// root.
///
/// `[FACT]` The root is a **server-side setting**. The server manages
/// bare repositories under the repos directory; a working tree is a
/// checkout, and it lives somewhere else. A client cannot supply the
/// path: an authenticated caller that could name an arbitrary directory
/// would be able to read anything the server can read. So the name is
/// resolved as `<worktree root>/<name>` and goes through the same
/// validation the bare repository names go through
/// ([`repo::resolve_worktree`]).
///
/// `[FACT]` Three different answers, because they are three different
/// facts: no root configured ⇒ this deployment does not offer the
/// capability (501, and the message names the setting); the root has no
/// such checkout ⇒ 404; the path is a bare repository ⇒ 409, because a
/// bare repository is a real thing that is the wrong kind of thing
/// here.
async fn resolve_worktree_dir(config: &Config, name: &str) -> CoreResult<PathBuf> {
    let Some(root) = config.worktree_root.as_ref() else {
        return Err(GitGitError::WorktreeRootNotConfigured(
            WORKTREE_ROOT_ENV,
            "worktree-root",
        ));
    };
    let dir = repo::resolve_worktree(root, name)?;
    if !dir.is_dir() {
        return Err(GitGitError::WorktreeNotFound {
            name: name.to_string(),
            root: root.display().to_string(),
        });
    }
    if repo::is_bare_repo(&dir) {
        return Err(GitGitError::NotAWorkTree(dir.display().to_string()));
    }
    // `[FACT]` A directory that is not a repository AT ALL is the same
    // kind of wrong thing: `git status` cannot run there either. Without
    // this check the failure arrives as git's own exit 128 with its raw
    // stderr, and the HTTP layer has no answer for that - it became a
    // 500 with git's words in the body.
    if repo::status::ensure_work_tree(&dir).await.is_err() {
        return Err(GitGitError::NotAWorkTree(dir.display().to_string()));
    }
    Ok(dir)
}

/// `GET /api/repos/:name/status` — the working-tree status.
async fn get_repo_status(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let dir = match map_core(resolve_worktree_dir(&state.config, &name).await) {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    let status = match repo::worktree_status(&dir).await {
        Ok(s) => s,
        Err(e) => return api_error(e),
    };
    let entries = status
        .entries
        .iter()
        .map(|e| StatusEntryDto {
            path: e.path.clone(),
            orig_path: e.orig_path.clone(),
            index_status: e.index_status.map(|c| c.to_string()),
            worktree_status: e.worktree_status.map(|c| c.to_string()),
            staged: e.is_staged(),
            unstaged: e.is_unstaged(),
            untracked: e.untracked,
            ignored: e.ignored,
        })
        .collect();
    Json(RepoStatusDto {
        name,
        worktree: dir.display().to_string(),
        branch: status.branch.clone(),
        head: status.head.clone(),
        upstream: status.upstream.clone(),
        ahead: status.ahead,
        behind: status.behind,
        is_clean: status.is_clean,
        entries,
    })
    .into_response()
}

/// `GET /api/repos/:name/diff` — the diff for one comparison.
///
/// `[FACT]` `?target=` picks the comparison (`staged`, `worktree` or
/// `head`) and `?path=` scopes it to one repository-relative path. The
/// path is validated by the library
/// ([`repo::status::validate_rel_path`]), which rejects `..`,
/// backslashes and drive-letter colons.
async fn get_repo_diff(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<RepoDiffQuery>,
) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let dir = match map_core(resolve_worktree_dir(&state.config, &name).await) {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    // `[FACT]` The library owns the list of comparisons and their wire
    // names; this layer owns the status code and the error code, so the
    // library's error is re-typed rather than passed through.
    let target = match query.target.as_deref() {
        None | Some("") => DiffTarget::Worktree,
        Some(raw) => match DiffTarget::parse(raw) {
            Ok(t) => t,
            Err(_) => return api_error(GitGitError::InvalidDiffTarget(raw.to_string())),
        },
    };
    // `[FACT]` An empty `?path=` is a bad request, not a server error.
    // The library refuses it too, but it refuses it with a generic
    // message that the HTTP layer cannot map to a 4xx - so it answered
    // 500 with no error code at all.
    if let Some(p) = query.path.as_deref() {
        if p.trim().is_empty() {
            return api_error(GitGitError::InvalidDiffPath(
                "the path must not be empty".to_string(),
            ));
        }
    }
    let payload = match repo::worktree_diff(
        &dir,
        target,
        query.path.as_deref(),
        repo::MAX_DIFF_BYTES,
    )
    .await
    {
        Ok(p) => p,
        Err(e) => return api_error(e),
    };
    Json(RepoDiffDto {
        name,
        target: payload.target.as_str().to_string(),
        path: payload.path.clone(),
        text: payload.text.clone(),
        truncated: payload.truncated,
        untracked: payload.untracked,
        files: payload.files,
    })
    .into_response()
}

async fn list_vault_keys(State(state): State<AppState>) -> Response {
    let keys = match state.vault.list().await {
        Ok(k) => k,
        Err(e) => return api_error(GitGitError::Vault(format!("list failed: {e}"))),
    };
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        // Filter vault-internal sidecar bookkeeping (per ADR-0022
        // §follow-up): `_attachments` and `_versions` are private
        // directories the file-vault backend creates to hold versioned
        // payload bytes and metadata, respectively. They are not user
        // keys and must not surface in the UI key list.
        if key.starts_with('_') {
            continue;
        }
        let versions = state.vault.list_versions(&key).await.unwrap_or_default();
        let last = versions.last();
        out.push(VaultKeyDto {
            key,
            version_count: versions.len() as u32,
            current_version: last.map(|v| v.version),
            byte_len: last.map(|v| v.byte_len),
        });
    }
    Json(out).into_response()
}

async fn get_vault_key(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    let value = match state.vault.get(&key).await {
        Ok(v) => v,
        Err(e) => return api_error(GitGitError::Vault(format!("get failed: {e}"))),
    };
    let versions = state.vault.list_versions(&key).await.unwrap_or_default();
    let last = versions.last().cloned();
    let body = VaultKeyDetailDto {
        key,
        value,
        current_version: last.as_ref().map(|v| v.version),
        byte_len: last.as_ref().map(|v| v.byte_len),
        bytes_sha256: last.as_ref().map(|v| v.bytes_sha256.clone()),
        created_at_unix_ms: last.as_ref().map(|v| v.created_at_unix_ms),
        change_note: last.and_then(|v| v.change_note),
    };
    Json(body).into_response()
}

async fn delete_vault_key(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    match state.vault.delete(&key).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => api_error(GitGitError::Vault(format!("delete failed: {e}"))),
    }
}

async fn get_vault_versions(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    match state.vault.list_versions(&key).await {
        Ok(versions) => {
            let body = VersionsDto { key, versions };
            Json(body).into_response()
        }
        Err(e) => api_error(GitGitError::Vault(format!("list_versions failed: {e}"))),
    }
}

async fn post_vault_version(
    State(state): State<AppState>,
    Path(key): Path<String>,
    Json(body): Json<SetVersionBody>,
) -> Response {
    if body.value.is_empty() {
        return api_error(GitGitError::Http("value must not be empty".to_string()));
    }
    // Use the version-aware write surface so the timeline reflects the
    // bump. The `change_note` travels into the sidecar entry.
    let mut tl_key = key.clone();
    let mut tl_value = body.value.clone();
    let mut tl_note = body.change_note.clone();
    let result: CoreResult<i32> = async {
        let v = state.vault.set_with_version(&key, &body.value).await?;
        // `set_with_version` ignores the note today (the trait signature
        // has no note parameter). If the timeline write later accepts
        // a note, this is where we would thread it through. For V0 we
        // silently drop it on the floor but still log that we received
        // one, so debug builds make the loss visible.
        if tl_note.is_some() {
            tracing::debug!(
                key = %tl_key,
                version = v,
                "change_note received but not yet threaded into set_with_version"
            );
        }
        // Suppress unused-must-use warnings on the local clones.
        let _ = (&mut tl_key, &mut tl_value, &mut tl_note);
        Ok(v)
    }
    .await;
    match result {
        Ok(version) => {
            let body = SetVersionResponse { key, version };
            Json(body).into_response()
        }
        Err(e) => api_error(e),
    }
}

async fn get_vault_diff(
    State(state): State<AppState>,
    Path(key): Path<String>,
    Query(q): Query<DiffQuery>,
) -> Response {
    match state.vault.diff_versions(&key, q.base, q.head).await {
        Ok(diff) => Json(diff as VaultVersionDiff).into_response(),
        Err(e) => api_error(GitGitError::Vault(format!("diff failed: {e}"))),
    }
}

async fn post_vault_restore(
    State(state): State<AppState>,
    Path(key): Path<String>,
    Json(body): Json<RestoreBody>,
) -> Response {
    if body.target_version < 1 {
        return api_error(GitGitError::Http("target_version must be >= 1".to_string()));
    }
    match state
        .vault
        .restore_to_version(&key, body.target_version)
        .await
    {
        Ok(new_version) => {
            let body = RestoreResponse {
                key,
                target_version: body.target_version,
                new_version,
            };
            Json(body).into_response()
        }
        Err(e) => api_error(GitGitError::Vault(format!("restore failed: {e}"))),
    }
}

// ─── Git / repo helpers ───────────────────────────────────────────────────

async fn summarize_repo(config: &Config, name: &str) -> CoreResult<RepoSummaryDto> {
    let path = config.repo_path(name)?;
    let refs = run_show_ref(&path).await.unwrap_or_default();
    let head_ref = read_head_target(&path).await;
    let head_sha = read_head_sha(&path).await;
    Ok(RepoSummaryDto {
        name: name.to_string(),
        path: path.display().to_string(),
        head_ref,
        head_sha,
        ref_count: refs.len() as u64,
    })
}

/// Resolve a `<name>` from the URL to its canonical `<name>.git/`
/// path on disk, with a 404 envelope on miss.
#[allow(clippy::result_large_err)]
pub(crate) fn resolve_repo(config: &Config, name: &str) -> std::result::Result<PathBuf, Response> {
    let path = match config.repo_path(name) {
        Ok(p) => p,
        Err(e) => return Err(api_error(e)),
    };
    if path.join("HEAD").is_file() {
        Ok(path)
    } else {
        Err(api_error(GitGitError::InvalidReposDir(path)))
    }
}

/// Strip an optional `.git` suffix and validate. Bad names become
/// 400 with `invalid_repo_name`.
#[allow(clippy::result_large_err)]
pub(crate) fn normalize_repo_name(raw: &str) -> std::result::Result<String, Response> {
    let stem = raw.strip_suffix(".git").unwrap_or(raw).to_string();
    if let Err(e) = validate_repo_name(&stem) {
        return Err(api_error(e));
    }
    Ok(stem)
}

/// `git show-ref` → list of `RefDto`. Captures stdout, splits lines.
#[allow(clippy::result_large_err)]
async fn run_show_ref(repo: &PathBuf) -> std::result::Result<Vec<RefDto>, Response> {
    let output = run_git(repo, &["show-ref"], "git show-ref", Some(1)).await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut refs = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(sha), Some(name)) = (parts.next(), parts.next()) {
            refs.push(RefDto {
                name: name.to_string(),
                sha: sha.to_string(),
            });
        }
    }
    Ok(refs)
}

/// `git log --oneline -n <limit>` → list of `LogDto`.
#[allow(clippy::result_large_err)]
async fn run_log(repo: &PathBuf, limit: u32) -> std::result::Result<Vec<LogDto>, Response> {
    let limit_str = limit.to_string();
    let output = run_git(
        repo,
        &["log", "--pretty=format:%H%x00%s", "-n", &limit_str],
        "git log",
        Some(128),
    )
    .await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut log = Vec::new();
    for line in stdout.lines() {
        // Line is `<40-char sha>\0<subject>`. Split on the NUL byte.
        let mut parts = line.splitn(2, '\0');
        let sha = parts.next().unwrap_or("").to_string();
        let subject = parts.next().unwrap_or("").to_string();
        if sha.is_empty() {
            continue;
        }
        let short_sha = sha.chars().take(7).collect();
        log.push(LogDto {
            sha,
            short_sha,
            subject,
        });
    }
    Ok(log)
}

/// `git symbolic-ref HEAD` → e.g. `refs/heads/main`. `None` if the
/// repo has a detached HEAD (the git CLI prints to stderr in that
/// case, which we treat as "no symbolic ref").
async fn read_head_target(repo: &PathBuf) -> Option<String> {
    let output = Command::new("git")
        .args(["symbolic-ref", "HEAD"])
        .current_dir(repo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&output.stdout);
    Some(s.trim().to_string())
}

/// `git rev-parse HEAD` → current commit SHA. `None` on unborn HEAD.
async fn read_head_sha(repo: &PathBuf) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&output.stdout);
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// Spawn `git <args>` against `repo`. On non-zero exit, return an
/// api-shaped 500 response carrying the captured stderr so the UI can
/// show actionable diagnostics.
///
/// `accept_empty_code`: when `Some(code)`, a non-zero exit with that
/// specific status code is treated as "the command ran successfully but
/// had nothing to report" — we still return its `Output` so the caller
/// can decide how to interpret empty stdout. This matches the way
/// `git show-ref` (exit 1 on unborn HEAD / no refs) and
/// `git log` (exit 128 on unborn HEAD) behave on a freshly initialized
/// bare repository.
#[allow(clippy::result_large_err)]
async fn run_git(
    repo: &PathBuf,
    args: &[&str],
    label: &str,
    accept_empty_code: Option<i32>,
) -> std::result::Result<std::process::Output, Response> {
    let mut cmd = Command::new("git");
    cmd.args(args);
    cmd.current_dir(repo);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.as_std_mut().creation_flags(CREATE_NO_WINDOW);
    }
    let output = match cmd.output().await {
        Ok(o) => o,
        Err(e) => {
            return Err(api_error(GitGitError::GitSubprocess {
                cmd: label.to_string(),
                source: e,
            }));
        }
    };
    if !output.status.success() {
        if accept_empty_code == output.status.code() {
            // Treat as "no rows" rather than a real failure. Discard
            // stderr so the caller can fall back to empty output.
            return Ok(std::process::Output {
                status: output.status,
                stdout: Vec::new(),
                stderr: Vec::new(),
            });
        }
        let mut err_msg = String::from_utf8_lossy(&output.stderr).into_owned();
        if err_msg.is_empty() {
            err_msg = format!("{label} exited with {:?}", output.status.code());
        }
        return Err(api_error(GitGitError::GitExit {
            cmd: label.to_string(),
            status: output.status.code().unwrap_or(-1),
            stderr: err_msg,
        }));
    }
    Ok(output)
}

// ─── Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::server::vault::FileVault;
    use axum::body::to_bytes;
    use axum::http::{Request as HttpRequest, StatusCode as AxStatusCode};
    use std::sync::atomic::{AtomicU64, Ordering};
    use tower::ServiceExt;

    /// The password these tests authenticate with.
    ///
    /// Deliberately not `admin` — the compiled-in default is gone, and a
    /// test that accidentally used it would pass against code that still
    /// had the old constant.
    const TEST_PASSWORD: &str = "test-password";

    fn auth_header() -> axum::http::HeaderValue {
        use base64::Engine;
        // The scheme prefix is part of the wire format, not decoration:
        // `check_basic` does `strip_prefix("Basic ")` and answers `false`
        // for anything else. An earlier version of this helper emitted the
        // bare base64 and every endpoint test in this file got a 401 —
        // which is the right answer for a malformed header, so the failure
        // pointed at the auth code rather than at the helper.
        let raw = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("admin:{TEST_PASSWORD}"))
        );
        axum::http::HeaderValue::from_str(&raw).unwrap()
    }

    fn unique_temp(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-api-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn app_state_with(label: &str) -> (AppState, std::path::PathBuf) {
        let repos = unique_temp(label);
        let vault_root = unique_temp(&format!("{label}-vault"));
        let cfg = Config::new("127.0.0.1:0", repos.clone(), vault_root);
        let vault = std::sync::Arc::new(FileVault::new(&cfg.vault_file_root));
        let state = AppState::new(cfg, vault);
        // `AppState::new` deliberately starts with a random password
        // nobody knows. Each test says which credential it is using.
        state.admin.rotate_password(TEST_PASSWORD);
        (state, repos)
    }

    async fn app_with_repo(label: &str, name: &str) -> (AppState, std::path::PathBuf) {
        let (state, repos) = app_state_with(label);
        crate::repo::create_bare_repo(&state.config, name)
            .await
            .unwrap();
        (state, repos)
    }

    fn router(state: AppState) -> axum::Router {
        crate::server::http::build_router(state)
    }

    /// The raw router: **no** credentials injected. Used by the auth
    /// cases below, which are the ones that must see an unauthenticated
    /// request.
    fn raw_router(state: AppState) -> axum::Router {
        crate::server::http::build_router(state)
    }

    /// Wrap the router so every request carries valid admin credentials.
    ///
    /// The endpoint tests further down are about endpoint behaviour, not
    /// about auth. Auth has its own cases. Injecting the header here
    /// keeps the two concerns from tangling, and means a new endpoint
    /// test cannot accidentally pass by being unauthenticated.
    ///
    /// `[FACT]` This returns a plain `axum::Router` rather than wrapping
    /// the app in a `tower::service_fn`. The opaque `impl Service` that
    /// produces is neither `Clone` nor carries a `Debug` bound on its
    /// error, and the endpoint tests need both: they call `app.clone()`
    /// to issue a second request against the same state, and they
    /// `unwrap()` the result of `oneshot`. A `Router` satisfies both,
    /// and applying this as a real layer rather than an outer closure
    /// means the injected header goes through the same dispatch path a
    /// client's would.
    fn authed(app: axum::Router) -> axum::Router {
        use axum::extract::Request as AxRequest;
        app.layer(axum::middleware::from_fn(
            |mut req: AxRequest, next: axum::middleware::Next| async move {
                req.headers_mut()
                    .insert(axum::http::header::AUTHORIZATION, auth_header());
                next.run(req).await
            },
        ))
    }

    #[tokio::test]
    async fn health_endpoint_returns_200_with_vault_status() {
        let (state, _repos) = app_state_with("health");
        // Deliberately unauthenticated: the liveness probe must work
        // without holding the admin password. See
        // `api_health_stays_open_without_credentials` for the case that
        // pins this as deliberate rather than accidental.
        let app = raw_router(state);
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/health")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["status"], "ok");
        assert_eq!(v["vault_online"], true);
    }

    #[tokio::test]
    async fn list_repos_empty_returns_empty_array() {
        let (state, _repos) = app_state_with("list-empty");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(v.is_array());
        assert_eq!(v.as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn list_repos_returns_summaries() {
        let (state, _repos) = app_with_repo("list-with", "alpha").await;
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 8192).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let arr = v.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["name"], "alpha");
    }

    #[tokio::test]
    async fn get_repo_unknown_returns_404() {
        let (state, _repos) = app_state_with("get-missing");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/nope")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn get_repo_invalid_name_returns_400() {
        let (state, _repos) = app_state_with("bad-name");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    // `..` is rejected by validate_repo_name.
                    .uri("/api/repos/..")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        // axum's Path extractor rejects `/..` before the handler runs
        // (404 from the router). Either 400 or 404 is acceptable; the
        // contract is "not 200".
        assert!(resp.status().is_client_error());
    }

    #[tokio::test]
    async fn get_repo_detail_returns_refs_and_log() {
        let (state, _repos) = app_with_repo("detail", "demo").await;
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 16 * 1024).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["name"], "demo");
        // A freshly-`git init --bare`'d repo has zero refs and zero log
        // entries (no commits yet); the shape must still be correct.
        assert!(v["refs"].is_array());
        assert!(v["log"].is_array());
        assert_eq!(v["ref_count"], 0);
    }

    #[tokio::test]
    async fn refs_endpoint_returns_empty_for_fresh_repo() {
        let (state, _repos) = app_with_repo("refs", "demo").await;
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/refs")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(v.is_array());
    }

    #[tokio::test]
    async fn log_endpoint_returns_empty_for_fresh_repo() {
        let (state, _repos) = app_with_repo("log", "demo").await;
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/log")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(v.is_array());
        assert_eq!(v.as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn vault_list_keys_empty() {
        let (state, _repos) = app_state_with("vault-list");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(v.is_array());
        assert_eq!(v.as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn vault_set_then_list_round_trip() {
        let (state, _repos) = app_state_with("vault-roundtrip");
        let app = authed(router(state));
        // POST /api/vault/keys/openai/versions with { value: "sk-1" }.
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/versions")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"value":"sk-1"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["key"], "openai");
        assert_eq!(v["version"], 1);

        // GET /api/vault/keys should now contain "openai".
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = to_bytes(resp.into_body(), 8192).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let arr = v.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["key"], "openai");
        assert_eq!(arr[0]["version_count"], 1);
        assert_eq!(arr[0]["current_version"], 1);
    }

    #[tokio::test]
    async fn vault_get_returns_value_after_set() {
        let (state, _repos) = app_state_with("vault-get");
        let app = authed(router(state));
        // First set a value.
        let _ = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/versions")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"value":"sk-xyz"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        // Then GET it.
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys/openai")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["key"], "openai");
        assert_eq!(v["value"], "sk-xyz");
        assert_eq!(v["current_version"], 1);
    }

    #[tokio::test]
    async fn vault_versions_endpoint_lists_timeline() {
        let (state, _repos) = app_state_with("vault-versions");
        let app = authed(router(state));
        // Two writes -> two versions.
        for v in ["v1", "v2"] {
            let body = format!(r#"{{"value":"{v}"}}"#);
            let _ = app
                .clone()
                .oneshot(
                    HttpRequest::builder()
                        .method("POST")
                        .uri("/api/vault/keys/openai/versions")
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
        }
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys/openai/versions")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["key"], "openai");
        let arr = v["versions"].as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["version"], 1);
        assert_eq!(arr[1]["version"], 2);
    }

    #[tokio::test]
    async fn vault_diff_endpoint_reports_change() {
        let (state, _repos) = app_state_with("vault-diff");
        let app = authed(router(state));
        for v in ["alpha", "beta"] {
            let body = format!(r#"{{"value":"{v}"}}"#);
            let _ = app
                .clone()
                .oneshot(
                    HttpRequest::builder()
                        .method("POST")
                        .uri("/api/vault/keys/openai/versions")
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
        }
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys/openai/diff?base=1&head=2")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["object_changed"], true);
        // "beta" (4 bytes) - "alpha" (5 bytes) = -1
        assert_eq!(v["file_size_delta"], -1);
    }

    #[tokio::test]
    async fn vault_restore_endpoint_appends_marker_version() {
        let (state, _repos) = app_state_with("vault-restore");
        let app = authed(router(state));
        for v in ["one", "two"] {
            let body = format!(r#"{{"value":"{v}"}}"#);
            let _ = app
                .clone()
                .oneshot(
                    HttpRequest::builder()
                        .method("POST")
                        .uri("/api/vault/keys/openai/versions")
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
        }
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/restore")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"target_version":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["target_version"], 1);
        assert!(v["new_version"].as_i64().unwrap() >= 3);
    }

    #[tokio::test]
    async fn vault_delete_returns_204() {
        let (state, _repos) = app_state_with("vault-delete");
        let app = authed(router(state));
        // Set first so there's something to delete.
        let _ = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/temp/versions")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"value":"x"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("DELETE")
                    .uri("/api/vault/keys/temp")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn vault_set_empty_value_returns_400() {
        let (state, _repos) = app_state_with("vault-empty");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/versions")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"value":""}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        // 400 from our handler, not 200.
        assert_eq!(resp.status(), AxStatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn vault_restore_with_invalid_version_returns_400() {
        let (state, _repos) = app_state_with("vault-restore-bad");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/restore")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"target_version":0}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::BAD_REQUEST);
    }

    // ─── Auth enforcement ─────────────────────────────────────────────────
    //
    // Every case below fails against the code this replaces, where
    // `build_api_router` applied no layer at all and the whole `/api`
    // surface — including `GET /api/vault/keys/:key`, which returns
    // stored secrets in the clear — answered 200 to anyone.

    /// Every protected route, enumerated.
    ///
    /// This list is the regression guard for "per-handler auth is how the
    /// next endpoint gets forgotten": a route added to
    /// [`build_api_router`] and not added here is not covered. When a
    /// new route lands, it lands in both.
    const PROTECTED_ROUTES: &[(&str, &str)] = &[
        ("GET", "/api/repos"),
        ("GET", "/api/repos/alpha"),
        ("GET", "/api/repos/alpha/refs"),
        ("GET", "/api/repos/alpha/log"),
        ("GET", "/api/repos/alpha/status"),
        ("GET", "/api/repos/alpha/diff"),
        ("GET", "/api/vault/keys"),
        ("GET", "/api/vault/keys/openai"),
        ("DELETE", "/api/vault/keys/openai"),
        ("GET", "/api/vault/keys/openai/versions"),
        ("POST", "/api/vault/keys/openai/versions"),
        ("GET", "/api/vault/keys/openai/diff?base=1&head=2"),
        ("POST", "/api/vault/keys/openai/restore"),
        ("POST", "/api/repos"),
        ("GET", "/api/repos/alpha/members"),
        ("PUT", "/api/repos/alpha/members/user/alice"),
        ("DELETE", "/api/repos/alpha/members/user/alice"),
        ("PUT", "/api/repos/alpha/visibility"),
        ("GET", "/api/repos/alpha/settings"),
        ("PUT", "/api/repos/alpha/settings/push_rules"),
        ("GET", "/api/repos/alpha/branches"),
        ("DELETE", "/api/repos/alpha/branches?branch=x"),
        ("GET", "/api/repos/alpha/merge_requests"),
        ("POST", "/api/repos/alpha/merge_requests"),
        ("GET", "/api/repos/alpha/merge_requests/1"),
        ("PATCH", "/api/repos/alpha/merge_requests/1"),
        ("GET", "/api/repos/alpha/merge_requests/1/commits"),
        ("GET", "/api/repos/alpha/merge_requests/1/diff"),
        ("POST", "/api/repos/alpha/merge_requests/1/threads"),
        ("PUT", "/api/repos/alpha/merge_requests/1/threads/1"),
        ("POST", "/api/repos/alpha/merge_requests/1/threads/1"),
        ("PUT", "/api/repos/alpha/merge_requests/1/threads/1/notes/2"),
        (
            "DELETE",
            "/api/repos/alpha/merge_requests/1/threads/1/notes/2",
        ),
        ("POST", "/api/repos/alpha/merge_requests/1/suggestions"),
        ("PUT", "/api/repos/alpha/merge_requests/1/approval"),
        ("DELETE", "/api/repos/alpha/merge_requests/1/approval"),
        ("POST", "/api/repos/alpha/merge_requests/1/review"),
        ("POST", "/api/repos/alpha/merge_requests/1/rebase"),
        ("GET", "/api/repos/alpha/merge_requests/1/conflicts"),
        ("POST", "/api/repos/alpha/merge_requests/1/conflicts"),
        ("POST", "/api/repos/alpha/merge_requests/1/merge"),
        ("GET", "/api/user"),
        ("GET", "/api/users"),
        ("PUT", "/api/users/alice"),
        ("DELETE", "/api/users/alice"),
        ("GET", "/api/users/alice/tokens"),
        ("POST", "/api/users/alice/tokens"),
        ("DELETE", "/api/users/alice/tokens/laptop"),
        ("GET", "/api/teams"),
        ("PUT", "/api/teams/core"),
        ("DELETE", "/api/teams/core"),
        ("PUT", "/api/teams/core/members/alice"),
        ("DELETE", "/api/teams/core/members/alice"),
        ("GET", "/api/audit"),
    ];

    /// Send one JSON request with a credential; the status and the body.
    async fn call(
        app: &axum::Router,
        (user, secret): (&str, &str),
        method: &str,
        uri: &str,
        body: &str,
    ) -> (u16, serde_json::Value) {
        use base64::Engine;
        let basic = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{secret}"));
        let req = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Basic {basic}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status().as_u16();
        let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    const ROOT: (&str, &str) = ("admin", TEST_PASSWORD);

    /// Create `user` over the API and return a token with these scopes.
    async fn user_with_token(app: &axum::Router, user: &str, scopes: &str) -> String {
        let uri = format!("/api/users/{user}");
        assert_eq!(call(app, ROOT, "PUT", &uri, "{}").await.0, 204);
        let body = format!(r#"{{"name":"t","scopes":{scopes}}}"#);
        let (status, v) = call(app, ROOT, "POST", &format!("{uri}/tokens"), &body).await;
        assert_eq!(status, 201, "{v}");
        v["token"].as_str().unwrap().to_string()
    }

    /// The administrator's surface, asked for by an ordinary user whose
    /// token is as wide as tokens get.
    #[tokio::test]
    async fn an_ordinary_user_reaches_neither_the_vault_nor_the_administration() {
        let (state, _repos) = app_with_repo("nonadmin", "alpha").await;
        let app = raw_router(state);
        let t = user_with_token(&app, "alice", r#"["api"]"#).await;
        let alice = ("alice", t.as_str());
        for (method, uri) in PROTECTED_ROUTES {
            let admin_only = uri.starts_with("/api/vault")
                || uri.starts_with("/api/audit")
                || uri.starts_with("/api/teams/")
                || *uri == "/api/users/alice";
            if admin_only {
                let body = r#"{"value":"x","target_version":1}"#;
                let (status, _) = call(&app, alice, method, uri, body).await;
                assert_eq!(status, 403, "{method} {uri}");
            } else if uri.starts_with("/api/repos/alpha") {
                // A private repository she is not in: not there at all.
                let (status, _) = call(&app, alice, method, uri, "{}").await;
                assert_eq!(status, 404, "{method} {uri}");
            }
        }
        let (status, repos) = call(&app, alice, "GET", "/api/repos", "").await;
        assert_eq!((status, repos), (200, serde_json::json!([])));
    }

    #[tokio::test]
    async fn a_creator_owns_the_repository_and_hands_out_roles() {
        let (state, _repos) = app_with_repo("owner", "taken").await;
        let app = raw_router(state);
        let a = user_with_token(&app, "alice", r#"["api"]"#).await;
        let b = user_with_token(&app, "bob", r#"["api"]"#).await;
        let (alice, bob) = (("alice", a.as_str()), ("bob", b.as_str()));

        // An existing repository cannot be taken over by "creating" it.
        let create = |name: &str| format!(r#"{{"name":"{name}"}}"#);
        let (status, _) = call(&app, alice, "POST", "/api/repos", &create("taken")).await;
        assert_eq!(status, 409);
        let (status, _) = call(&app, alice, "POST", "/api/repos", &create("mine")).await;
        assert_eq!(status, 201);

        let bob_uri = "/api/repos/mine/members/user/bob";
        let role = |r: &str| format!(r#"{{"role":"{r}"}}"#);
        assert_eq!(call(&app, bob, "GET", "/api/repos/mine", "").await.0, 404);
        let put = call(&app, alice, "PUT", bob_uri, &role("reporter")).await;
        assert_eq!(put.0, 204, "{}", put.1);
        let (status, detail) = call(&app, bob, "GET", "/api/repos/mine", "").await;
        assert_eq!(status, 200);
        assert_eq!(detail["path"], "", "the server's paths are not for users");
        // A reporter manages nobody, and a maintainer makes no owners.
        let promote = call(&app, bob, "PUT", bob_uri, &role("owner")).await;
        assert_eq!(promote.0, 403);
        call(&app, alice, "PUT", bob_uri, &role("maintainer")).await;
        let promote = call(&app, bob, "PUT", bob_uri, &role("owner")).await;
        assert_eq!(promote.0, 403);
        let body = r#"{"visibility":"public"}"#;
        let uri = "/api/repos/mine/visibility";
        assert_eq!(call(&app, bob, "PUT", uri, body).await.0, 403);
        assert_eq!(call(&app, alice, "PUT", uri, body).await.0, 204);

        let (_, log) = call(&app, ROOT, "GET", "/api/audit?limit=1", "").await;
        assert_eq!(log[0]["action"], "repo.visibility");
        assert_eq!(log[0]["actor"], "alice");
    }

    #[tokio::test]
    async fn a_token_cannot_mint_a_wider_one_or_one_for_somebody_else() {
        let (state, _repos) = app_with_repo("mint", "alpha").await;
        let app = raw_router(state);
        let a = user_with_token(&app, "alice", r#"["api"]"#).await;
        user_with_token(&app, "bob", r#"["api"]"#).await;
        let alice = ("alice", a.as_str());
        let body = |s: &str| format!(r#"{{"name":"new","scopes":["{s}"]}}"#);
        let own = "/api/users/alice/tokens";
        let wider = call(&app, alice, "POST", own, &body("write_repository")).await;
        assert_eq!(wider.0, 403);
        let other = call(&app, alice, "POST", "/api/users/bob/tokens", &body("api")).await;
        assert_eq!(other.0, 403);
        assert_eq!(
            call(&app, alice, "POST", own, &body("read_api")).await.0,
            201
        );
        // The listing names the tokens and never their digests.
        let (_, listed) = call(&app, alice, "GET", own, "").await;
        assert_eq!(listed.as_array().unwrap().len(), 2);
        assert!(listed[0].get("sha256").is_none());
    }

    #[tokio::test]
    async fn a_read_only_token_changes_nothing_and_never_opens_the_vault() {
        let (state, _repos) = app_with_repo("readonly", "alpha").await;
        let app = raw_router(state);
        let t = user_with_token(&app, "ops", r#"["read_api"]"#).await;
        let made = call(&app, ROOT, "PUT", "/api/users/ops", r#"{"admin":true}"#).await;
        assert_eq!(made.0, 204);
        let ops = ("ops", t.as_str());
        assert_eq!(call(&app, ops, "GET", "/api/audit", "").await.0, 200);
        assert_eq!(call(&app, ops, "PUT", "/api/teams/core", "").await.0, 403);
        assert_eq!(call(&app, ops, "GET", "/api/vault/keys", "").await.0, 403);
        // A Git token is not an API token.
        let g = user_with_token(&app, "ci", r#"["write_repository"]"#).await;
        let ci = ("ci", g.as_str());
        assert_eq!(call(&app, ci, "GET", "/api/repos", "").await.0, 403);
    }

    #[tokio::test]
    async fn every_api_route_except_health_requires_authentication() {
        // `[FACT]` Falsified, not just asserted green. Deleting the
        // `.route_layer(require_api_auth)` call from `build_api_router`
        // turns seven cases in this file red, including this one, which
        // then reports e.g. "GET /api/repos answered 200 OK without
        // credentials -- the route is not covered by the auth layer". A
        // route added to the sub-router later is covered by construction
        // rather than by remembering to add it to a list.
        let (state, _repos) = app_with_repo("auth-matrix", "alpha").await;
        let app = raw_router(state);
        for (method, uri) in PROTECTED_ROUTES {
            let resp = app
                .clone()
                .oneshot(
                    HttpRequest::builder()
                        .method(*method)
                        .uri(*uri)
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(
                            r#"{"value":"x","target_version":1}"#,
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                AxStatusCode::UNAUTHORIZED,
                "{method} {uri} answered {} without credentials — the route is not covered by the auth layer",
                resp.status()
            );
        }
    }

    #[tokio::test]
    async fn api_health_stays_open_without_credentials() {
        // The documented liveness probe. It returns a status string, a
        // version, a backend name and one boolean — no repo names, no
        // paths, no key material — and a probe that has to hold the
        // admin password to work cannot tell "alive" from "not alive".
        let (state, _repos) = app_state_with("health-open");
        let app = raw_router(state);
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/health")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        // Pin the *shape* of what is disclosed, not just the status: if
        // a future change adds a field here, this test is what notices.
        assert_eq!(v["status"], "ok");
        assert!(v["vault_online"].is_boolean());
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            vec!["backend", "status", "vault_online", "version"],
            "the open health endpoint must not grow fields that describe the deployment"
        );
    }

    #[tokio::test]
    async fn api_401_carries_a_challenge_and_the_standard_error_envelope() {
        let (state, _repos) = app_state_with("auth-envelope");
        let app = raw_router(state);
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
        // RFC 7235: a 401 without a challenge is not an authentication
        // challenge, it is just a refusal.
        let challenge = resp
            .headers()
            .get(axum::http::header::WWW_AUTHENTICATE)
            .expect("WWW-Authenticate must be present on 401");
        let s = challenge.to_str().unwrap();
        assert!(s.contains("Basic") && s.contains("gitgit"), "got: {s}");
        // One error shape on this surface, not two.
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "unauthenticated");
    }

    #[tokio::test]
    async fn a_stored_secret_is_not_readable_without_credentials() {
        // The sharpest form of the vulnerability: a real value written
        // into the real vault by an authenticated client, then fetched by
        // a client that authenticated with nothing.
        let (state, _repos) = app_state_with("auth-leak");

        let writer = raw_router(state.clone());
        let resp = writer
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/versions")
                    .header("content-type", "application/json")
                    .header(axum::http::header::AUTHORIZATION, auth_header())
                    .body(axum::body::Body::from(r#"{"value":"sk-super-secret"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK, "the write must succeed");

        let reader = raw_router(state);
        let resp = reader
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys/openai")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            !text.contains("sk-super-secret"),
            "an unauthenticated response leaked a stored credential: {text}"
        );
    }

    #[tokio::test]
    async fn a_wrong_password_is_rejected_on_api() {
        let (state, _repos) = app_state_with("auth-wrong-pw");
        let app = raw_router(state);
        use base64::Engine;
        let bad = axum::http::HeaderValue::from_str(&format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("admin:not-the-password")
        ))
        .unwrap();
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .header(axum::http::header::AUTHORIZATION, bad)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn the_historical_admin_admin_credential_does_not_open_the_api() {
        // `admin` / `admin` was a `const` in this crate, so it was in
        // every shipped binary. It must not authenticate anything now.
        let (state, _repos) = app_state_with("auth-old-default");
        let app = raw_router(state);
        use base64::Engine;
        let old = axum::http::HeaderValue::from_str(&format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", "admin", "admin"))
        ))
        .unwrap();
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .header(axum::http::header::AUTHORIZATION, old)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn an_unauthenticated_write_does_not_reach_the_vault() {
        let (state, _repos) = app_state_with("auth-write");
        let vault = state.vault.clone();
        let app = raw_router(state);
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/api/vault/keys/openai/versions")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"value":"sk-should-not-be-stored"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
        // A 401 is only meaningful if the mutation did not happen.
        assert_eq!(vault.get("openai").await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_rotated_password_is_honoured_by_the_api_immediately() {
        // The Settings page writes to the vault at runtime. If the cached
        // credential were not actually rotated, the old password would
        // keep working — the exact "success toast on a no-op" shape.
        let (state, _repos) = app_state_with("auth-rotate");
        let app = raw_router(state.clone());
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .header(axum::http::header::AUTHORIZATION, auth_header())
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);

        state.admin.rotate_password("brand-new-password");

        // Old password stops working.
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .header(axum::http::header::AUTHORIZATION, auth_header())
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);

        // New password works.
        use base64::Engine;
        let fresh = axum::http::HeaderValue::from_str(&format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("admin:brand-new-password")
        ))
        .unwrap();
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/vault/keys")
                    .header(axum::http::header::AUTHORIZATION, fresh)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
    }

    // ─── the working-tree endpoints ──────────────────────────────────────

    /// Run `git` in `dir`, reporting success as a bool.
    fn git_ok(dir: &std::path::Path, args: &[&str]) -> bool {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    /// A state whose working-tree root is `root`.
    ///
    /// `[FACT]` The root is a server-side setting, so a test that wants
    /// the working-tree endpoints to answer at all has to configure one —
    /// exactly like an operator does.
    fn app_state_with_worktree_root(label: &str, root: std::path::PathBuf) -> AppState {
        let repos = unique_temp(label);
        let vault_root = unique_temp(&format!("{label}-vault"));
        let cfg = Config::new("127.0.0.1:0", repos, vault_root).with_worktree_root(root);
        let vault = std::sync::Arc::new(FileVault::new(&cfg.vault_file_root));
        let state = AppState::new(cfg, vault);
        state.admin.rotate_password(TEST_PASSWORD);
        state
    }

    /// A real checkout with one commit, one staged addition and one
    /// untracked file, so the status answer has two different shapes in
    /// it. `None` when `git` is not on PATH.
    ///
    /// `[FACT]` The branch is pinned to `main`: `git init` leaves HEAD on
    /// whatever the machine's default is, so a test that asserted a
    /// branch name without pinning it would be asserting the machine.
    fn worktree_with_changes(label: &str, name: &str) -> Option<std::path::PathBuf> {
        let root = unique_temp(label);
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        if !git_ok(&dir, &["init", "-q"]) {
            return None;
        }
        if !git_ok(&dir, &["symbolic-ref", "HEAD", "refs/heads/main"]) {
            return None;
        }
        // Identity is per-repo: the ambient global config may be absent.
        if !git_ok(&dir, &["config", "user.email", "t@example.invalid"])
            || !git_ok(&dir, &["config", "user.name", "t"])
        {
            return None;
        }
        std::fs::write(dir.join("tracked.txt"), "hello\n").unwrap();
        if !git_ok(&dir, &["add", "."]) || !git_ok(&dir, &["commit", "-q", "-m", "first"]) {
            return None;
        }
        std::fs::write(dir.join("staged.txt"), "staged\n").unwrap();
        if !git_ok(&dir, &["add", "staged.txt"]) {
            return None;
        }
        std::fs::write(dir.join("untracked.txt"), "untracked\n").unwrap();
        Some(root)
    }

    #[tokio::test]
    async fn status_endpoint_without_a_worktree_root_is_not_implemented() {
        // The server was never told where the checkouts live. 501 says
        // "this deployment does not offer the capability"; 500 would send
        // the reader looking for a fault that is not there.
        let (state, _repos) = app_state_with("status-no-root");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::NOT_IMPLEMENTED);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "worktree_root_not_configured");
        // The message names the knob to turn.
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .contains("GITGIT_WORKTREE_ROOT"),
            "the error must name the setting: {}",
            v["error"]
        );
    }

    #[tokio::test]
    async fn status_endpoint_without_a_checkout_is_not_found() {
        let root = unique_temp("status-missing-checkout");
        std::fs::create_dir_all(&root).unwrap();
        let state = app_state_with_worktree_root("status-missing-checkout", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::NOT_FOUND);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "worktree_not_found");
    }

    #[tokio::test]
    async fn status_endpoint_on_a_bare_repository_is_a_conflict() {
        // A bare repository is a real thing at that path and the wrong
        // kind of thing for this endpoint: `git status` cannot run there.
        let root = unique_temp("status-bare");
        let bare = root.join("demo");
        std::fs::create_dir_all(&bare).unwrap();
        assert!(git_ok(&bare, &["init", "--bare", "-q"]));
        let state = app_state_with_worktree_root("status-bare", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::CONFLICT);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "not_a_work_tree");
    }

    #[tokio::test]
    async fn status_endpoint_reports_the_working_tree() {
        let Some(root) = worktree_with_changes("status-ok", "demo") else {
            return; // git is not on PATH on this machine
        };
        let state = app_state_with_worktree_root("status-ok", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 32768).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["name"], "demo");
        assert_eq!(v["branch"], "main");
        assert_eq!(v["is_clean"], false);
        assert!(v["worktree"].as_str().unwrap().ends_with("demo"));
        let entries = v["entries"].as_array().unwrap();
        // One staged addition and one untracked file.
        assert_eq!(entries.len(), 2, "entries were {}", v["entries"]);
        let staged = entries
            .iter()
            .find(|e| e["path"] == "staged.txt")
            .expect("the staged file must be listed");
        assert_eq!(staged["staged"], true);
        assert_eq!(staged["untracked"], false);
        assert_eq!(staged["index_status"], "A");
        let untracked = entries
            .iter()
            .find(|e| e["path"] == "untracked.txt")
            .expect("the untracked file must be listed");
        assert_eq!(untracked["untracked"], true);
        assert_eq!(untracked["staged"], false);
    }

    #[tokio::test]
    async fn status_endpoint_requires_authentication() {
        // The working-tree endpoints are under `/api/*`, so they are
        // behind the same middleware as every other endpoint. A test
        // that used the authed router would pass even if the route had
        // been mounted outside the protected sub-router.
        let (state, _repos) = app_state_with("status-auth");
        let app = raw_router(state);
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn status_endpoint_rejects_a_traversal_name() {
        let (state, _repos) = app_state_with("status-traversal");
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/..%2Fescape/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            resp.status().is_client_error(),
            "a traversal must not be served: {}",
            resp.status()
        );
    }

    #[tokio::test]
    async fn diff_endpoint_reports_the_diff() {
        let Some(root) = worktree_with_changes("diff-ok", "demo") else {
            return; // git is not on PATH on this machine
        };
        let state = app_state_with_worktree_root("diff-ok", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/diff?target=staged")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 65536).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["name"], "demo");
        assert_eq!(v["target"], "staged");
        assert_eq!(v["files"], 1);
        assert_eq!(v["truncated"], false);
        let text = v["text"].as_str().unwrap();
        assert!(text.contains("staged.txt"), "the diff text was: {text}");
    }

    #[tokio::test]
    async fn diff_endpoint_defaults_to_the_worktree_comparison() {
        let Some(root) = worktree_with_changes("diff-default", "demo") else {
            return; // git is not on PATH on this machine
        };
        let state = app_state_with_worktree_root("diff-default", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/diff")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 65536).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["target"], "worktree");
    }

    #[tokio::test]
    async fn diff_endpoint_refuses_an_unknown_target() {
        let Some(root) = worktree_with_changes("diff-bad-target", "demo") else {
            return; // git is not on PATH on this machine
        };
        let state = app_state_with_worktree_root("diff-bad-target", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/diff?target=bogus")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        // An unknown target is a bad request, never a silent fallback to
        // one of the three known comparisons.
        assert_eq!(resp.status(), AxStatusCode::BAD_REQUEST);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "invalid_diff_target");
    }

    #[tokio::test]
    async fn diff_endpoint_rejects_a_traversal_path() {
        let Some(root) = worktree_with_changes("diff-traversal", "demo") else {
            return; // git is not on PATH on this machine
        };
        let state = app_state_with_worktree_root("diff-traversal", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/diff?path=..%2F..%2Fetc%2Fpasswd")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            resp.status().is_client_error(),
            "a traversal path must not be served: {}",
            resp.status()
        );
    }

    #[tokio::test]
    async fn diff_endpoint_requires_authentication() {
        let (state, _repos) = app_state_with("diff-auth");
        let app = raw_router(state);
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/diff")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn diff_endpoint_refuses_an_empty_path() {
        let Some(root) = worktree_with_changes("diff-empty-path", "demo") else {
            return; // git is not on PATH on this machine
        };
        let state = app_state_with_worktree_root("diff-empty-path", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/diff?path=")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        // An empty path is a bad request, not a server error.
        assert_eq!(resp.status(), AxStatusCode::BAD_REQUEST);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "invalid_diff_path");
    }

    #[tokio::test]
    async fn status_endpoint_on_a_directory_that_is_not_a_repository_is_a_conflict() {
        // A plain directory under the worktree root: `git status` cannot
        // run there either. The failure used to arrive as git's own exit
        // 128 with its raw stderr, and the HTTP layer had no answer for
        // that - so it became a 500 with git's words in the body.
        let root = unique_temp("status-not-a-repo");
        let dir = root.join("demo");
        std::fs::create_dir_all(&dir).unwrap();
        let state = app_state_with_worktree_root("status-not-a-repo", root);
        let app = authed(router(state));
        let resp = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/api/repos/demo/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), AxStatusCode::CONFLICT);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "not_a_work_tree");
    }
}
