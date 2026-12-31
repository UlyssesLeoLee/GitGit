//! A push is checked here, before either receive-pack sees it
//! (ADR-0032 §2.1).

use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::{GitGitError, Result};
use crate::git::receive_pack;
use crate::identity::Principal;
use crate::project::git::{Git, ZERO_ID};
use crate::project::push::{read_commands, Commands, Gate};
use crate::project::rules::Settings;
use crate::project::RepoLock;
use crate::server::http::AppState;

/// The directory of one push. Removed when the last user of it is done.
struct Incoming(PathBuf);

impl Drop for Incoming {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(error = %e, dir = %self.0.display(), "could not remove a checked push");
        }
    }
}

/// Check a push. `Ok` is the request to hand on, with the same body, and
/// what to hold until the references are updated: until then nobody can lock
/// a file this push was allowed to change. `Err` is the answer.
#[allow(clippy::result_large_err)]
pub(crate) async fn admit(
    state: &AppState,
    who: &Principal,
    repo: &str,
    repo_path: &Path,
    request: Request,
) -> std::result::Result<(Request, RepoLock), Response> {
    let failed = |e: GitGitError| {
        tracing::error!(error = %e, repo, "a push could not be checked");
        let text = "the push could not be checked; see the server log";
        (StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
    };
    let (parts, body) = request.into_parts();
    let limit = state.config.max_push_bytes;
    let too_large = || {
        tracing::warn!(repo, limit, "a push was larger than the limit");
        let text = format!(
            "the push is larger than the {} MiB this server accepts (--max-push-size-mb)",
            limit / (1024 * 1024)
        );
        (StatusCode::PAYLOAD_TOO_LARGE, text).into_response()
    };
    let announced = parts
        .headers
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    if limit > 0 && announced.is_some_and(|n| n > limit) {
        return Err(too_large());
    }
    let dir = Incoming(state.projects.store.incoming().map_err(failed)?);
    let spooled = dir.0.join("request");
    match spool(body, &spooled, limit).await {
        Ok(true) => {}
        Ok(false) => return Err(too_large()),
        Err(e) => {
            tracing::warn!(error = %e, repo, "a push did not arrive in full");
            return Err((StatusCode::BAD_REQUEST, "the request is incomplete").into_response());
        }
    }

    let (st, w, r, p, d) = (
        state.clone(),
        who.clone(),
        repo.to_string(),
        repo_path.to_path_buf(),
        dir.0.clone(),
    );
    // Not before the request is here: a slow client would hold it as long.
    let checked = tokio::task::spawn_blocking(move || {
        let held = st.projects.store.pushing(&r)?;
        Ok((check(&st, &w, &r, &p, &d)?, held))
    })
    .await
    .map_err(|e| failed(GitGitError::Http(format!("check: {e}"))))?;
    let held = match checked {
        Ok((None, held)) => held,
        Ok((Some(answer), _)) => {
            return Err((
                [
                    ("content-type", "application/x-git-receive-pack-result"),
                    ("cache-control", "no-cache"),
                ],
                answer,
            )
                .into_response());
        }
        Err(GitGitError::InvalidRequest(m)) => {
            return Err((StatusCode::BAD_REQUEST, m).into_response());
        }
        Err(e) => return Err(failed(e)),
    };

    let file = tokio::fs::File::open(&spooled)
        .await
        .map_err(|e| failed(e.into()))?;
    // The directory goes with the stream: it is needed until the last read.
    let stream = futures_util::stream::unfold(Some((file, dir)), |state| async move {
        let (mut file, dir) = state?;
        let mut chunk = vec![0u8; 64 * 1024];
        match file.read(&mut chunk).await {
            Ok(0) => None,
            Ok(n) => {
                chunk.truncate(n);
                Some((Ok(Bytes::from(chunk)), Some((file, dir))))
            }
            Err(e) => Some((Err(e), None)),
        }
    });
    let request = Request::from_parts(parts, Body::from_stream(stream));
    Ok((request, held))
}

/// Store the request. `false` once it is larger than `limit` (0 is none);
/// a request need not say its size, so the bytes are counted.
async fn spool(body: Body, to: &Path, limit: u64) -> std::io::Result<bool> {
    let mut file = tokio::fs::File::create(to).await?;
    let mut stream = body.into_data_stream();
    let mut size = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(std::io::Error::other)?;
        size += chunk.len() as u64;
        if limit > 0 && size > limit {
            return Ok(false);
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(true)
}

/// `Some` is the report of a refused push.
fn check(
    state: &AppState,
    who: &Principal,
    repo: &str,
    repo_path: &Path,
    dir: &Path,
) -> Result<Option<Vec<u8>>> {
    let mut file = std::fs::File::open(dir.join("request"))?;
    let commands = read_commands(&mut BufReader::new(&file))?;
    if commands.updates.is_empty() {
        // What git sends first to find out whether it may push at all.
        return Ok(None);
    }
    let git = Git::open(repo_path)?;
    let settings = state.projects.store.settings(repo)?;
    let directory = crate::project::directory_for(&state.identity, who)?;
    let gate = Gate {
        git: &git,
        settings: &settings,
        directory: &directory,
        who,
        repo,
        lfs: &state.projects.store.lfs(repo)?,
    };
    let mut verdict = gate.check_names(&commands.updates);
    if verdict.is_ok() && gate.needs_objects(&commands.updates) {
        verdict = (|| {
            let isolated = git.quarantined(&dir.join("objects"))?;
            if file.metadata()?.len() > commands.pack_at {
                file.seek(SeekFrom::Start(commands.pack_at))?;
                isolated.run_from_file(&["index-pack", "--stdin", "--fix-thin"], file)?;
            }
            gate.check_contents(&isolated, &commands.updates)
        })();
    }
    let changes: Vec<String> = commands.updates.iter().map(|u| u.describe()).collect();
    let changes = changes.join(" ");
    let reason = match verdict {
        Ok(()) => {
            if let Some(branch) = gate.first_default(&commands.updates)? {
                adopt_default(state, who, repo, &git, &branch)?;
            }
            // A push that cannot be recorded is not accepted.
            state.identity.audit(
                who.name(),
                "repo.push",
                repo,
                &format!("authorized {changes}"),
            )?;
            return Ok(None);
        }
        Err(GitGitError::Forbidden(m) | GitGitError::InvalidRequest(m)) => m,
        Err(e) => {
            tracing::error!(error = %e, repo, "a push was refused because it could not be checked");
            "the pushed commits could not be checked".to_string()
        }
    };
    state.identity.audit(
        who.name(),
        "repo.push.refused",
        repo,
        &format!("{changes} {reason}"),
    )?;
    Ok(Some(report(&commands, &reason)))
}

/// Make `branch` the default branch, under the protection the one that was
/// never pushed has. The protection comes first, so that the branch is at no
/// moment the default and open.
fn adopt_default(
    state: &AppState,
    who: &Principal,
    repo: &str,
    git: &Git,
    branch: &str,
) -> Result<()> {
    let store = &state.projects.store;
    let settings = store.settings(repo)?;
    let was = git.default_branch()?;
    let missing = |s: &Settings| {
        let rule = s.branch(was.as_deref()?).combined(branch)?;
        (!s.branch(branch).is_protected()).then_some(rule)
    };
    if missing(&settings).is_some() {
        let what = format!("protected the new default branch {branch}");
        store.update_settings(&state.identity, who.name(), repo, None, &what, |s| {
            let rule = missing(s);
            s.protected_branches.extend(rule);
            Ok(())
        })?;
    }
    git.run(&["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])?;
    Ok(())
}

fn report(commands: &Commands, reason: &str) -> Vec<u8> {
    let id = |o: &Option<String>| o.clone().unwrap_or_else(|| ZERO_ID.to_string());
    let request = receive_pack::Request {
        commands: commands
            .updates
            .iter()
            .map(|u| receive_pack::Command {
                old_id: id(&u.old),
                new_id: id(&u.new),
                ref_name: u.name.clone(),
            })
            .collect(),
        capabilities: if commands.sideband {
            vec!["side-band-64k".to_string()]
        } else {
            Vec::new()
        },
        pack: Vec::new(),
    };
    receive_pack::refuse(&request, &format!("gitgit: {reason}"))
}
