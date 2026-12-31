//! The Git LFS protocol, as `git lfs` speaks it (ADR-0033).
//!
//! | Request, under `/repos/<name>.git/info/lfs/` | |
//! |---|---|
//! | `POST objects/batch` | where to send or get a list of files |
//! | `GET`, `PUT objects/<oid>` | one file |
//! | `POST objects/verify` | whether an upload arrived |
//! | `GET`, `POST locks`, `POST locks/verify`, `POST locks/<id>/unlock` | file locks |

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::form_urlencoded;

use crate::error::{GitGitError, Result};
use crate::identity::{now_unix_ms, Decision, Principal, Role, Scope};
use crate::lfs::{check_path, is_digest, FileLock, LfsStore, Pointer, Upload};
use crate::objectstore::store::rfc3339_from_micros;
use crate::project::rules::LfsSettings;
use crate::server::access;
use crate::server::http::AppState;
use crate::server::media::send_file;

const MEDIA_TYPE: &str = "application/vnd.git-lfs+json";
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_BATCH: usize = 1000;
const LOCKS_PAGE: usize = 100;
const LOCKS_MAX: usize = 1000;

type Answer = std::result::Result<Response, Response>;

fn reply(status: StatusCode, body: &impl Serialize) -> Response {
    let mut resp = (status, axum::Json(body)).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(MEDIA_TYPE));
    resp
}

fn refuse(status: StatusCode, message: impl Into<String>) -> Response {
    let message: String = message.into();
    reply(status, &json!({ "message": message }))
}

fn sign_in() -> Response {
    let mut resp = refuse(StatusCode::UNAUTHORIZED, "authentication required");
    let how = HeaderValue::from_static(r#"Basic realm="gitgit""#);
    let headers = resp.headers_mut();
    headers.insert("lfs-authenticate", how.clone());
    headers.insert(header::WWW_AUTHENTICATE, how);
    resp
}

fn failed(error: GitGitError) -> Response {
    let full = |e: &std::io::Error| e.kind() == std::io::ErrorKind::StorageFull;
    match error {
        GitGitError::Unauthenticated => sign_in(),
        GitGitError::InvalidRequest(m) => refuse(StatusCode::UNPROCESSABLE_ENTITY, m),
        GitGitError::Forbidden(m) => refuse(StatusCode::FORBIDDEN, m),
        GitGitError::NotFound(m) => refuse(StatusCode::NOT_FOUND, m),
        GitGitError::Io(e) if full(&e) => {
            tracing::error!(error = %e, "no room for a large file");
            refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                "the server's disk is full",
            )
        }
        other => {
            tracing::error!(error = %other, "a large file request failed");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the request failed; see the server log",
            )
        }
    }
}

/// Why a file was not kept.
pub(crate) enum Refused {
    TooLarge,
    Incomplete,
    Failed(GitGitError),
}

/// Keep what a request sends.
pub(crate) async fn receive(
    mut upload: Upload,
    body: Body,
    settings: &LfsSettings,
) -> std::result::Result<Pointer, Refused> {
    let mut body = body.into_data_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|e| {
            tracing::warn!(error = %e, "a large file did not arrive in full");
            Refused::Incomplete
        })?;
        if settings.too_large(upload.size() + chunk.len() as u64) {
            return Err(Refused::TooLarge);
        }
        upload.write(&chunk).map_err(Refused::Failed)?;
    }
    // Waits for the disk, which may take a while for a film.
    tokio::task::spawn_blocking(move || upload.finish())
        .await
        .unwrap_or_else(|e| Err(GitGitError::Http(format!("upload task: {e}"))))
        .map_err(Refused::Failed)
}

/// One request, by somebody who may at least read the repository.
struct Call<'a> {
    state: &'a AppState,
    who: Principal,
    repo: &'a str,
    store: LfsStore,
    settings: LfsSettings,
    headers: HeaderMap,
}

pub(crate) async fn handle(state: &AppState, name: &str, rest: &str, request: Request) -> Response {
    match route(state, name, rest, request).await {
        Ok(resp) | Err(resp) => resp,
    }
}

