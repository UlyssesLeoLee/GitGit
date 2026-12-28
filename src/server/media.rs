//! Sending files: large ones, parts of them, and to a `<video>` that cannot
//! say who is asking.
//!
//! A browser fetches what `<img>`, `<video>` and a 3D loader ask for without
//! the console's credential, so the console first gets a *ticket*: a random
//! address for one commit. A model finds its textures under the same
//! address. The credential behind the ticket is checked again on every
//! request, so signing somebody out, or taking a repository from them,
//! closes their tickets too.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path as FsPath, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};

use crate::error::{GitGitError, Result};
use crate::identity::{Decision, Role, Scope};
use crate::project::files::{self, Blob};
use crate::project::git::Git;
use crate::server::access;
use crate::server::api::api_error;
use crate::server::http::AppState;
use crate::server::subprocess::at_repo;

/// A ticket lasts this long after it was last used, and never longer than
/// [`MAX_LIFE`]. A film may be paused; a forgotten address should end.
const IDLE: Duration = Duration::from_secs(60 * 60);
const MAX_LIFE: Duration = Duration::from_secs(12 * 60 * 60);
const MAX_TICKETS: usize = 10_000;
const CHUNK: usize = 64 * 1024;

#[derive(Clone)]
struct Ticket {
    repo: String,
    commit: String,
    authorization: HeaderValue,
    made: Instant,
    used: Instant,
}

/// The tickets in use. Kept in memory: they hold credentials.
#[derive(Default)]
pub struct Tickets(Mutex<HashMap<String, Ticket>>);

impl Tickets {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, Ticket>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn issue(&self, repo: &str, commit: &str, authorization: &HeaderValue) -> String {
        let now = Instant::now();
        let mut all = self.all();
        all.retain(|_, t| t.is_live(now));
        let same = all.iter_mut().find(|(_, t)| {
            t.repo == repo && t.commit == commit && t.authorization == *authorization
        });
        if let Some((id, t)) = same {
            // The browser keeps what it has already loaded from there.
            if now.duration_since(t.made) < MAX_LIFE / 2 {
                t.used = now;
                return id.clone();
            }
        }
        if all.len() >= MAX_TICKETS {
            let oldest = all.iter().min_by_key(|(_, t)| t.used);
            if let Some(id) = oldest.map(|(id, _)| id.clone()) {
                all.remove(&id);
            }
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let ticket = Ticket {
            repo: repo.to_string(),
            commit: commit.to_string(),
            authorization: authorization.clone(),
            made: now,
            used: now,
        };
        all.insert(id.clone(), ticket);
        id
    }

    fn redeem(&self, id: &str) -> Option<Ticket> {
        let now = Instant::now();
        let mut all = self.all();
        let ticket = all.get_mut(id).filter(|t| t.is_live(now))?;
        ticket.used = now;
        Some(ticket.clone())
    }
}

impl Ticket {
    fn is_live(&self, now: Instant) -> bool {
        now.duration_since(self.used) < IDLE && now.duration_since(self.made) < MAX_LIFE
    }
}

#[derive(Deserialize)]
pub(crate) struct MediaQuery {
    /// Save it instead of showing it.
    download: Option<String>,
}

/// `GET /api/media/<ticket>/<path>`
pub(crate) async fn serve(
    State(state): State<AppState>,
    Path((id, path)): Path<(String, String)>,
    Query(q): Query<MediaQuery>,
    headers: HeaderMap,
) -> Response {
    let gone = || api_error(GitGitError::NotFound("this address has expired".into()));
    let Some(ticket) = state.tickets.redeem(&id) else {
        return gone();
    };
    let mut credential = HeaderMap::new();
    credential.insert(header::AUTHORIZATION, ticket.authorization.clone());
    let allowed = access::authenticate(&state, &credential)
        .and_then(|who| access::decide(&state, &who, &ticket.repo, Role::Reporter, Scope::ReadApi));
    match allowed {
        Ok(Decision::Allow) => {}
        Ok(_) | Err(GitGitError::Unauthenticated) => return gone(),
        Err(e) => return api_error(e),
    }
    let found = {
        let (state, path, ticket) = (state.clone(), path.clone(), ticket.clone());
        tokio::task::spawn_blocking(move || -> Result<(PathBuf, Option<PathBuf>, Blob)> {
            let dir = state.config.repo_path(&ticket.repo)?;
            let lfs = state.projects.store.lfs(&ticket.repo)?;
            let blob = files::blob_at(&Git::open(&dir)?, &lfs, &ticket.commit, &path)?
                .ok_or_else(|| GitGitError::NotFound(format!("file `{path}`")))?;
            let stored = match &blob.lfs {
                Some(l) if !l.stored => {
                    let m = format!("the content of `{path}` is not on this server");
                    return Err(GitGitError::NotFound(m));
                }
                Some(l) => Some(lfs.path(&l.oid)?),
                None => None,
            };
            Ok((dir, stored, blob))
        })
        .await
        .unwrap_or_else(|e| Err(GitGitError::Http(format!("media task: {e}"))))
    };
    let (dir, stored, blob) = match found {
        Ok(found) => found,
        Err(e) => return api_error(e),
    };
    let sent = match stored {
        Some(file) => send_file(&file, &headers).await,
        None => send_blob(&dir, &blob, &headers).await,
    };
    let mut resp = match sent {
        Ok(resp) => resp,
        Err(e) => return api_error(e),
    };
    let kind = content_type(&path);
    let out = resp.headers_mut();
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    // Anybody who can push chooses this content, and it comes from the
    // console's own origin: it must not run there.
    out.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if kind != "application/pdf" {
        out.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
        );
    }
    out.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    // One commit's file never changes.
    out.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    if q.download.is_some() || kind == "application/octet-stream" {
        let name = path.rsplit('/').next().unwrap_or(&path);
        if let Ok(v) = HeaderValue::from_str(&format!(
            "attachment; filename*=UTF-8''{}",
            percent_encode(name)
        )) {
            out.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    resp
}

fn percent_encode(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// What a browser may show. Everything else is a download.
fn content_type(path: &str) -> &'static str {
    let extension = path
        .rsplit('/')
        .next()
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase());
    match extension.as_deref().unwrap_or_default() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" | "aac" => "audio/mp4",
        "pdf" => "application/pdf",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        _ => "application/octet-stream",
    }
}

