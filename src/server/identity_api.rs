//! REST endpoints for C0: users, tokens, teams, members, visibility and
//! the audit log (ADR-0031).
//!
//! Mounted by [`crate::server::api::build_api_router`], which has already
//! authenticated the caller and checked the token's API scope before any
//! handler here runs.

use std::collections::BTreeSet;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, put};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::{GitGitError, Result};
use crate::identity::{now_unix_ms, Principal, Role, Scope, SubjectKind, UserKind, Visibility};
use crate::repo;
use crate::server::api::{api_error, normalize_repo_name, resolve_repo};
use crate::server::http::AppState;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const AUDIT_DEFAULT: usize = 100;
const AUDIT_MAX: usize = 1000;

/// Routes any signed-in caller may reach. What each caller may do with
/// them is decided per request.
pub(crate) fn account_routes() -> Router<AppState> {
    Router::new()
        .route("/user", get(whoami))
        .route("/users", get(list_users))
        .route("/users/:user/tokens", get(list_tokens).post(issue_token))
        .route("/users/:user/tokens/:token", delete(revoke_token))
        .route("/teams", get(list_teams))
}

/// Routes behind the administrator layer.
pub(crate) fn admin_routes() -> Router<AppState> {
    Router::new()
        .route("/users/:user", put(put_user).delete(remove_user))
        .route("/teams/:team", put(add_team).delete(remove_team))
        .route(
            "/teams/:team/members/:user",
            put(add_team_member).delete(remove_team_member),
        )
        .route("/audit", get(audit))
}

/// Routes behind the maintainer layer of one repository.
pub(crate) fn maintainer_routes() -> Router<AppState> {
    Router::new()
        .route("/repos/:name/members", get(list_members))
        .route(
            "/repos/:name/members/:kind/:subject",
            put(put_member).delete(remove_member),
        )
}

/// Routes behind the owner layer of one repository.
pub(crate) fn owner_routes() -> Router<AppState> {
    Router::new().route("/repos/:name/visibility", put(put_visibility))
}

fn no_content(result: Result<()>) -> Response {
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => api_error(e),
    }
}

fn json<T: Serialize>(result: Result<T>) -> Response {
    match result {
        Ok(body) => Json(body).into_response(),
        Err(e) => api_error(e),
    }
}

fn invalid(what: &str, raw: &str) -> GitGitError {
    GitGitError::InvalidRequest(format!("unknown {what} {raw:?}"))
}

// ─── Accounts ─────────────────────────────────────────────────────────────

#[derive(Serialize)]
struct WhoamiDto {
    name: String,
    admin: bool,
    /// `null` for the bootstrap administrator, who has no token.
    scopes: Option<BTreeSet<Scope>>,
}

async fn whoami(Extension(who): Extension<Principal>) -> Response {
    let scopes = match &who {
        Principal::User { scopes, .. } => Some(scopes.clone()),
        _ => None,
    };
    Json(WhoamiDto {
        name: who.name().to_string(),
        admin: who.is_admin(),
        scopes,
    })
    .into_response()
}

#[derive(Serialize)]
struct UserDto {
    name: String,
    kind: UserKind,
    /// Only administrators are told the rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    admin: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created_at_unix_ms: Option<i64>,
}

