//! The files of a repository at one commit, and the versions of one file.

use std::collections::HashMap;

use serde::Serialize;

use crate::error::{GitGitError, Result};
use crate::lfs::{check_path, inspect, FileLock, LfsStore};

use super::git::{is_oid, split_nul, Git, ZERO_ID};
use super::push::check_ref_name;

/// Text longer than this is offered as a download instead.
const MAX_TEXT_BYTES: u64 = 512 * 1024;
/// git's own test for a binary file looks this far.
const BINARY_PROBE: usize = 8000;
pub const MAX_VERSIONS: usize = 200;
/// How far back the versions can be paged.
pub const MAX_SKIP: usize = 10_000;

/// Content kept with Git LFS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Large {
    pub oid: String,
    /// Whether the content is on this server.
    pub stored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Blob {
    pub id: String,
    /// Of the content, not of the pointer.
    pub size: u64,
    pub lfs: Option<Large>,
}

pub fn blobs(git: &Git, lfs: &LfsStore, ids: &[&str]) -> Result<HashMap<String, Blob>> {
    let mut out = HashMap::new();
    for (id, info) in inspect(git, ids)? {
        let (size, large) = match info.pointer {
            Some(p) => {
                let stored = lfs.has(&p)?;
                (p.size, Some(Large { oid: p.oid, stored }))
            }
            None => (info.size, None),
        };
        let blob = Blob {
            id: id.clone(),
            size,
            lfs: large,
        };
        out.insert(id, blob);
    }
    Ok(out)
}

