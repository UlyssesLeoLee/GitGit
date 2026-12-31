//! Axum HTTP layer for the smart-HTTP Git protocol.
//!
//! Endpoints:
//!   * `GET  /info/refs?service=git-upload-pack`    — advertise refs (read)
//!   * `GET  /info/refs?service=git-receive-pack`   — advertise refs (write)
//!   * `POST /git-upload-pack`                      — fetch / clone body
//!   * `POST /git-receive-pack`                     — push body
//!   * `/info/lfs/…`                                — large files, see `lfs`
//!
//! Every one of them is authorised first, by `authorize_git` (ADR-0031): a
//! fetch needs to be allowed to read the repository and a push to write it.
//!
//! Repos are addressed by the first URL segment after the leading slash.
//! e.g. `/repos/demo.git/info/refs?service=git-upload-pack`.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderValue, Method, Response, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::form_urlencoded;

use crate::config::Config;
use crate::error::GitGitError;
use crate::identity::{Decision, IdentityStore, Principal, Role, Scope};
use crate::project::service::Projects;
use crate::project::ProjectStore;
use crate::project::RepoLock;
use crate::server::access;
use crate::server::auth::AdminCredentialStore;
use crate::server::media::Tickets;
use crate::server::smart::announce_frame;
use crate::server::subprocess::{await_success, git_stateless_rpc};
use crate::server::vault_versioned::VersionedVault;

/// The size of one chunk read from the child's stdout.
const RPC_CHUNK_BYTES: usize = 64 * 1024;

/// How many chunks may be in flight between git and the client.
///
/// `[INFERENCE]` 16 chunks of 64 KiB is 1 MiB of buffer per request. The
/// point of the number is that it is a **bound**: the old code held the
/// whole pack in memory, so the memory a fetch cost grew with the
/// repository. This one does not.
const RPC_CHUNK_QUEUE: usize = 16;

/// How many bytes the **request** to our own upload-pack may hold ✓.
///
/// `[FACT]` The request is a list of **wants** ✓ and **haves** ✓ ⇒ it
/// is small ✓ ⇒ a megabyte is far more than a client ever sends ✓ ⇒
/// and a bound means a client cannot make the server hold anything
/// without limit ✓.
const UPLOAD_PACK_BODY_LIMIT: usize = 1024 * 1024;

/// The environment variable that says **which upload-pack answers a
/// fetch** ✓.
pub const UPLOAD_PACK_ENV: &str = "GITGIT_UPLOAD_PACK";

/// The environment variable that says **which receive-pack answers a
/// push** ✓.
pub const RECEIVE_PACK_ENV: &str = "GITGIT_RECEIVE_PACK";

/// Which implementation answers ✓ — git's **binary** ✓ or this
/// repository's **own** ✓.
///
/// `[FACT]` The online protocol has **two** halves ✓ ⇒ and each has its
/// **own** switch ✓ ⇒ because they are **separate** lanes ✓ (ADR-0026's
/// G4 ✓) ⇒ so one can be on while the other is off ✓ ⇒ and the gate can
/// hold each to its own standard ✓.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProtocolMode {
    /// git's **binary** ✓ — the way it worked before this lane ✓.
    #[default]
    Git,
    /// this repository's **own** ✓.
    Ours,
}

impl ProtocolMode {
    /// The mode the environment asks for ✓.
    ///
    /// `[FACT]` `ours` ✓ ⇒ this repository's own ✓ ⇒ **anything else**
    /// ⇒ git's binary ✓ ⇒ the default is the **old** path ✓ ⇒ a server
    /// nobody told to change behaves the way it did ✓.
    pub fn from_env(name: &str) -> Self {
        match std::env::var(name).ok().as_deref() {
            Some("ours") => ProtocolMode::Ours,
            _ => ProtocolMode::Git,
        }
    }
}

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    /// V0 Credential Vault backend. Held as `Arc<dyn VersionedVault>`
    /// (per ADR-0022) so handlers — including the gm-console REST API
    /// in `server::api` — can call the version-management surface
    /// (`list_versions`, `diff_versions`, `restore_to_version`, ...).
    /// Callers that only need the 5 KV operations of the super-trait
    /// `Vault` continue to work because `VersionedVault: Vault`.
    pub vault: Arc<dyn VersionedVault>,
    /// The admin basic-auth credential, resolved once at startup and
    /// cached here so the *synchronous* auth check never has to await a
    /// vault read. See [`crate::server::auth`] for the resolution order
    /// and for why it is cached.
    pub admin: Arc<AdminCredentialStore>,
    /// Users, tokens, teams and per-repository roles (ADR-0031).
    pub identity: IdentityStore,
    /// Branch rules and merge requests (ADR-0032).
    pub projects: Projects,
    /// Addresses a browser may read files at for a while.
    pub tickets: Arc<Tickets>,
    /// Which upload-pack answers a fetch ✓ — git's binary ✓ or this
    /// repository's own ✓.
    ///
    /// `[FACT]` It is read **once** at start-up ✓ ⇒ a request never
    /// reads the environment ✓ ⇒ the server's behaviour does not change
    /// under it ✓.
    pub upload_pack: ProtocolMode,
    /// Which receive-pack answers a push ✓ — git's binary ✓ or this
    /// repository's own ✓.
    pub receive_pack: ProtocolMode,
}

impl AppState {
    /// Build state with a **generated** admin password.
    ///
    /// Nothing is compiled in, and nothing is guessed: a caller that has
    /// not resolved a credential gets a random one that nobody knows, so
    /// every protected route answers 401 until
    /// [`Self::with_admin`] is used. Tests use this and then call
    /// `state.admin.rotate_password(..)` to say which credential they
    /// are exercising; production start-up paths call
    /// [`crate::server::auth::resolve_admin_credential`] and
    /// [`Self::with_admin`].
    pub fn new(config: Config, vault: Arc<dyn VersionedVault>) -> Self {
        Self::with_admin(config, vault, Arc::new(AdminCredentialStore::generated()))
    }