#[allow(clippy::result_large_err)]
async fn route(state: &AppState, name: &str, rest: &str, request: Request) -> Answer {
    let repo = name.strip_suffix(".git").unwrap_or(name);
    let who = access::authenticate(state, request.headers()).map_err(failed)?;
    let missing = || {
        refuse(
            StatusCode::NOT_FOUND,
            format!("repository {name} not found"),
        )
    };
    may(state, &who, repo, Role::Reporter, Scope::ReadRepository)?;
    // Only now, so that a private repository and a missing one look alike.
    let path = state.config.repo_path(name).map_err(|_| missing())?;
    if !path.join("HEAD").is_file() {
        return Err(missing());
    }
    let settings = state.projects.store.settings(repo).map_err(failed)?.lfs;
    if !settings.enabled {
        let m = "Git LFS is turned off for this repository";
        return Err(refuse(StatusCode::NOT_FOUND, m));
    }
    let call = Call {
        state,
        who,
        repo,
        store: state.projects.store.lfs(repo).map_err(failed)?,
        settings,
        headers: request.headers().clone(),
    };
    let parts: Vec<&str> = rest.split('/').collect();
    let method = request.method().as_str().to_string();
    match (method.as_str(), parts.as_slice()) {
        ("POST", ["objects", "batch"]) => call.batch(read(request).await?),
        ("POST", ["objects", "verify"]) => call.verify(&read(request).await?),
        ("GET" | "HEAD", ["objects", oid]) => call.download(oid).await,
        ("PUT", ["objects", oid]) => call.upload(oid, request.into_body()).await,
        ("GET", ["locks"]) => call.list_locks(request.uri().query().unwrap_or_default()),
        ("POST", ["locks"]) => call.lock(read(request).await?).await,
        ("POST", ["locks", "verify"]) => call.verify_locks(&read(request).await?),
        ("POST", ["locks", id, "unlock"]) => {
            let body: Unlock = read(request).await?;
            call.unlock(id, body.force)
        }
        _ => Err(refuse(StatusCode::NOT_FOUND, "no such address")),
    }
}

#[allow(clippy::result_large_err)]
fn may(
    state: &AppState,
    who: &Principal,
    repo: &str,
    role: Role,
    scope: Scope,
) -> std::result::Result<(), Response> {
    match access::decide(state, who, repo, role, scope).map_err(failed)? {
        Decision::Allow => Ok(()),
        Decision::Authenticate => Err(sign_in()),
        Decision::Hidden => {
            let m = format!("repository {repo} not found");
            Err(refuse(StatusCode::NOT_FOUND, m))
        }
        Decision::Forbidden => {
            let m = format!("`{}` may not do this in {repo}", who.name());
            Err(refuse(StatusCode::FORBIDDEN, m))
        }
    }
}

#[allow(clippy::result_large_err)]
async fn read<T: serde::de::DeserializeOwned>(
    request: Request,
) -> std::result::Result<T, Response> {
    let raw = axum::body::to_bytes(request.into_body(), MAX_JSON_BYTES)
        .await
        .map_err(|_| refuse(StatusCode::PAYLOAD_TOO_LARGE, "the request is too long"))?;
    serde_json::from_slice(&raw)
        .map_err(|e| refuse(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()))
}

#[derive(Deserialize)]
struct Batch {
    operation: String,
    #[serde(default)]
    objects: Vec<Object>,
    hash_algo: Option<String>,
}

#[derive(Deserialize)]
struct Object {
    oid: String,
    size: u64,
}

#[derive(Deserialize)]
struct NewLock {
    path: String,
}

#[derive(Deserialize)]
struct Unlock {
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
struct Page {
    cursor: Option<String>,
    limit: Option<usize>,
}

impl Call<'_> {
    #[allow(clippy::result_large_err)]
    fn need_write(&self) -> std::result::Result<(), Response> {
        may(
            self.state,
            &self.who,
            self.repo,
            Role::Developer,
            Scope::WriteRepository,
        )
    }

    /// The address the client itself used for this repository. It goes back
    /// to nobody but the client that sent it.
    fn base(&self) -> String {
        let text = |name: &str| self.headers.get(name).and_then(|v| v.to_str().ok());
        let scheme = match text("x-forwarded-proto") {
            Some(p) if p.eq_ignore_ascii_case("https") => "https",
            _ => "http",
        };
        let host = text("host").unwrap_or(&self.state.config.bind);
        format!("{scheme}://{host}/repos/{}.git/info/lfs", self.repo)
    }

    #[allow(clippy::result_large_err)]
    fn batch(&self, batch: Batch) -> Answer {
        let upload = match batch.operation.as_str() {
            "upload" => true,
            "download" => false,
            other => {
                let m = format!("unknown operation {other:?}");
                return Err(refuse(StatusCode::UNPROCESSABLE_ENTITY, m));
            }
        };
        if upload {
            self.need_write()?;
        }
        if batch.hash_algo.is_some_and(|a| a != "sha256") {
            return Err(refuse(StatusCode::CONFLICT, "only sha256 is supported"));
        }
        if batch.objects.len() > MAX_BATCH {
            let m = format!("at most {MAX_BATCH} files at once");
            return Err(refuse(StatusCode::PAYLOAD_TOO_LARGE, m));
        }
        let base = self.base();
        let objects: Result<Vec<Value>> = batch
            .objects
            .iter()
            .map(|o| self.plan(o, upload, &base))
            .collect();
        let objects = objects.map_err(failed)?;
        let body = json!({ "transfer": "basic", "objects": objects, "hash_algo": "sha256" });
        Ok(reply(StatusCode::OK, &body))
    }