/// The commit a branch, a tag or a commit id names. An empty name is the
/// default branch; `None` is a repository without commits.
pub fn commit_of(git: &Git, name: &str) -> Result<Option<String>> {
    let refs = crate::git::refs::Refs::open(git.dir());
    let missing = || GitGitError::NotFound(format!("branch, tag or commit `{name}`"));
    let found = if name.is_empty() {
        let Some(branch) = git.default_branch()? else {
            return Ok(None);
        };
        match git.branch(&branch)? {
            Some(id) => id,
            None => return Ok(None),
        }
    } else {
        let mut found = None;
        for space in ["refs/heads/", "refs/tags/"] {
            let full = format!("{space}{name}");
            if found.is_none() && check_ref_name(&full).is_ok() {
                found = refs.resolve(&full)?;
            }
        }
        found
            .or_else(|| is_oid(name).then(|| name.to_string()))
            .ok_or_else(missing)?
    };
    let peeled = format!("{found}^{{commit}}");
    let out = git.output(&["rev-parse", "--verify", "--quiet", &peeled], &[])?;
    if out.status != 0 {
        return Err(missing());
    }
    Ok(Some(
        String::from_utf8_lossy(&out.stdout).trim().to_string(),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    /// `dir`, `file`, `link` or `submodule`.
    pub kind: &'static str,
    pub blob: Option<Blob>,
    pub locked_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listing {
    /// `null` for a repository without commits.
    pub commit: Option<String>,
    pub path: String,
    pub entries: Vec<Entry>,
}

/// `(kind, id, name)` of each line of `git ls-tree -z`.
fn parse_tree(raw: &[u8]) -> Result<Vec<(&'static str, String, String)>> {
    split_nul(raw)
        .iter()
        .map(|line| {
            let broken = || GitGitError::Http("git ls-tree printed an unknown format".into());
            let (meta, name) = line.split_once('\t').ok_or_else(broken)?;
            let mut meta = meta.split(' ');
            let (mode, _, id) = (meta.next(), meta.next(), meta.next().ok_or_else(broken)?);
            let kind = match mode {
                Some("040000") => "dir",
                Some("120000") => "link",
                Some("160000") => "submodule",
                _ => "file",
            };
            Ok((kind, id.to_string(), name.to_string()))
        })
        .collect()
}

/// One directory; an empty `path` is the top one.
pub fn list(git: &Git, lfs: &LfsStore, reference: &str, path: &str) -> Result<Listing> {
    if !path.is_empty() {
        check_path(path)?;
    }
    let Some(commit) = commit_of(git, reference)? else {
        return Ok(Listing {
            commit: None,
            path: String::new(),
            entries: Vec::new(),
        });
    };
    let out = git.output(&["ls-tree", "-z", &format!("{commit}:{path}")], &[])?;
    if out.status != 0 {
        return Err(GitGitError::NotFound(format!("directory `{path}`")));
    }
    let found = parse_tree(&out.stdout)?;
    let ids: Vec<&str> = found
        .iter()
        .filter(|(kind, _, _)| matches!(*kind, "file" | "link"))
        .map(|(_, id, _)| id.as_str())
        .collect();
    let blobs = blobs(git, lfs, &ids)?;
    let locks = lfs.locks()?;
    let mut entries: Vec<Entry> = found
        .into_iter()
        .map(|(kind, id, name)| {
            let path = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}/{name}")
            };
            Entry {
                blob: blobs.get(&id).cloned(),
                locked_by: locks
                    .iter()
                    .find(|l| l.path == path)
                    .map(|l| l.owner.clone()),
                name,
                path,
                kind,
            }
        })
        .collect();
    // git sorts by bytes; people look for the directories first.
    entries.sort_by_key(|e| (e.kind != "dir", e.name.to_lowercase()));
    Ok(Listing {
        commit: Some(commit),
        path: path.to_string(),
        entries,
    })
}

/// The blob at a path. `None` if there is no **file** there.
pub fn blob_at(git: &Git, lfs: &LfsStore, commit: &str, path: &str) -> Result<Option<Blob>> {
    check_path(path)?;
    let raw = git.run(&["--literal-pathspecs", "ls-tree", "-z", commit, "--", path])?;
    let Some((kind, id, _)) = parse_tree(&raw)?.into_iter().next() else {
        return Ok(None);
    };
    if !matches!(kind, "file" | "link") {
        return Ok(None);
    }
    Ok(blobs(git, lfs, &[&id])?.remove(&id))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileView {
    pub commit: String,
    pub path: String,
    pub blob: Blob,
    /// `null` for a file that is binary or too long to show.
    pub text: Option<String>,
    pub lock: Option<FileLock>,
}

pub fn view(git: &Git, lfs: &LfsStore, reference: &str, path: &str) -> Result<FileView> {
    let missing = || GitGitError::NotFound(format!("file `{path}`"));
    let commit = commit_of(git, reference)?.ok_or_else(missing)?;
    let blob = blob_at(git, lfs, &commit, path)?.ok_or_else(missing)?;
    let mut text = None;
    if blob.lfs.is_none() && blob.size <= MAX_TEXT_BYTES {
        let raw = git.run(&["cat-file", "blob", &blob.id])?;
        if !raw[..raw.len().min(BINARY_PROBE)].contains(&0) {
            text = String::from_utf8(raw).ok();
        }
    }
    Ok(FileView {
        commit,
        path: path.to_string(),
        blob,
        text,
        lock: lfs.locks()?.into_iter().find(|l| l.path == path),
    })
}

/// One commit that changed a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    pub commit: String,
    pub author: String,
    pub at: i64,
    pub subject: String,
    /// The name the file had then.
    pub path: String,
    /// `null` where the commit deleted it.
    pub blob: Option<Blob>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Versions {
    pub versions: Vec<Version>,
    /// Whether there are older ones.
    pub more: bool,
}

/// The versions of one file, newest first, through its renames.
pub fn versions(
    git: &Git,
    lfs: &LfsStore,
    reference: &str,
    path: &str,
    skip: usize,
    limit: usize,
) -> Result<Versions> {
    check_path(path)?;
    if skip > MAX_SKIP {
        return Err(GitGitError::InvalidRequest(format!(
            "`skip` can be at most {MAX_SKIP}"
        )));
    }
    let Some(commit) = commit_of(git, reference)? else {
        return Ok(Versions {
            versions: Vec::new(),
            more: false,
        });
    };
    let limit = limit.clamp(1, MAX_VERSIONS);
    let want = skip + limit + 1;
    let mut found = history(git, &commit, path, want)?;
    let more = found.len() >= want;
    found.truncate(skip + limit);
    let mut found = found.split_off(skip.min(found.len()));
    let ids: Vec<&str> = found.iter().map(|(_, id)| id.as_str()).collect();
    let blobs = blobs(git, lfs, &ids)?;
    for (version, id) in &mut found {
        version.blob = blobs.get(id).cloned();
    }
    Ok(Versions {
        versions: found.into_iter().map(|(v, _)| v).collect(),
        more,
    })
}

/// At least the newest `want` versions, or all there are.
fn history(git: &Git, commit: &str, path: &str, want: usize) -> Result<Vec<(Version, String)>> {
    // Not `--skip`: a rename among the skipped commits would not be followed.
    let mut count = want;
    loop {
        let (mut found, commits) = log(git, commit, path, count)?;
        // git also lists, and counts, the merges that took one side's file.
        found.retain(|(v, _)| !v.path.is_empty());
        if found.len() >= want || commits < count {
            return Ok(found);
        }
        count = count.saturating_mul(4);
    }
}

/// The commits git lists, and how many they are.
fn log(
    git: &Git,
    commit: &str,
    path: &str,
    count: usize,
) -> Result<(Vec<(Version, String)>, usize)> {
    let count = format!("--max-count={count}");
    let raw = git.run(&[
        "--literal-pathspecs",
        "log",
        "--follow",
        "-M",
        // A merge has a version of its own only where it differs from both
        // sides, as when it resolved a conflict.
        "-c",
        "--raw",
        "-z",
        "--no-abbrev",
        "--no-show-signature",
        "--format=%x01%H%x1f%an%x1f%at%x1f%s",
        &count,
        commit,
        "--",
        path,
    ])?;
    let found = parse_log(&raw);
    let commits = found.len();
    Ok((found, commits))
}

/// Each commit with the blob it left behind.
fn parse_log(raw: &[u8]) -> Vec<(Version, String)> {
    let mut out: Vec<(Version, String)> = Vec::new();
    let mut fields = split_nul(raw).into_iter();
    while let Some(field) = fields.next() {
        if let Some(head) = field.strip_prefix('\x01') {
            let mut parts = head.splitn(4, '\x1f').map(str::to_string);
            let mut next = || parts.next().unwrap_or_default();
            let version = Version {
                commit: next(),
                author: next(),
                at: next().parse::<i64>().unwrap_or(0) * 1000,
                subject: next(),
                path: String::new(),
                blob: None,
            };
            out.push((version, ZERO_ID.to_string()));
        } else if let Some(meta) = field.trim_start().strip_prefix(':') {
            // One more colon, mode and id for each further parent.
            let modes = meta.trim_start_matches(':');
            let parents = 1 + meta.len() - modes.len();
            let parts: Vec<&str> = modes.split(' ').collect();
            let mut path = fields.next().unwrap_or_default();
            if parents == 1 && parts.last().is_some_and(|s| s.starts_with(['R', 'C'])) {
                path = fields.next().unwrap_or_default();
            }
            if let (Some((version, id)), Some(new)) = (out.last_mut(), parts.get(2 * parents + 1)) {
                version.path = path;
                *id = (*new).to_string();
            }
        }
    }
    out
}