/// Which bytes were asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    All,
    /// First and last byte, both included.
    Range(u64, u64),
    Unsatisfiable,
}

/// One `bytes=` range. Several at once, and anything else, is answered with
/// the whole file, which a client always has to accept.
fn wanted(headers: &HeaderMap, size: u64, etag: &str) -> Part {
    let text = |name| {
        headers
            .get(name)
            .and_then(|v: &HeaderValue| v.to_str().ok())
    };
    let Some(spec) = text(header::RANGE).and_then(|v| v.strip_prefix("bytes=")) else {
        return Part::All;
    };
    if text(header::IF_RANGE).is_some_and(|v| v != etag) {
        return Part::All;
    }
    let Some((from, to)) = spec.trim().split_once('-') else {
        return Part::All;
    };
    let number = |s: &str| s.parse::<u64>().ok();
    let (from, to) = match (number(from), number(to)) {
        (Some(a), Some(b)) if a <= b => (a, b),
        (Some(a), None) if to.is_empty() => (a, u64::MAX),
        (None, Some(0)) if from.is_empty() => return Part::Unsatisfiable,
        (None, Some(n)) if from.is_empty() => (size.saturating_sub(n), u64::MAX),
        _ => return Part::All,
    };
    if from >= size {
        return Part::Unsatisfiable;
    }
    Part::Range(from, to.min(size - 1))
}

/// Send `[from, to]` of a source that is at its start, or already at `from`.
fn answer(
    source: impl AsyncRead + Unpin + Send + 'static,
    part: Part,
    size: u64,
    etag: &str,
) -> Response {
    let (status, len) = match part {
        Part::Range(a, b) => (StatusCode::PARTIAL_CONTENT, b - a + 1),
        _ => (StatusCode::OK, size),
    };
    let stream = futures_util::stream::unfold(source.take(len), |mut source| async move {
        let mut chunk = vec![0u8; CHUNK];
        match source.read(&mut chunk).await {
            Ok(0) => None,
            Ok(n) => {
                chunk.truncate(n);
                Some((Ok::<_, std::io::Error>(Bytes::from(chunk)), source))
            }
            Err(e) => Some((Err(e), source)),
        }
    });
    let mut resp = (status, Body::from_stream(stream)).into_response();
    let headers = resp.headers_mut();
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    describe(headers, etag);
    if let Part::Range(a, b) = part {
        if let Ok(v) = HeaderValue::from_str(&format!("bytes {a}-{b}/{size}")) {
            headers.insert(header::CONTENT_RANGE, v);
        }
    }
    resp
}

fn describe(headers: &mut HeaderMap, etag: &str) {
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(etag) {
        headers.insert(header::ETAG, v);
    }
}