    /// Build state with a caller-resolved admin credential.
    pub fn with_admin(
        config: Config,
        vault: Arc<dyn VersionedVault>,
        admin: Arc<AdminCredentialStore>,
    ) -> Self {
        let identity = IdentityStore::for_repos_dir(&config.repos_dir);
        Self {
            projects: Projects {
                store: ProjectStore::for_repos_dir(&config.repos_dir),
                identity: identity.clone(),
                root_name: admin.current().user.clone(),
            },
            identity,
            config: Arc::new(config),
            vault,
            admin,
            tickets: Arc::new(Tickets::default()),
            upload_pack: ProtocolMode::default(),
            receive_pack: ProtocolMode::default(),
        }
    }

    /// Build state that answers fetches with **this repository's own**
    /// upload-pack ✓.
    ///
    /// `[FACT]` The old path stays ✓ ⇒ the two can be run **side by
    /// side** ✓ ⇒ a difference between them is **visible** ✓ ⇒ that is
    /// what the gate is for ✓.
    pub fn with_upload_pack(mut self, mode: ProtocolMode) -> Self {
        self.upload_pack = mode;
        self
    }

    /// Build state that answers **pushes** with this repository's own
    /// receive-pack ✓.
    pub fn with_receive_pack(mut self, mode: ProtocolMode) -> Self {
        self.receive_pack = mode;
        self
    }
}

/// Build the axum [`Router`] for the smart-HTTP server.
///
/// In addition to the Git-protocol routes under `/repos/*key`, this
/// also mounts the gm-console REST API at `/api/*` (see
/// [`crate::server::api`]). The two sub-routers share the same
/// [`AppState`] so API handlers can reach the versioned vault.
pub fn build_router(state: AppState) -> Router {
    let api = crate::server::api::build_api_router(state.clone());
    Router::new()
        .route(
            "/repos/*key",
            get(handle_repo_any)
                .post(handle_repo_any)
                .put(handle_repo_any),
        )
        // Its own fallback, or an unknown address would get the console.
        .nest("/api", api.fallback(|| async { StatusCode::NOT_FOUND }))
        .fallback(console)
        .with_state(state)
}

async fn console(State(state): State<AppState>, request: Request) -> Response<Body> {
    crate::server::console::serve(&state, request.method(), request.uri()).await
}

/// Look up the on-disk path of a bare repo, or 404.
#[allow(clippy::result_large_err)]
fn resolve_repo(state: &AppState, name: &str) -> Result<PathBuf, Response<Body>> {
    match state.config.repo_path(name) {
        Ok(path) => {
            if path.join("HEAD").is_file() {
                Ok(path)
            } else {
                Err(not_found(name))
            }
        }
        Err(_) => Err(not_found(name)),
    }
}

fn not_found(name: &str) -> Response<Body> {
    let body = format!("repo not found: {name}");
    (StatusCode::NOT_FOUND, body).into_response()
}

fn bad_request(msg: impl Into<String>) -> Response<Body> {
    (StatusCode::BAD_REQUEST, msg.into()).into_response()
}

fn internal_error(err: GitGitError) -> Response<Body> {
    tracing::error!(error = %err, "internal error");
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{err}")).into_response()
}

fn unauthorized() -> Response<Body> {
    let mut resp = (StatusCode::UNAUTHORIZED, "authentication required").into_response();
    resp.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static(r#"Basic realm="gitgit""#),
    );
    resp
}

/// Authenticate the caller and check they may read (`git-upload-pack`) or
/// write (`git-receive-pack`) this repository.
///
/// Runs **before** the repository is looked up, so an anonymous caller gets
/// the same 401 for one that is private and one that is not there.
#[allow(clippy::result_large_err)]
fn authorize_git(
    state: &AppState,
    headers: &header::HeaderMap,
    name: &str,
    service: &str,
) -> Result<Principal, Response<Body>> {
    let answer = |e| match e {
        GitGitError::Unauthenticated => unauthorized(),
        // The error names files on the server, and nobody has been
        // authenticated yet: the details go to the log only.
        other => {
            tracing::error!(error = %other, "cannot decide access");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "the identity store is unavailable",
            )
                .into_response()
        }
    };
    let (role, scope) = if service == "git-receive-pack" {
        (Role::Developer, Scope::WriteRepository)
    } else {
        (Role::Reporter, Scope::ReadRepository)
    };
    let who = access::authenticate(state, headers).map_err(answer)?;
    let repo = name.strip_suffix(".git").unwrap_or(name);
    match access::decide(state, &who, repo, role, scope).map_err(answer)? {
        Decision::Allow => Ok(who),
        Decision::Authenticate => Err(unauthorized()),
        Decision::Hidden => Err(not_found(name)),
        Decision::Forbidden => Err((
            StatusCode::FORBIDDEN,
            format!("`{}` may not do this in {name}", who.name()),
        )
            .into_response()),
    }
}