async fn list_users(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
) -> Response {
    let full = who.is_admin();
    json(state.identity.load().map(|d| {
        d.users
            .into_iter()
            .map(|(name, u)| UserDto {
                name,
                kind: u.kind,
                admin: full.then_some(u.admin),
                disabled: full.then_some(u.disabled),
                created_at_unix_ms: full.then_some(u.created_at_unix_ms),
            })
            .collect::<Vec<_>>()
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutUserBody {
    /// Only read when the user is created; a user's kind never changes.
    kind: Option<UserKind>,
    admin: Option<bool>,
    disabled: Option<bool>,
}

/// Create the user, or change the flags that were sent.
async fn put_user(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(user): Path<String>,
    Json(body): Json<PutUserBody>,
) -> Response {
    let result = state
        .identity
        .load()
        .and_then(|d| match d.users.get(&user) {
            Some(existing) => {
                if body.kind.is_some_and(|k| k != existing.kind) {
                    return Err(GitGitError::Conflict(
                        "the kind of an existing user cannot change".to_string(),
                    ));
                }
                state
                    .identity
                    .update_user(who.name(), &user, body.admin, body.disabled)
            }
            None => {
                let reserved = state.admin.current();
                state.identity.add_user(
                    who.name(),
                    &reserved.user,
                    &user,
                    body.kind.unwrap_or_default(),
                    body.admin.unwrap_or(false),
                )?;
                if body.disabled == Some(true) {
                    state
                        .identity
                        .update_user(who.name(), &user, None, Some(true))?;
                }
                Ok(())
            }
        });
    no_content(result)
}

async fn remove_user(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(user): Path<String>,
) -> Response {
    no_content(state.identity.remove_user(who.name(), &user))
}

// ─── Tokens ───────────────────────────────────────────────────────────────

/// Tokens are managed by their owner or by an administrator.
fn may_manage_tokens(who: &Principal, user: &str) -> Result<()> {
    let own = matches!(who, Principal::User { name, .. } if name == user);
    if own || who.is_admin() {
        return Ok(());
    }
    Err(GitGitError::Forbidden(
        "only the user or an administrator manages these tokens".to_string(),
    ))
}

#[derive(Serialize)]
struct TokenDto {
    id: String,
    name: String,
    scopes: BTreeSet<Scope>,
    created_at_unix_ms: i64,
    expires_at_unix_ms: Option<i64>,
}

async fn list_tokens(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(user): Path<String>,
) -> Response {
    let result = may_manage_tokens(&who, &user)
        .and_then(|()| state.identity.load())
        .map(|d| {
            d.tokens
                .into_iter()
                .filter(|t| t.user == user)
                .map(|t| TokenDto {
                    id: t.id,
                    name: t.name,
                    scopes: t.scopes,
                    created_at_unix_ms: t.created_at_unix_ms,
                    expires_at_unix_ms: t.expires_at_unix_ms,
                })
                .collect::<Vec<_>>()
        });
    json(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueTokenBody {
    name: String,
    scopes: BTreeSet<Scope>,
    expires_in_days: Option<u16>,
}

#[derive(Serialize)]
struct IssuedTokenDto {
    id: String,
    /// The secret. Returned here and never again.
    token: String,
}

async fn issue_token(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(user): Path<String>,
    Json(body): Json<IssueTokenBody>,
) -> Response {
    let result = may_manage_tokens(&who, &user).and_then(|()| {
        // Otherwise a leaked `api` token could mint itself push access.
        if let Some(scope) = body.scopes.iter().find(|s| !who.has_scope(**s)) {
            return Err(GitGitError::Forbidden(format!(
                "this credential does not have the `{}` scope, so it cannot grant it",
                scope.as_str()
            )));
        }
        let expires = body
            .expires_in_days
            .map(|days| now_unix_ms() + i64::from(days) * DAY_MS);
        state
            .identity
            .issue_token(who.name(), &user, &body.name, body.scopes, expires)
    });
    match result {
        Ok(issued) => (
            StatusCode::CREATED,
            Json(IssuedTokenDto {
                id: issued.token.id,
                token: issued.secret,
            }),
        )
            .into_response(),
        Err(e) => api_error(e),
    }
}

async fn revoke_token(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((user, token)): Path<(String, String)>,
) -> Response {
    no_content(
        may_manage_tokens(&who, &user)
            .and_then(|()| state.identity.revoke_token(who.name(), &user, &token)),
    )
}

// ─── Teams ────────────────────────────────────────────────────────────────

async fn list_teams(State(state): State<AppState>) -> Response {
    json(state.identity.load().map(|d| d.teams))
}

async fn add_team(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(team): Path<String>,
) -> Response {
    no_content(state.identity.add_team(who.name(), &team))
}

async fn remove_team(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(team): Path<String>,
) -> Response {
    no_content(state.identity.remove_team(who.name(), &team))
}

async fn add_team_member(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((team, user)): Path<(String, String)>,
) -> Response {
    no_content(
        state
            .identity
            .set_team_member(who.name(), &team, &user, true),
    )
}

async fn remove_team_member(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((team, user)): Path<(String, String)>,
) -> Response {
    no_content(
        state
            .identity
            .set_team_member(who.name(), &team, &user, false),
    )
}

// ─── Repositories ─────────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateRepoBody {
    name: String,
    #[serde(default)]
    visibility: Visibility,
}

/// `POST /api/repos`: any signed-in user; they become the owner.
pub(crate) async fn create_repo(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Json(body): Json<CreateRepoBody>,
) -> Response {
    let name = match normalize_repo_name(&body.name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    let owner = match &who {
        Principal::User { name, .. } => Some(name.as_str()),
        _ => None,
    };
    let result = async {
        repo::create_new_bare_repo(&state.config, &name).await?;
        state.identity.register_repo(who.name(), &name, owner)?;
        let git = crate::project::git::Git::open(&state.config.repo_path(&name)?)?;
        state
            .projects
            .store
            .register(&name, git.default_branch()?.as_deref())?;
        if body.visibility != Visibility::Private {
            state
                .identity
                .set_visibility(who.name(), &name, body.visibility)?;
        }
        Ok(())
    }
    .await;
    match result {
        Ok(()) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "name": name, "visibility": body.visibility })),
        )
            .into_response(),
        Err(e) => api_error(e),
    }
}

#[derive(Serialize)]
struct MemberDto {
    kind: SubjectKind,
    name: String,
    role: Role,
}

async fn list_members(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    let name = match normalize_repo_name(&name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    json(state.identity.load().map(|mut d| {
        let access = d.repos.remove(&name).unwrap_or_default();
        let row = |kind| move |(name, role)| MemberDto { kind, name, role };
        access
            .users
            .into_iter()
            .map(row(SubjectKind::User))
            .chain(access.teams.into_iter().map(row(SubjectKind::Team)))
            .collect::<Vec<_>>()
    }))
}

fn subject_kind(raw: &str) -> Result<SubjectKind> {
    match raw {
        "user" => Ok(SubjectKind::User),
        "team" => Ok(SubjectKind::Team),
        _ => Err(invalid("member kind", raw)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutMemberBody {
    role: String,
}

async fn put_member(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, kind, subject)): Path<(String, String, String)>,
    Json(body): Json<PutMemberBody>,
) -> Response {
    let role = match Role::parse(&body.role) {
        Some(role) => role,
        None => return api_error(invalid("role", &body.role)),
    };
    change_member(&state, &who, &name, &kind, &subject, Some(role))
}

async fn remove_member(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path((name, kind, subject)): Path<(String, String, String)>,
) -> Response {
    change_member(&state, &who, &name, &kind, &subject, None)
}

fn change_member(
    state: &AppState,
    who: &Principal,
    name: &str,
    kind: &str,
    subject: &str,
    role: Option<Role>,
) -> Response {
    let name = match existing_repo(state, name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    no_content(
        subject_kind(kind).and_then(|k| state.identity.set_member(who, &name, k, subject, role)),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutVisibilityBody {
    visibility: String,
}

async fn put_visibility(
    State(state): State<AppState>,
    Extension(who): Extension<Principal>,
    Path(name): Path<String>,
    Json(body): Json<PutVisibilityBody>,
) -> Response {
    let name = match existing_repo(&state, &name) {
        Ok(n) => n,
        Err(resp) => return resp,
    };
    no_content(
        Visibility::parse(&body.visibility)
            .ok_or_else(|| invalid("visibility", &body.visibility))
            .and_then(|v| state.identity.set_visibility(who.name(), &name, v)),
    )
}

/// The canonical name of a repository that is on disk: settings for one
/// that is not would wait there for whoever creates it next.
#[allow(clippy::result_large_err)]
fn existing_repo(state: &AppState, name: &str) -> std::result::Result<String, Response> {
    let name = normalize_repo_name(name)?;
    resolve_repo(&state.config, &name)?;
    Ok(name)
}

// ─── Audit ────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct AuditQuery {
    limit: Option<usize>,
}

async fn audit(State(state): State<AppState>, Query(q): Query<AuditQuery>) -> Response {
    let limit = q.limit.unwrap_or(AUDIT_DEFAULT).min(AUDIT_MAX);
    json(state.identity.audit_entries(limit))
}