/// `Some` is the whole answer: nothing to send.
fn without_body(headers: &HeaderMap, part: Part, size: u64, etag: &str) -> Option<Response> {
    let mut resp = if part == Part::Unsatisfiable {
        let mut resp = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        let all = HeaderValue::from_str(&format!("bytes */{size}")).ok()?;
        resp.headers_mut().insert(header::CONTENT_RANGE, all);
        resp
    } else if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|v| v.as_bytes() == etag.as_bytes())
    {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        return None;
    };
    describe(resp.headers_mut(), etag);
    Some(resp)
}

/// Send a stored large file, or the part of it that was asked for. Its name
/// is its digest, which is all an entity tag has to be.
pub(crate) async fn send_file(path: &FsPath, headers: &HeaderMap) -> Result<Response> {
    let mut file = tokio::fs::File::open(path).await?;
    let size = file.metadata().await?.len();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let etag = format!("\"{name}\"");
    let part = wanted(headers, size, &etag);
    if let Some(resp) = without_body(headers, part, size, &etag) {
        return Ok(resp);
    }
    if let Part::Range(from, _) = part {
        file.seek(SeekFrom::Start(from)).await?;
    }
    Ok(answer(file, part, size, &etag))
}

/// The same for a file that is in git itself.
async fn send_blob(repo: &FsPath, blob: &Blob, headers: &HeaderMap) -> Result<Response> {
    let etag = format!("\"{}\"", blob.id);
    let part = wanted(headers, blob.size, &etag);
    if let Some(resp) = without_body(headers, part, blob.size, &etag) {
        return Ok(resp);
    }
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(["cat-file", "blob", &blob.id])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // A viewer that jumps ahead drops the request it had.
        .kill_on_drop(true);
    at_repo(&mut cmd, repo);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().map_err(|source| GitGitError::GitSubprocess {
        cmd: "git cat-file".into(),
        source,
    })?;
    let mut out = child
        .stdout
        .take()
        .ok_or_else(|| GitGitError::Http("git cat-file has no output".into()))?;
    if let Part::Range(from, _) = part {
        // git can only start at the beginning.
        tokio::io::copy(&mut (&mut out).take(from), &mut tokio::io::sink()).await?;
    }
    Ok(answer(
        Running { out, _child: child },
        part,
        blob.size,
        &etag,
    ))
}

/// The output of a process that lives as long as somebody reads it.
struct Running {
    out: tokio::process::ChildStdout,
    _child: tokio::process::Child,
}

impl AsyncRead for Running {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.out).poll_read(cx, buf)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_read_as_a_player_means_it() {
        let ask = |range: &str, size| {
            let mut h = HeaderMap::new();
            h.insert(header::RANGE, range.parse().unwrap());
            wanted(&h, size, "\"x\"")
        };
        for (range, want) in [
            ("bytes=0-", Part::Range(0, 99)),
            ("bytes=10-19", Part::Range(10, 19)),
            ("bytes=90-1000", Part::Range(90, 99)),
            ("bytes=-10", Part::Range(90, 99)),
            ("bytes=-1000", Part::Range(0, 99)),
            ("bytes=100-", Part::Unsatisfiable),
            ("bytes=-0", Part::Unsatisfiable),
            ("bytes=5-1", Part::All),
            ("bytes=0-1,5-6", Part::All),
            ("lines=0-1", Part::All),
        ] {
            assert_eq!(ask(range, 100), want, "{range}");
        }
        assert_eq!(ask("bytes=0-", 0), Part::Unsatisfiable);
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, "bytes=5-".parse().unwrap());
        h.insert(header::IF_RANGE, "\"old\"".parse().unwrap());
        assert_eq!(wanted(&h, 100, "\"new\""), Part::All);
    }

    #[test]
    fn what_could_run_is_a_download() {
        for path in ["a.html", "x/y.js", "noext", "a.png/b", "a.xml", ".mp4x"] {
            assert_eq!(content_type(path), "application/octet-stream", "{path}");
        }
        assert_eq!(content_type("片/A.MP4"), "video/mp4");
    }

    #[test]
    fn a_ticket_is_for_one_commit_and_one_credential() {
        let tickets = Tickets::default();
        let (a, b) = (HeaderValue::from_static("a"), HeaderValue::from_static("b"));
        let first = tickets.issue("r", "1", &a);
        assert_eq!(tickets.issue("r", "1", &a), first);
        assert_ne!(tickets.issue("r", "2", &a), first);
        assert_ne!(tickets.issue("r", "1", &b), first);
        assert_eq!(tickets.redeem(&first).unwrap().commit, "1");
        assert!(tickets.redeem("nope").is_none());
    }
}