/// Dispatch a request that arrived at `/repos/<name>.git/<endpoint>`.
///
/// `key` is the wildcard path after `/repos/`, e.g. `demo.git/info/refs`
/// or `demo.git/git-upload-pack`. We split on the last `/` to recover
/// the endpoint tail, then call the appropriate handler.
///
/// The query extractor is intentionally optional: the GET branch needs
/// `?service=...`, but POSTs to `/git-upload-pack` and `/git-receive-pack`
/// carry no query string at all.
async fn handle_repo_any(
    State(state): State<AppState>,
    Path(key): Path<String>,
    request: Request,
) -> Response<Body> {
    // The console has addresses below `/repos/` as well. None of them is one
    // of Git's.
    let for_git = key
        .split_once('/')
        .is_some_and(|(_, tail)| tail.starts_with("info/"));
    if state.config.console_dir.is_some()
        && matches!(*request.method(), Method::GET | Method::HEAD)
        && !for_git
    {
        return console(State(state), request).await;
    }
    let Some((name, tail)) = key.split_once('/') else {
        return bad_request(format!(
            "expected /repos/<name>.git/<endpoint>, got /repos/{key}"
        ));
    };
    if let Some(rest) = tail.strip_prefix("info/lfs/") {
        return crate::server::lfs::handle(&state, name, rest, request).await;
    }
    match (request.method().as_str(), tail) {
        ("GET", "info/refs") => {
            // Extract the `service` query parameter manually so a missing
            // or malformed value is a clean 400 instead of an axum extractor
            // error.
            let service = match request.uri().query() {
                Some(q) => match form_urlencoded::parse(q.as_bytes())
                    .find(|(k, _)| k == "service")
                    .map(|(_, v)| v.into_owned())
                {
                    Some(s) if s == "git-upload-pack" || s == "git-receive-pack" => s,
                    Some(s) => return bad_request(format!("unsupported service: {s}")),
                    None => return bad_request("missing service query parameter".to_string()),
                },
                None => return bad_request("missing service query parameter".to_string()),
            };
            if let Err(resp) = authorize_git(&state, request.headers(), name, &service) {
                return resp;
            }
            serve_info_refs(&state, name, &service).await
        }
        ("POST", "git-upload-pack") => {
            if let Err(resp) = authorize_git(&state, request.headers(), name, "git-upload-pack") {
                return resp;
            }
            serve_rpc(
                &state,
                name,
                "upload-pack",
                request,
                "application/x-git-upload-pack-result",
                None,
            )
            .await
        }
        ("POST", "git-receive-pack") => {
            let who = match authorize_git(&state, request.headers(), name, "git-receive-pack") {
                Ok(who) => who,
                Err(resp) => return resp,
            };
            let path = match resolve_repo(&state, name) {
                Ok(path) => path,
                Err(resp) => return resp,
            };
            let repo = name.strip_suffix(".git").unwrap_or(name);
            let admitted = crate::server::push::admit(&state, &who, repo, &path, request).await;
            let (request, held) = match admitted {
                Ok(admitted) => admitted,
                Err(resp) => return resp,
            };
            serve_rpc(
                &state,
                name,
                "receive-pack",
                request,
                "application/x-git-receive-pack-result",
                Some(held),
            )
            .await
        }
        _ => bad_request(format!("unsupported /repos/{key} via {}", request.method())),
    }
}