    /// What the client should do about one file.
    fn plan(&self, o: &Object, upload: bool, base: &str) -> Result<Value> {
        let error = |code: u16, message: String| json!({ "oid": o.oid, "size": o.size, "error": { "code": code, "message": message } });
        if !is_digest(&o.oid) {
            return Ok(error(422, "the id is not a SHA-256".into()));
        }
        let href = format!("{base}/objects/{}", o.oid);
        let stored = match upload {
            true => self.store.reuse(&o.oid, o.size)?,
            false => self.store.size(&o.oid)?,
        };
        let actions = match (upload, stored) {
            (false, None) => {
                return Ok(error(404, "this server does not have the file".into()));
            }
            (_, Some(size)) if size != o.size => {
                return Ok(error(422, format!("the file has {size} bytes")));
            }
            (false, Some(_)) => json!({ "download": { "href": href } }),
            (true, Some(_)) => return Ok(json!({ "oid": o.oid, "size": o.size })),
            (true, None) if self.settings.too_large(o.size) => {
                let m = format!("larger than {} MB", self.settings.max_file_size_mb);
                return Ok(error(422, m));
            }
            (true, None) => json!({
                "upload": { "href": href },
                "verify": { "href": format!("{base}/objects/verify") },
            }),
        };
        Ok(json!({ "oid": o.oid, "size": o.size, "actions": actions }))
    }

    #[allow(clippy::result_large_err)]
    fn verify(&self, o: &Object) -> Answer {
        self.need_write()?;
        match self.store.size(&o.oid).map_err(failed)? {
            Some(size) if size == o.size => Ok(reply(StatusCode::OK, &json!({}))),
            Some(size) => {
                let m = format!("the file has {size} bytes, not {}", o.size);
                Err(refuse(StatusCode::UNPROCESSABLE_ENTITY, m))
            }
            None => Err(refuse(StatusCode::NOT_FOUND, "the file did not arrive")),
        }
    }

    #[allow(clippy::result_large_err)]
    async fn download(&self, oid: &str) -> Answer {
        let path = self.store.path(oid).map_err(failed)?;
        match send_file(&path, &self.headers).await {
            Ok(mut resp) => {
                resp.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/octet-stream"),
                );
                Ok(resp)
            }
            Err(GitGitError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                let m = "this server does not have the file";
                Err(refuse(StatusCode::NOT_FOUND, m))
            }
            Err(e) => Err(failed(e)),
        }
    }

    #[allow(clippy::result_large_err)]
    async fn upload(&self, oid: &str, body: Body) -> Answer {
        self.need_write()?;
        let too_large = || {
            let m = format!("larger than {} MB", self.settings.max_file_size_mb);
            refuse(StatusCode::PAYLOAD_TOO_LARGE, m)
        };
        let announced = self
            .headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        if announced.is_some_and(|n| self.settings.too_large(n)) {
            return Err(too_large());
        }
        let upload = self.store.upload(oid).map_err(failed)?;
        match receive(upload, body, &self.settings).await {
            Ok(_) => Ok(StatusCode::OK.into_response()),
            Err(Refused::TooLarge) => Err(too_large()),
            Err(Refused::Incomplete) => {
                Err(refuse(StatusCode::BAD_REQUEST, "the file is incomplete"))
            }
            Err(Refused::Failed(e)) => Err(failed(e)),
        }
    }

    // ─── Locks ────────────────────────────────────────────────────────

    #[allow(clippy::result_large_err)]
    fn list_locks(&self, query: &str) -> Answer {
        let mut locks = self.store.locks().map_err(failed)?;
        let mut page = Page {
            cursor: None,
            limit: None,
        };
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "path" => locks.retain(|l| l.path == value),
                "id" => locks.retain(|l| l.id == value),
                "cursor" if !value.is_empty() => page.cursor = Some(value.into_owned()),
                "limit" => page.limit = value.parse().ok(),
                _ => {}
            }
        }
        let (locks, next) = page.of(locks);
        let locks: Vec<Value> = locks.iter().map(show).collect();
        let body = json!({ "locks": locks, "next_cursor": next });
        Ok(reply(StatusCode::OK, &body))
    }

    #[allow(clippy::result_large_err)]
    fn verify_locks(&self, page: &Page) -> Answer {
        self.need_write()?;
        let (locks, next) = page.of(self.store.locks().map_err(failed)?);
        let (ours, theirs): (Vec<&FileLock>, Vec<&FileLock>) =
            locks.iter().partition(|l| l.owner == self.who.name());
        let show_all = |l: Vec<&FileLock>| l.into_iter().map(show).collect::<Vec<_>>();
        let body =
            json!({ "ours": show_all(ours), "theirs": show_all(theirs), "next_cursor": next });
        Ok(reply(StatusCode::OK, &body))
    }

    #[allow(clippy::result_large_err)]
    async fn lock(&self, new: NewLock) -> Answer {
        self.need_write()?;
        let (state, who, repo) = (self.state.clone(), self.who.clone(), self.repo.to_string());
        // It may wait for a push, which needs the async threads to finish.
        let done = tokio::task::spawn_blocking(move || lock_file(&state, &who, &repo, &new.path))
            .await
            .unwrap_or_else(|e| Err(GitGitError::Http(format!("lock task: {e}"))));
        match done.map_err(failed)? {
            Ok(lock) => Ok(reply(StatusCode::CREATED, &json!({ "lock": show(&lock) }))),
            Err(held) => {
                let m = format!("already locked by {}", held.owner);
                let body = json!({ "lock": show(&held), "message": m });
                Ok(reply(StatusCode::CONFLICT, &body))
            }
        }
    }

    #[allow(clippy::result_large_err)]
    fn unlock(&self, id: &str, force: bool) -> Answer {
        self.need_write()?;
        let lock = unlock_file(self.state, &self.who, self.repo, id, force).map_err(failed)?;
        Ok(reply(StatusCode::OK, &json!({ "lock": show(&lock) })))
    }
}

