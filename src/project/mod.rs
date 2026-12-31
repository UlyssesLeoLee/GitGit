//! C1 and C2 — what a repository enforces, and its merge requests
//! (ADR-0032).
//!
//! Kept as files under `<repos_dir>/.gitgit/projects/<repo>/`, next to the
//! identity store. One lock file per repository serialises every change,
//! across the command line and the server.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::config::validate_repo_name;
use crate::error::{GitGitError, Result};
use crate::identity::{now_unix_ms, IdentityStore, Principal};
use crate::lfs::LfsStore;

pub mod codeowners;
pub mod command;
pub mod commit;
pub mod diff;
pub mod files;
pub mod git;
pub mod mr;
pub mod push;
pub mod rules;
pub mod service;

use mr::MergeRequest;
use rules::Settings;

#[derive(Debug, Clone)]
pub struct ProjectStore {
    root: PathBuf,
}

/// Held while a repository's files change. Dropping it unlocks.
pub struct RepoLock(#[allow(dead_code)] File);

impl ProjectStore {
    pub fn for_repos_dir(repos_dir: &Path) -> Self {
        Self {
            root: repos_dir.join(".gitgit"),
        }
    }

    fn dir(&self, repo: &str) -> Result<PathBuf> {
        validate_repo_name(repo)?;
        Ok(self.root.join("projects").join(repo))
    }

    /// The large files of a repository, and its file locks.
    pub fn lfs(&self, repo: &str) -> Result<LfsStore> {
        Ok(LfsStore::new(self.dir(repo)?.join("lfs")))
    }

    /// A new directory for one push being checked.
    pub fn incoming(&self) -> Result<PathBuf> {
        let dir = self
            .root
            .join("incoming")
            .join(uuid::Uuid::new_v4().simple().to_string());
        std::fs::create_dir_all(dir.join("objects").join("pack"))?;
        Ok(dir)
    }

    pub fn lock(&self, repo: &str) -> Result<RepoLock> {
        let file = self.lock_file(repo, "lock")?;
        file.lock()?;
        Ok(RepoLock(file))
    }

    /// Held by a push from its first check until its references are
    /// updated. Pushes share it, and it is not [`Self::lock`]: a long push
    /// holds up neither the console nor other pushes.
    pub fn pushing(&self, repo: &str) -> Result<RepoLock> {
        let file = self.lock_file(repo, "pushes")?;
        file.lock_shared()?;
        Ok(RepoLock(file))
    }

    /// Waits for the pushes under way and keeps new ones waiting. Take it
    /// **before** [`Self::lock`], as a push does.
    pub fn no_pushes(&self, repo: &str) -> Result<RepoLock> {
        let file = self.lock_file(repo, "pushes")?;
        file.lock()?;
        Ok(RepoLock(file))
    }

    fn lock_file(&self, repo: &str, name: &str) -> Result<File> {
        let dir = self.dir(repo)?;
        std::fs::create_dir_all(&dir)?;
        Ok(OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(name))?)
    }

    /// A **missing** file is no rules. An **unreadable** one is an error:
    /// reading it as "no rules" would open every branch.
    pub fn settings(&self, repo: &str) -> Result<Settings> {
        let path = self.dir(repo)?.join("settings.json");
        if !path.try_exists()? {
            return Ok(Settings::default());
        }
        let _lock = self.lock(repo)?;
        self.settings_locked(repo)
    }

    /// For callers that hold the lock already.
    pub fn settings_locked(&self, repo: &str) -> Result<Settings> {
        Ok(read_json(&self.dir(repo)?.join("settings.json"))?.unwrap_or_default())
    }

    /// Change the settings. With `revision`, only if they are still the
    /// ones the caller read.
    pub fn update_settings(
        &self,
        identity: &IdentityStore,
        actor: &str,
        repo: &str,
        revision: Option<u64>,
        what: &str,
        edit: impl FnOnce(&mut Settings) -> Result<()>,
    ) -> Result<Settings> {
        let directory = identity.load()?;
        let _lock = self.lock(repo)?;
        let mut settings = self.settings_locked(repo)?;
        if revision.is_some_and(|r| r != settings.revision) {
            return Err(GitGitError::Conflict(
                "the settings were changed by someone else; reload and try again".to_string(),
            ));
        }
        edit(&mut settings)?;
        settings.validate(&directory)?;
        settings.revision += 1;
        // Recorded first, for the reason given in `IdentityStore::change`.
        identity.audit(actor, "repo.settings", repo, what)?;
        write_json(&self.dir(repo)?.join("settings.json"), &settings)?;
        Ok(settings)
    }

    /// Start a **new** repository: its default branch is protected, and
    /// anything an earlier repository of the same name left is set aside.
    pub fn register(&self, repo: &str, default_branch: Option<&str>) -> Result<()> {
        let dir = self.dir(repo)?;
        if dir.try_exists()? {
            let aside = format!("{repo}.replaced-{}", now_unix_ms());
            std::fs::rename(&dir, self.root.join("projects").join(aside))?;
        }
        let _lock = self.lock(repo)?;
        let settings = Settings::for_new_repo(default_branch.unwrap_or("main"));
        write_json(&dir.join("settings.json"), &settings)
    }

    // ─── Merge requests. The caller holds the lock. ───────────────────

    fn mr_path(&self, repo: &str, iid: u64) -> Result<PathBuf> {
        Ok(self
            .dir(repo)?
            .join("merge_requests")
            .join(format!("{iid}.json")))
    }

    pub fn merge_request(&self, repo: &str, iid: u64) -> Result<MergeRequest> {
        read_json(&self.mr_path(repo, iid)?)?
            .ok_or_else(|| GitGitError::NotFound(format!("merge request !{iid}")))
    }

    pub fn save_merge_request(&self, repo: &str, mr: &MergeRequest) -> Result<()> {
        let path = self.mr_path(repo, mr.iid)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_json(&path, mr)
    }

    /// Every merge request, newest first.
    pub fn merge_requests(&self, repo: &str) -> Result<Vec<MergeRequest>> {
        let mut out: Vec<MergeRequest> = Vec::new();
        let entries = match std::fs::read_dir(self.dir(repo)?.join("merge_requests")) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json") {
                out.extend(read_json::<MergeRequest>(&path)?);
            }
        }
        out.sort_by_key(|mr| std::cmp::Reverse(mr.iid));
        Ok(out)
    }
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    serde_json::from_slice(&raw)
        .map(Some)
        .map_err(|e| GitGitError::Identity(format!("{} is not readable: {e}", path.display())))
}

pub(crate) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let body = serde_json::to_vec_pretty(value)
        .map_err(|e| GitGitError::Identity(format!("serialize: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(&body)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The bootstrap administrator needs no identity store, so a damaged one
/// does not stop them (ADR-0031 §2.7).
pub fn directory_for(
    identity: &IdentityStore,
    who: &Principal,
) -> Result<crate::identity::Directory> {
    match identity.load() {
        Err(_) if matches!(who, Principal::Root { .. }) => Ok(Default::default()),
        other => other,
    }
}