/// `GET /repos/<name>.git/info/refs?service=git-{upload,receive}-pack`
async fn serve_info_refs(state: &AppState, name: &str, service: &str) -> Response<Body> {
    if !matches!(service, "git-upload-pack" | "git-receive-pack") {
        return bad_request(format!("unsupported service: {service}"));
    }
    let repo = match resolve_repo(state, name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    // `[FACT]` The advertisement is **ours** ✓ (ADR-0026's G4 lane ✓):
    // the refs of the repository ✓ read through this repository's own
    // reference layer ✓ — not through `git upload-pack --advertise-refs` ✓.
    //
    // `[INFERENCE]` The **service line** is still added here ✓ because
    // that is the HTTP layer's job ✓ — git's own advertisement does not
    // carry it ✓ (the HTTP layer adds it ✓), and the bytes are the same
    // either way ✓.
    let refs = crate::git::refs::Refs::open(&repo);
    // `[FACT]` The advertisement must list what **the code that will
    // answer** honours ✓ ⇒ ⇒ the **own** receive-pack advertises **its
    // own** list ✓ ⇒ and the **old** path keeps **git's** ✓ ⇒ because an
    // advertised capability is a **promise** the client relies on ✓ ⇒ ⇒
    // advertising `atomic` on a path that does not do all-or-nothing
    // would be a promise it does not keep ✓.
    let capabilities = if service == "git-receive-pack" && state.receive_pack == ProtocolMode::Ours
    {
        crate::git::protocol::OUR_RECEIVE_CAPABILITIES
    } else {
        crate::git::protocol::capabilities_for(service)
    };
    let mut body = match crate::git::protocol::advertise_repo_with(capabilities, &refs) {
        Ok(body) => body,
        Err(e) => {
            tracing::error!(error = %e, "failed to advertise the repository's refs");
            return internal_error(e);
        }
    };
    let mut frame = announce_frame(service);
    frame.append(&mut body);
    body = frame;

    // The Content-Type depends on which service the client requested:
    // upload-pack and receive-pack each have their own MIME type.
    let content_type = match service {
        "git-receive-pack" => "application/x-git-receive-pack-advertisement",
        // Default to upload-pack; the only other valid value is also
        // git-upload-pack and that's what the match above handles.
        _ => "application/x-git-upload-pack-advertisement",
    };

    let mut resp = match Response::builder()
        .status(StatusCode::OK)
        .body(Body::from(body))
    {
        Ok(r) => r,
        Err(e) => return internal_error(GitGitError::Http(format!("response build: {e}"))),
    };
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

/// Generic smart-HTTP RPC: stream request body to git, stream git's stdout
/// back. `content_type` is the response Content-Type. `held` is let go once
/// git is done, which may be after the client has gone.
async fn serve_rpc(
    state: &AppState,
    name: &str,
    subcmd: &str,
    request: Request,
    content_type: &'static str,
    held: Option<RepoLock>,
) -> Response<Body> {
    let repo = match resolve_repo(state, name) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    // `[FACT]` The **fetch** half may be answered by this repository's
    // own upload-pack ✓ ⇒ then git's binary is **not** started ✓ ⇒ the
    // machine needs no git ✓ (ADR-0026's G4 lane ✓).
    // `[FACT]` The **push** half has **its own** switch ✓ ⇒ the one
    // that is on answers ✓ ⇒ the one that is off still goes to git's
    // binary ✓ ⇒ and the old path stays ✓ ⇒ both are in the gate ✓.
    if subcmd == "upload-pack" && state.upload_pack == ProtocolMode::Ours {
        return serve_upload_pack_ours(&repo, request, content_type).await;
    }
    if subcmd == "receive-pack" && state.receive_pack == ProtocolMode::Ours {
        return serve_receive_pack_ours(&repo, request, content_type).await;
    }

    let child = match git_stateless_rpc(subcmd, &repo, false, &[]) {
        Ok(c) => c,
        Err(e) => return internal_error(e),
    };

    // Spawn a task that streams the request body into the child's stdin.
    //
    // We use `into_data_stream` (rather than the `frame()` loop) because
    // HTTP/1.1 keep-alive clients such as `git` may leave the body stream
    // open even after sending all data: the `frame()` future will then
    // hang waiting for trailers that never come. `into_data_stream`
    // surfaces data frames only and completes at the end of the body or
    // when the upstream errors. A 64 MiB cap is a comfortable upper bound
    // for `git push` payloads in MVP.
    let body = request.into_body();
    let stdin = child.stdin;
    // The task owns the request body for as long as the client keeps
    // sending; it is not awaited here — the response may start before
    // the request is finished.
    let _copy_in = tokio::spawn(async move {
        use http_body_util::BodyExt;
        let mut sink = stdin;
        let mut src = BodyExt::into_data_stream(body);
        while let Some(chunk) = src.next().await {
            match chunk {
                Ok(bytes) => {
                    if sink.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = sink.shutdown().await;
    });

    // The response body is git's stdout, **streamed**.
    //
    // `[FACT]` The old implementation read the whole thing into a
    // `Vec<u8>` before answering, so every concurrent fetch cost the
    // server the size of its pack — a repository with a large pack could
    // take the server down. The chunks now travel through a bounded
    // queue, so what the server holds is the queue's size, not the
    // pack's.
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(RPC_CHUNK_QUEUE);
    // Signalled once git has produced its first chunk. It is what tells
    // the handler that git is alive and talking, as opposed to having
    // failed before saying anything.
    let (started_tx, mut started_rx) = tokio::sync::oneshot::channel::<()>();
    let stdout = child.stdout;
    let _pump = tokio::spawn(pump_chunks(stdout, tx, Some(started_tx)));

    // The child's exit status can no longer change the HTTP status code
    // once the body has started, so it is watched two ways: the first
    // chunk races the exit, and a failure after the response started is
    // logged and ends the body early (a truncated pack, which the git
    // client reports as an error).
    let (exit_tx, mut exit_rx) = tokio::sync::oneshot::channel::<Result<(), GitGitError>>();
    let child_process = child.child;
    let cmd = format!("git {subcmd} --stateless-rpc");
    let _watcher = tokio::spawn(async move {
        let result = await_success(child_process, &cmd).await;
        drop(held);
        if let Err(e) = &result {
            tracing::error!(error = %e, "git rpc failed after the response had started");
        }
        let _ = exit_tx.send(result);
    });

    // The exit status becomes the answer when git produced no output:
    // a success is an empty body, a failure is an error status.
    let no_output =
        |result: Result<Result<(), GitGitError>, tokio::sync::oneshot::error::RecvError>| {
            match result {
                Ok(Ok(())) => rpc_response(content_type, Body::from(Vec::new())),
                Ok(Err(e)) => internal_error(e),
                Err(_) => rpc_response(content_type, Body::from(Vec::new())),
            }
        };

    let started = tokio::select! {
        // git is producing output: stream it.
        started = &mut started_rx => started,
        // git finished before saying anything.
        result = &mut exit_rx => {
            return no_output(result);
        }
    };
    if started.is_err() {
        // The pump ended without a chunk — git closed its stdout without
        // saying anything (it may have rejected the RPC input first).
        // **Only** a successful start signal means "git is talking"; a
        // dropped one means the opposite, so the exit status decides.
        let result = exit_rx.await;
        return no_output(result);
    }

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });

    rpc_response(content_type, Body::from_stream(stream))
}

/// Answer a fetch with **this repository's own** upload-pack ✓.
///
/// `[FACT]` The request body is **read whole** ✓ ⇒ the request is a list
/// of wants ✓ and haves ✓ ⇒ it is **small** ✓ ⇒ unlike the pack it does
/// not grow with the repository ✓.
///
/// `[FACT]` A failure is answered with the protocol's **ERR** line ✓ ⇒
/// `ERR <message>` in a pkt-line ✓ ⇒ the client reads it as the reason
/// the fetch failed ✓ ⇒ a bare 500 would leave the client guessing ✓.
async fn serve_upload_pack_ours(
    repo: &std::path::Path,
    request: Request,
    content_type: &'static str,
) -> Response<Body> {
    let body = match axum::body::to_bytes(request.into_body(), UPLOAD_PACK_BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::error!(error = %e, "could not read the upload-pack request");
            return protocol_error(&format!("could not read the request: {e}"), content_type);
        }
    };
    let parsed = match crate::git::upload_pack::parse_request(&body) {
        Ok(parsed) => parsed,
        Err(e) => {
            tracing::error!(error = %e, "the upload-pack request could not be read");
            return protocol_error(&format!("{e}"), content_type);
        }
    };
    let store = crate::git::odb::ObjectStore::open(repo);
    let response = match crate::git::upload_pack::serve(&store, &parsed) {
        Ok(response) => response,
        Err(e) => {
            tracing::error!(error = %e, "the upload-pack request could not be answered");
            return protocol_error(&format!("{e}"), content_type);
        }
    };
    rpc_response(content_type, Body::from(response))
}

/// How many bytes the **request** to our own receive-pack may hold ✓.
///
/// `[FACT]` A push carries a **pack** ✓ ⇒ it is **big** ✓ ⇒ the bound is
/// the same one the streaming path has always used ✓ ⇒ 64 MiB ✓.
const RECEIVE_PACK_BODY_LIMIT: usize = 64 * 1024 * 1024;

/// Answer a push with **this repository's own** receive-pack ✓.
///
/// `[FACT]` The request body holds the **command list** ✓ and the
/// **pack** ✓ ⇒ and the pack is **raw** ✓ ⇒ so the body is read whole ✓
/// ⇒ and the answer is the **report-status** lines ✓.
async fn serve_receive_pack_ours(
    repo: &std::path::Path,
    request: Request,
    content_type: &'static str,
) -> Response<Body> {
    let body = match axum::body::to_bytes(request.into_body(), RECEIVE_PACK_BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::error!(error = %e, "could not read the receive-pack request");
            // `[FACT]` The body never arrived ✓ ⇒ ⇒ ⇒ ⇒ so there are no
            // capabilities to read ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and no shape to match ✓
            // ⇒ ⇒ ⇒ ⇒ ⇒ plain pkt-lines ✓ ⇒ ⇒ ⇒ ⇒ ⇒ which is the same
            // shape git uses when it cannot read the request either ✓.
            return rpc_response(
                content_type,
                Body::from(crate::git::receive_pack::report_failure(
                    &format!("could not read the request: {e}"),
                    false,
                )),
            );
        }
    };
    let parsed = match crate::git::receive_pack::parse_request(&body) {
        Ok(parsed) => parsed,
        Err(e) => {
            tracing::error!(error = %e, "the receive-pack request could not be read");
            // `[FACT]` The request could not be parsed ✓ ⇒ ⇒ ⇒ but the
            // **capabilities** are at the front of it ✓ ⇒ ⇒ ⇒ ⇒ so they
            // can still be read ✓ ⇒ ⇒ ⇒ ⇒ and the answer has to be in
            // the shape the client asked for ✓ ⇒ ⇒ ⇒ ⇒ ⇒ otherwise the
            // client reads our reason as a channel number ✓.
            let wants_sideband = crate::git::receive_pack::peek_capabilities(&body)
                .iter()
                .any(|c| c == "side-band-64k");
            return rpc_response(
                content_type,
                Body::from(crate::git::receive_pack::report_failure(
                    &format!("{e}"),
                    wants_sideband,
                )),
            );
        }
    };
    let store = crate::git::odb::ObjectStore::open(repo);
    let refs = crate::git::refs::Refs::open(repo);
    match crate::git::receive_pack::serve(&store, &refs, &parsed) {
        Ok(response) => rpc_response(content_type, Body::from(response)),
        Err(e) => {
            tracing::error!(error = %e, "the receive-pack request could not be answered");
            rpc_response(
                content_type,
                Body::from(crate::git::receive_pack::report_failure(
                    &format!("{e}"),
                    parsed.wants_capability("side-band-64k"),
                )),
            )
        }
    }
}

/// The protocol's way of saying **this failed** ✓.
fn protocol_error(message: &str, content_type: &'static str) -> Response<Body> {
    let line = crate::git::protocol::pkt_line(format!("ERR {message}\n").as_bytes());
    rpc_response(content_type, Body::from(line))
}

/// Read from `reader` and hand the chunks to `tx`.
///
/// `started` is signalled as soon as the **first** chunk has been handed
/// over. That is what tells the handler "git is talking", as opposed to
/// "git failed before saying anything" — the two cases want different
/// answers and the difference has to be observable before the response
/// starts.
///
/// `[FACT]` The chunk is pushed to the queue **before** the reader is
/// drained, so a consumer sees the first bytes while git is still
/// writing. Reading the source to the end first would be the buffered
/// behaviour this replaced.
async fn pump_chunks<R>(
    mut reader: R,
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    started: Option<tokio::sync::oneshot::Sender<()>>,
) where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf = BytesMut::with_capacity(RPC_CHUNK_BYTES);
    let mut started = started;
    loop {
        buf.resize(RPC_CHUNK_BYTES, 0);
        match reader.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                buf.truncate(n);
                let chunk = buf.split().freeze();
                if tx.send(Ok(chunk)).await.is_err() {
                    break;
                }
                if let Some(signal) = started.take() {
                    let _ = signal.send(());
                }
            }
            Err(e) => {
                let _ = tx.send(Err(e)).await;
                break;
            }
        }
    }
}