impl Page {
    /// A cursor is the id of the first lock of the next page.
    fn of(&self, mut locks: Vec<FileLock>) -> (Vec<FileLock>, Option<String>) {
        if let Some(cursor) = &self.cursor {
            let at = locks.iter().position(|l| l.id == *cursor);
            locks.drain(..at.unwrap_or(locks.len()));
        }
        let limit = self.limit.unwrap_or(LOCKS_PAGE).clamp(1, LOCKS_MAX);
        let next = locks.get(limit).map(|l| l.id.clone());
        locks.truncate(limit);
        (locks, next)
    }
}

fn show(lock: &FileLock) -> Value {
    json!({
        "id": lock.id,
        "path": lock.path,
        "locked_at": rfc3339_from_micros(lock.locked_at * 1000),
        "owner": { "name": lock.owner },
    })
}

/// Lock a path. This can wait for a push, so not on an async thread. The
/// inner `Err` is the lock that is already there.
pub(crate) fn lock_file(
    state: &AppState,
    who: &Principal,
    repo: &str,
    path: &str,
) -> Result<std::result::Result<FileLock, FileLock>> {
    check_path(path)?;
    let projects = &state.projects.store;
    // A push that was checked before this lock existed finishes first.
    let _no_pushes = projects.no_pushes(repo)?;
    let _held = projects.lock(repo)?;
    let store = projects.lfs(repo)?;
    let mut locks = store.locks()?;
    if let Some(held) = locks.iter().find(|l| l.path == path) {
        return Ok(Err(held.clone()));
    }
    let lock = FileLock {
        id: uuid::Uuid::new_v4().simple().to_string(),
        path: path.to_string(),
        owner: who.name().to_string(),
        locked_at: now_unix_ms(),
    };
    locks.push(lock.clone());
    state.identity.audit(who.name(), "lfs.lock", repo, path)?;
    store.save_locks(&locks)?;
    Ok(Ok(lock))
}

/// Remove a lock. Somebody else's needs `force` and the maintainer role.
pub(crate) fn unlock_file(
    state: &AppState,
    who: &Principal,
    repo: &str,
    id: &str,
    force: bool,
) -> Result<FileLock> {
    let projects = &state.projects.store;
    let directory = crate::project::directory_for(&state.identity, who)?;
    let _held = projects.lock(repo)?;
    let store = projects.lfs(repo)?;
    let mut locks = store.locks()?;
    let at = locks
        .iter()
        .position(|l| l.id == id)
        .ok_or_else(|| GitGitError::NotFound(format!("lock {id}")))?;
    let lock = locks.remove(at);
    if lock.owner != who.name() {
        if !force {
            return Err(GitGitError::Forbidden(format!(
                "`{}` is locked by `{}`",
                lock.path, lock.owner
            )));
        }
        if directory.effective_role(who, repo) < Some(Role::Maintainer) {
            return Err(GitGitError::Forbidden(
                "only a maintainer may remove somebody else's lock".into(),
            ));
        }
    }
    let detail = format!("{} of {}", lock.path, lock.owner);
    state
        .identity
        .audit(who.name(), "lfs.unlock", repo, &detail)?;
    store.save_locks(&locks)?;
    Ok(lock)
}