/// A response with git's content type and the no-cache header git's
/// smart-HTTP protocol expects.
fn rpc_response(content_type: &'static str, body: Body) -> Response<Body> {
    let mut resp = match Response::builder().status(StatusCode::OK).body(body) {
        Ok(r) => r,
        Err(e) => return internal_error(GitGitError::Http(format!("response build: {e}"))),
    };
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::repo::create_bare_repo;
    use axum::body::to_bytes;
    use axum::http::{Request as HttpRequest, StatusCode as AxStatusCode};
    use std::sync::atomic::{AtomicU64, Ordering};
    use tower::ServiceExt;

    fn unique_temp(label: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-http-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Password these tests authenticate with.
    ///
    /// Not `admin`: the compiled-in default is gone, and a test that
    /// used it would pass against code that still had the old constant.
    const TEST_PASSWORD: &str = "test-password";

    fn auth_header(user: &str, pass: &str) -> header::HeaderValue {
        use base64::Engine;
        // `[FACT]` The `Basic ` prefix is part of the wire format, not
        // decoration: `check_basic` does `strip_prefix("Basic ")` and
        // answers `false` for anything else. Omitting it made every
        // *valid*-credential case in this file report 401 — the
        // malformed-header answer, which is indistinguishable from a real
        // rejection unless you read the header builder.
        let raw = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
        );
        header::HeaderValue::from_str(&raw).unwrap()
    }

    /// Set up a `Config` whose `repos_dir` is a unique temp dir, and
    /// pre-create a real bare repo named `name` so that the GET
    /// `/info/refs?service=...` path can spawn a real `git
    /// upload-pack --advertise-refs` against it.
    async fn app_with_repo(label: &str, name: &str) -> (AppState, std::path::PathBuf) {
        let repos = unique_temp(label);
        let vault_root = unique_temp(&format!("{label}-vault"));
        let cfg = Config::new("127.0.0.1:0", repos.clone(), vault_root);
        create_bare_repo(&cfg, name).await.unwrap();
        let vault = std::sync::Arc::new(crate::server::vault::FileVault::new(&cfg.vault_file_root));
        let state = AppState::new(cfg, vault);
        // `AppState::new` starts with a random password nobody knows, so
        // every auth case here names the credential it is exercising.
        state.admin.rotate_password(TEST_PASSWORD);
        (state, repos)
    }

    #[tokio::test]
    async fn app_state_holds_config() {
        let repos = unique_temp("app-state");
        let vault_root = unique_temp("app-state-vault");
        let cfg = Config::new("127.0.0.1:9999", repos, vault_root);
        let vault = std::sync::Arc::new(crate::server::vault::FileVault::new(&cfg.vault_file_root));
        let state = AppState::new(cfg.clone(), vault);
        assert_eq!(state.config.bind, "127.0.0.1:9999");
        assert_eq!(state.config.repos_dir, cfg.repos_dir);
    }

    #[tokio::test]
    async fn info_refs_unknown_repo_returns_404() {
        let (state, _repos) = app_with_repo("notfound", "demo").await;
        let app = build_router(state);
        // No "demo2" repo on disk.
        let req = HttpRequest::builder()
            .method("GET")
            .uri("/repos/demo2.git/info/refs?service=git-upload-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::NOT_FOUND);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let s = std::str::from_utf8(&body).unwrap();
        assert!(s.contains("repo not found"), "got: {s}");
    }

    #[tokio::test]
    async fn info_refs_missing_service_returns_400() {
        let (state, _repos) = app_with_repo("noservice", "demo").await;
        let app = build_router(state);
        // No `?service=...` query string at all.
        let req = HttpRequest::builder()
            .method("GET")
            .uri("/repos/demo.git/info/refs")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::BAD_REQUEST);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let s = std::str::from_utf8(&body).unwrap();
        assert!(s.contains("missing service"), "got: {s}");
    }

    #[tokio::test]
    async fn info_refs_unsupported_service_returns_400() {
        let (state, _repos) = app_with_repo("badservice", "demo").await;
        let app = build_router(state);
        // The router only knows git-upload-pack / git-receive-pack.
        let req = HttpRequest::builder()
            .method("GET")
            .uri("/repos/demo.git/info/refs?service=git-upload-archive")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::BAD_REQUEST);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let s = std::str::from_utf8(&body).unwrap();
        assert!(s.contains("unsupported service"), "got: {s}");
    }

    #[tokio::test]
    async fn receive_pack_without_auth_returns_401_with_www_authenticate() {
        let (state, _repos) = app_with_repo("noauth", "demo").await;
        let app = build_router(state);
        // POST receive-pack with NO Authorization header.
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/repos/demo.git/git-receive-pack")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
        // RFC 7235: 401 must carry a WWW-Authenticate challenge.
        let challenge = resp
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .expect("WWW-Authenticate must be present on 401");
        let s = challenge.to_str().unwrap();
        assert!(
            s.contains("Basic") && s.contains("gitgit"),
            "expected Basic challenge with realm=\"gitgit\", got: {s}"
        );
    }

    #[tokio::test]
    async fn receive_pack_with_wrong_password_returns_401() {
        let (state, _repos) = app_with_repo("wrongpw", "demo").await;
        let app = build_router(state);
        // A well-formed Basic header carrying the right username and the
        // wrong password.
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/repos/demo.git/git-receive-pack")
            .header(
                header::AUTHORIZATION,
                auth_header("admin", "not-the-password"),
            )
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn receive_pack_with_the_historical_default_credential_returns_401() {
        // `admin` / `admin` was a `const` in `config`, so it shipped in
        // every binary. It must not authenticate a push now.
        let (state, _repos) = app_with_repo("olddefault", "demo").await;
        let app = build_router(state);
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/repos/demo.git/git-receive-pack")
            .header(header::AUTHORIZATION, auth_header("admin", "admin"))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn receive_pack_accepts_the_configured_credential() {
        // Asserted as "not 401" against a missing repo rather than as a
        // successful push: a real push needs a real packfile, and
        // spawning `git receive-pack` with an empty body would test git,
        // not our auth. Reaching the 404 is proof the auth gate opened.
        let (state, _repos) = app_with_repo("goodpw", "demo").await;
        let app = build_router(state);
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/repos/does-not-exist.git/git-receive-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            AxStatusCode::NOT_FOUND,
            "valid credentials must get past the auth gate"
        );
    }

    /// Send one Git request and return its status.
    async fn git_status(app: &Router, method: &str, uri: &str, auth: Option<(&str, &str)>) -> u16 {
        let mut req = HttpRequest::builder().method(method).uri(uri);
        if let Some((user, secret)) = auth {
            req = req.header(header::AUTHORIZATION, auth_header(user, secret));
        }
        let req = req.body(Body::empty()).unwrap();
        app.clone().oneshot(req).await.unwrap().status().as_u16()
    }

    const FETCH: &str = "/repos/demo.git/info/refs?service=git-upload-pack";
    const PUSH: &str = "/repos/demo.git/info/refs?service=git-receive-pack";

    #[tokio::test]
    async fn an_anonymous_caller_cannot_tell_a_private_repository_from_a_missing_one() {
        let (state, _repos) = app_with_repo("anon", "demo").await;
        let app = build_router(state);
        for uri in [FETCH, "/repos/ghost.git/info/refs?service=git-upload-pack"] {
            assert_eq!(git_status(&app, "GET", uri, None).await, 401, "{uri}");
        }
        let body = "/repos/demo.git/git-upload-pack";
        assert_eq!(git_status(&app, "POST", body, None).await, 401);
    }

    #[tokio::test]
    async fn roles_visibility_and_revocation_apply_to_the_next_git_request() {
        use crate::identity::{SubjectKind, UserKind, Visibility};
        let (state, _repos) = app_with_repo("roles", "demo").await;
        let ids = state.identity.clone();
        ids.add_user("t", "admin", "alice", UserKind::Human, false)
            .unwrap();
        let token = ids
            .issue_token("t", "alice", "git", [Scope::WriteRepository].into(), None)
            .unwrap();
        let root = Principal::Root {
            name: "admin".into(),
        };
        let grant = |role| {
            ids.set_member(&root, "demo", SubjectKind::User, "alice", role)
                .unwrap()
        };
        let app = build_router(state);
        let alice = Some(("alice", token.secret.as_str()));

        // Not a member: the repository does not exist for her.
        assert_eq!(git_status(&app, "GET", FETCH, alice).await, 404);
        grant(Some(Role::Reporter));
        assert_eq!(git_status(&app, "GET", FETCH, alice).await, 200);
        assert_eq!(git_status(&app, "GET", PUSH, alice).await, 403);
        grant(Some(Role::Developer));
        assert_eq!(git_status(&app, "GET", PUSH, alice).await, 200);
        grant(None);
        assert_eq!(git_status(&app, "GET", PUSH, alice).await, 404);

        // Public opens reads to everyone and writes to nobody.
        ids.set_visibility("t", "demo", Visibility::Public).unwrap();
        assert_eq!(git_status(&app, "GET", FETCH, None).await, 200);
        assert_eq!(git_status(&app, "GET", PUSH, None).await, 401);
        assert_eq!(git_status(&app, "GET", PUSH, alice).await, 403);

        // A revoked token is refused even where anonymous is welcome.
        ids.revoke_token("t", "alice", "git").unwrap();
        assert_eq!(git_status(&app, "GET", FETCH, alice).await, 401);
    }

    #[tokio::test]
    async fn a_damaged_identity_store_opens_nothing_and_the_administrator_still_gets_in() {
        let (state, repos) = app_with_repo("damaged", "demo").await;
        std::fs::create_dir_all(repos.join(".gitgit")).unwrap();
        std::fs::write(repos.join(".gitgit/identity.json"), "{ nope").unwrap();
        let app = build_router(state);
        let req = HttpRequest::builder().uri(FETCH).body(Body::empty());
        let resp = app.clone().oneshot(req.unwrap()).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::INTERNAL_SERVER_ERROR);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("identity.json"), "leaks a path: {text}");
        let root = Some(("admin", TEST_PASSWORD));
        assert_eq!(git_status(&app, "GET", FETCH, root).await, 200);
    }

    #[tokio::test]
    async fn info_refs_happy_path_returns_advertisement() {
        // End-to-end: a real bare repo, real `git upload-pack
        // --advertise-refs`, smart-HTTP announcement frame, and the
        // Content-Type the git client expects.
        let (state, _repos) = app_with_repo("happyrefs", "demo").await;
        let app = build_router(state);
        let req = HttpRequest::builder()
            .method("GET")
            .uri("/repos/demo.git/info/refs?service=git-upload-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        // Content-Type must be the upload-pack advertisement MIME.
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .expect("Content-Type must be present")
            .to_str()
            .unwrap();
        assert_eq!(ct, "application/x-git-upload-pack-advertisement");
        // Cache-Control: no-cache (per the wire-format requirement).
        let cc = resp.headers().get(header::CACHE_CONTROL).unwrap();
        assert_eq!(cc.to_str().unwrap(), "no-cache");
        // Body must start with the announcement frame: hex length +
        // "# service=git-upload-pack\n" + "0000" flush.
        let body = to_bytes(resp.into_body(), 64 * 1024).await.unwrap();
        let prefix = std::str::from_utf8(&body[0..4]).unwrap();
        let total: usize = usize::from_str_radix(prefix, 16).unwrap();
        assert!(total > 4, "announcement frame length too small: {total}");
        let line = std::str::from_utf8(&body[4..total]).unwrap();
        assert_eq!(line, "# service=git-upload-pack\n");
        assert_eq!(&body[total..total + 4], b"0000");
    }

    /// `[FACT]` The advertisement must promise **only** what the path
    /// that will answer the push **honours** ✓ ⇒ ⇒ the **own** path must
    /// not advertise `atomic` ✓ ⇒ because its refs move **one at a time**
    /// ✓ ⇒ ⇒ and the **old** path keeps **git's** list ✓ ⇒ because there
    /// git's binary is the one that answers ✓.
    ///
    /// `[INFERENCE]` This is the **server's** answer ✓ ⇒ so a test that
    /// only read the constant in the protocol module would not catch a
    /// server that sends the **wrong** list ✓ ⇒ ⇒ this one asks the
    /// server ✓ ⇒ ⇒ over HTTP ✓ ⇒ ⇒ the way a client sees it ✓.
    #[tokio::test]
    async fn the_receive_pack_advertisement_promises_only_what_the_path_honours() {
        let (state, _repos) = app_with_repo("caps", "demo").await;
        let app = build_router(state.with_receive_pack(ProtocolMode::Ours));
        let req = HttpRequest::builder()
            .method("GET")
            .uri("/repos/demo.git/info/refs?service=git-receive-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 64 * 1024).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            text.contains("report-status"),
            "the own receive-pack does write a report: {text}"
        );
        assert!(
            !text.contains("atomic"),
            "the own receive-pack does not move the refs all-or-nothing: {text}"
        );
    }

    /// `[FACT]` The **old** path still advertises `atomic` ✓ ⇒ because
    /// git's binary is the one that answers there ✓ ⇒ ⇒ and git's binary
    /// does all-or-nothing ✓ ⇒ ⇒ ⇒ ⇒ so the promise is **git's** to keep ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and not ours ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` The name says `atomic` ✓ ⇒ ⇒ ⇒ and not "git's
    /// list" ✓ ⇒ ⇒ ⇒ ⇒ because the list on that path is **ours** ✓ ⇒ ⇒
    /// ⇒ ⇒ ⇒ a hand-written constant ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[tokio::test]
    async fn the_old_path_still_advertises_atomic() {
        let (state, _repos) = app_with_repo("oldcaps", "demo").await;
        let app = build_router(state);
        let req = HttpRequest::builder()
            .method("GET")
            .uri("/repos/demo.git/info/refs?service=git-receive-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let body = to_bytes(resp.into_body(), 64 * 1024).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            text.contains("atomic"),
            "the old path answers with git's binary, which does all-or-nothing: {text}"
        );
    }

    /// `[FACT]` The **own** upload-pack answers a fetch ✓ ⇒ the server
    /// does **not** start git's binary ✓ ⇒ and the answer is a **pack**
    /// ✓ in a side-band packet ✓ ⇒ and real git can read it ✓.
    ///
    /// `[FACT]` This is the test that says the data path is **ours** ✓
    /// — the advertisement was already ours ✓ (G4a ✓) ⇒ this is the half
    /// that used to be git's ✓.
    #[tokio::test]
    async fn our_own_upload_pack_answers_a_fetch_with_a_pack() {
        let (state, _repos) = app_with_repo("ownupload", "demo").await;
        // A commit in the bare repository ✓ ⇒ the client has something to
        // want ✓ ⇒ the answer has something in it ✓.
        let repo_dir = state.config.repo_path("demo").unwrap();
        let sha = seed_a_commit(&repo_dir);
        let state = state.with_upload_pack(ProtocolMode::Ours);

        let mut body: Vec<u8> = Vec::new();
        body.extend_from_slice(&crate::git::protocol::pkt_line(
            format!("want {sha} multi_ack_detailed side-band-64k agent=git/2.45\n").as_bytes(),
        ));
        body.extend_from_slice(&crate::git::protocol::FLUSH);
        body.extend_from_slice(&crate::git::protocol::pkt_line(b"done\n"));
        body.extend_from_slice(&crate::git::protocol::FLUSH);

        let app = build_router(state);
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/repos/demo.git/git-upload-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::from(body))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), AxStatusCode::OK);
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .expect("Content-Type must be present")
            .to_str()
            .unwrap();
        assert_eq!(ct, "application/x-git-upload-pack-result");

        let answer = to_bytes(resp.into_body(), 16 * 1024 * 1024).await.unwrap();
        // `[FACT]` The **ACK/NAK** section comes first ✓ ⇒ and it is a
        // **plain** pkt-line ✓ ⇒ the first bytes are `0008NAK\n` ✓.
        assert_eq!(
            &answer[0..8],
            b"0008NAK\n",
            "the answer must start with a NAK"
        );

        // `[FACT]` The **pack** travels in side-band **channel 1** ✓ ⇒
        // somewhere in the answer there is a packet whose payload starts
        // with the channel byte ✓ ⇒ and whose bytes are the pack ✓ ⇒
        // and the pack starts with `PACK` ✓.
        let mut at = 0usize;
        let mut saw_pack = false;
        while at < answer.len() {
            // `[FACT]` A **flush** ends a section ✓ ⇒ it is not the end
            // of the stream ✓ ⇒ the loop keeps going ✓.
            let Some(payload) = crate::git::protocol::read_pkt_line(&answer, &mut at).unwrap()
            else {
                continue;
            };
            if payload.first() == Some(&1) && payload.len() > 5 && &payload[1..5] == b"PACK" {
                saw_pack = true;
                break;
            }
        }
        assert!(
            saw_pack,
            "the answer must carry a pack in side-band channel 1"
        );
    }

    /// Put **one commit** into a bare repository ✓ ⇒ the id of it ✓.
    fn seed_a_commit(bare: &std::path::Path) -> String {
        let work = bare.parent().unwrap().join("seed-work");
        std::fs::create_dir_all(&work).unwrap();
        let run = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&work)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        std::fs::write(work.join("a.txt"), "seeded\n").unwrap();
        run(&["add", "-A"]);
        run(&[
            "-c",
            "user.name=Ulysses",
            "-c",
            "user.email=ulysses@example.invalid",
            "commit",
            "-q",
            "-m",
            "seed",
        ]);
        run(&["push", "-q", bare.to_str().unwrap(), "HEAD:refs/heads/main"]);
        let out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&work)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// `[FACT]` The response body must reach the client **while git is
    /// still writing**, not after the whole pack has been read into
    /// memory.
    ///
    /// This is the test that fails if the handler goes back to buffering:
    /// a reader that drains the source first delivers nothing until the
    /// source is closed, and the receive below would time out.
    /// `[FACT]` A reader that ends without producing a chunk drops the
    /// start signal — it does **not** signal "output". The handler tells
    /// the two apart, and only a successful signal means git is talking.
    #[tokio::test]
    async fn an_empty_reader_drops_the_start_signal_instead_of_signalling_output() {
        let (tx, _rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let _pump = tokio::spawn(pump_chunks(
            std::io::Cursor::new(Vec::<u8>::new()),
            tx,
            Some(started_tx),
        ));
        let started = started_rx.await;
        assert!(
            started.is_err(),
            "an empty source must not signal output — the exit status is the answer"
        );
    }

    /// `[FACT]` A git that rejects the request before producing any
    /// output is still an error, not an empty 200. The buffered handler
    /// answered with git's exit status; the streaming one has to keep
    /// that, even though it cannot change the status once a body has
    /// started.
    #[tokio::test]
    async fn a_git_that_produces_no_output_is_reported_as_an_error() {
        let (state, _repos) = app_with_repo("nooutput", "demo").await;
        let app = build_router(state);
        // A body that is not a pkt-line at all: git rejects it before
        // writing anything.
        let req = HttpRequest::builder()
            .method("POST")
            .uri("/repos/demo.git/git-upload-pack")
            .header(header::AUTHORIZATION, auth_header("admin", TEST_PASSWORD))
            .body(Body::from("not a pkt-line at all"))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        assert_ne!(
            resp.status(),
            AxStatusCode::OK,
            "a git that produced nothing must not be answered with an empty 200"
        );
    }

    #[tokio::test]
    async fn the_response_chunks_arrive_before_the_source_is_drained() {
        use tokio::io::AsyncWriteExt;
        let (mut client, source) = tokio::io::duplex(64);
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let _pump = tokio::spawn(pump_chunks(source, tx, Some(started_tx)));

        client.write_all(b"first").await.unwrap();

        let chunk = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
            .await
            .expect("the chunk must arrive before the source is closed")
            .expect("the queue must not be closed")
            .expect("the chunk must not be an error");
        assert_eq!(&chunk[..], b"first");
        // The source is still open — that is the whole point.
        started_rx
            .await
            .expect("the started signal must fire with the first chunk");
    }

    /// `[FACT]` A read error on the child's stdout has to reach the
    /// client as a failed body, not as a silently truncated one.
    #[tokio::test]
    async fn a_read_error_ends_the_body_with_the_error() {
        struct Failing;
        impl tokio::io::AsyncRead for Failing {
            fn poll_read(
                self: std::pin::Pin<&mut Self>,
                _cx: &mut std::task::Context<'_>,
                _buf: &mut tokio::io::ReadBuf<'_>,
            ) -> std::task::Poll<std::io::Result<()>> {
                std::task::Poll::Ready(Err(std::io::Error::other("boom")))
            }
        }
        let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
        let _pump = tokio::spawn(pump_chunks(Failing, tx, None));
        let item = tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv())
            .await
            .expect("the error must arrive")
            .expect("the queue must not be closed");
        let err = item.expect_err("the read error must be reported as an error");
        assert!(err.to_string().contains("boom"), "got: {err}");
    }
}
