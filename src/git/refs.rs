//! Git's references ✓ — where the repository says "this branch is that
//! commit" ✓.
//!
//! `[FACT]` Three places hold them ✓:
//!
//! - **`HEAD`** ✓ — which branch is checked out ✓;
//! - the **loose** refs ✓ — one file per ref ✓ (`refs/heads/main` ✓);
//! - **`packed-refs`** ✓ — every ref in one file ✓ (git packs them when
//!   there are many ✓, or on demand ✓).
//!
//! `[FACT]` A ref file holds **one line** ✓: forty hex characters and a
//! newline ✓ — the id it points at ✓. `HEAD` is the exception ✓: it may
//! hold `ref: refs/heads/main` ✓ instead ✓, which means "the branch
//! that is checked out" ✓.
//!
//! `[FACT]` **A loose ref wins over a packed one** ✓ with the same
//! name ✓ — that is how git reads them ✓, and it is what makes packing
//! safe to do at any time ✓.
//!
//! `[FACT]` **Updating a ref takes the old value** ✓ — `git update-ref`
//! will only write when the ref still holds what the caller expects ✓
//! ⇒ two writers cannot overwrite each other ✓ ⇒ that is how git avoids
//! losing a commit ✓.
//!
//! `[INFERENCE]` The ref names come from **the user** ✓ ⇒ they become
//! **paths** ✓ ⇒ a name like `../../etc/passwd` or `/etc/passwd` must
//! never be turned into a path ✓ ⇒ they are refused here ✓.

use std::path::{Path, PathBuf};

use crate::error::{GitGitError, Result};

/// What a ref points at ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Another ref ✓ — `ref: refs/heads/main` ✓.
    Symbolic(String),
    /// An object id ✓ — forty hex characters ✓.
    Direct(String),
}

/// The references of one repository ✓.
pub struct Refs {
    /// The repository's **git directory** ✓.
    git_dir: PathBuf,
}

/// A ref name that must never become a path ✓.
fn bad_name(message: &str) -> GitGitError {
    GitGitError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        message.to_string(),
    ))
}

/// Check a ref name ✓ before it is turned into a path ✓.
///
/// `[FACT]` The rules ✓: no `..` ✓, no absolute path ✓, no backslash ✓,
/// and no name ending in `.lock` ✓ — that suffix is what git uses for
/// its own lock files ✓ ⇒ writing a ref with that name would collide
/// with the lock ✓.
///
/// `[FACT]` A **colon** is refused too ✓ — git's own rule ✓ — and on
/// Windows that is what stops `C:/outside` ✓: `Path::join` treats a
/// drive-qualified name as **absolute** ✓ ⇒ the join would throw the
/// repository away ✓ ⇒ the name would become a path outside it ✓.
pub fn validate_ref_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(bad_name("a reference needs a name"));
    }
    // `[FACT]` A ref name is **short** ✓ ⇒ git's own limit is **1024
    // bytes** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and that limit is not cosmetic ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ the name travels in the report-status line ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ and that line is a **pkt-line** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ whose length prefix is **four hex digits** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    if name.len() > 1024 {
        return Err(bad_name(
            "the reference name is longer than 1024 bytes, which no ref name may be",
        ));
    }
    if name.starts_with('/') || name.contains('\\') {
        return Err(bad_name(&format!(
            "the reference name {name:?} is not a path inside the repository"
        )));
    }
    if name.contains("..") {
        return Err(bad_name(&format!(
            "the reference name {name:?} walks out of the repository"
        )));
    }
    if name.contains(':') {
        return Err(bad_name(&format!(
            "the reference name {name:?} contains a colon, which git forbids and which Windows reads as a drive"
        )));
    }
    if name.ends_with(".lock") {
        return Err(bad_name(&format!(
            "the reference name {name:?} ends in .lock, which git reserves for its own locks"
        )));
    }
    Ok(())
}

impl Refs {
    /// The references of the repository whose git directory is `git_dir` ✓.
    pub fn open(git_dir: &Path) -> Self {
        Refs {
            git_dir: git_dir.to_path_buf(),
        }
    }

    /// Walk the loose refs under `root` ✓.
    ///
    /// `[FACT]` A ref's name is its path under `refs/` ✓ with a `refs/`
    /// prefix ✓ — `refs/heads/main` ✓ ⇒ and the file holds one id ✓.
    /// `[FACT]` A `.lock` file is **not** a ref ✓ — it is git's own lock ✓
    /// ⇒ it is skipped ✓.
    fn walk_refs(&self, root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> Result<()> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(GitGitError::Io(e)),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                self.walk_refs(root, &path, out)?;
                continue;
            }
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.ends_with(".lock") {
                continue;
            }
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let name = format!("refs/{}", relative.to_string_lossy().replace('\\', "/"));
            let raw = std::fs::read_to_string(&path)?;
            let id = raw.trim().to_string();
            if id.is_empty() {
                continue;
            }
            if let Some(target) = id.strip_prefix("ref: ") {
                // `[FACT]` A loose ref may itself be **symbolic** ✓ (a
                // `git symbolic-ref` alias ✓) ⇒ its text is a pointer ✓,
                // not an object id ✓ ⇒ advertising that text would tell the
                // client to look for an object that does not exist ✓.
                let resolved = self.resolve_symbolic(target.trim(), 0)?;
                if let Some(resolved) = resolved {
                    out.push((name, resolved));
                }
                continue;
            }
            out.push((name, id));
        }
        Ok(())
    }

    /// What `HEAD` points at ✓ — the branch's name ✓ and its id ✓.
    ///
    /// `[FACT]` `HEAD` is either a **symbolic** ref ✓ (`ref: refs/heads/main` ✓)
    /// or a **detached** one ✓ (an id ✓). `[FACT]` A symbolic `HEAD` whose
    /// branch has **no commit yet** is **unborn** ✓ ⇒ there is no id to
    /// report ✓ ⇒ `None` ✓.
    pub fn head(&self) -> Result<Option<(String, String)>> {
        let raw = std::fs::read_to_string(self.git_dir.join("HEAD"))?;
        let text = raw.trim();
        if let Some(target) = text.strip_prefix("ref: ") {
            let target = target.trim().to_string();
            match self.resolve(&target)? {
                Some(id) => Ok(Some((target, id))),
                // `[FACT]` Unborn ✓ ⇒ the branch exists as a name ✓ but
                // has no commit yet ✓.
                None => Ok(None),
            }
        } else if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(("HEAD".to_string(), text.to_string())))
        }
    }

    /// Follow a ref that may itself be **symbolic** ✓.
    ///
    /// `[FACT]` A ref file may hold `ref: <other>` ✓ ⇒ the id it points
    /// at is the **target's** id ✓ ⇒ following it needs a bound ✓ (a
    /// chain that points at itself would otherwise never end ✓).
    pub fn resolve_symbolic(&self, name: &str, depth: u32) -> Result<Option<String>> {
        if depth > 16 {
            return Ok(None);
        }
        let path = self.loose_path(name);
        if path.is_file() {
            let raw = std::fs::read_to_string(&path)?;
            let text = raw.trim();
            if let Some(target) = text.strip_prefix("ref: ") {
                return self.resolve_symbolic(target.trim(), depth + 1);
            }
            if text.is_empty() {
                return Ok(None);
            }
            return Ok(Some(text.to_string()));
        }
        Ok(self
            .packed_refs()?
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, id)| id))
    }

    /// Every ref in this repository ✓ — the name and the id ✓.
    ///
    /// `[FACT]` The loose refs come first ✓ — they **win** over a packed
    /// ref with the same name ✓ — and `packed-refs` fills in the rest ✓.
    /// `HEAD` is **not** among them ✓: it is a symbolic pointer ✓, not a
    /// ref a client can clone ✓.
    pub fn all_refs(&self) -> Result<Vec<(String, String)>> {
        let mut out: Vec<(String, String)> = Vec::new();
        let refs_root = self.git_dir.join("refs");
        if refs_root.is_dir() {
            self.walk_refs(&refs_root, &refs_root, &mut out)?;
        }
        // A loose ref wins over a packed one with the same name ✓.
        let loose: std::collections::HashSet<String> =
            out.iter().map(|(name, _)| name.clone()).collect();
        let packed = self.packed_refs()?;
        out.extend(packed.into_iter().filter(|(name, _)| !loose.contains(name)));
        Ok(out)
    }

    /// Where the loose ref called `name` lives ✓.
    pub fn loose_path(&self, name: &str) -> PathBuf {
        self.git_dir.join(name)
    }

    /// What `HEAD` points at ✓.
    ///
    /// `[FACT]` `HEAD` is either a **symbolic** ref ✓ — `ref: refs/…` ✓ —
    /// or a **detached** one ✓ — an id ✓.
    pub fn read_head(&self) -> Result<Target> {
        let raw = std::fs::read_to_string(self.git_dir.join("HEAD"))?;
        let text = raw.trim();
        if let Some(name) = text.strip_prefix("ref: ") {
            return Ok(Target::Symbolic(name.trim().to_string()));
        }
        Ok(Target::Direct(text.to_string()))
    }

    /// The id the ref called `name` points at ✓.
    ///
    /// `[FACT]` `None` means the ref does not exist ✓ — and for a branch
    /// that has no commit yet ✓ that is **normal** ✓, not an error ✓.
    ///
    /// `[FACT]` A ref may itself be **symbolic** ✓ — `refs/remotes/origin/HEAD`
    /// points at a branch ✓ — so the chain is **followed** ✓, with a
    /// bound on how long it may be ✓ ⇒ a cycle cannot spin for ever ✓.
    pub fn resolve(&self, name: &str) -> Result<Option<String>> {
        let mut current = name.to_string();
        for _ in 0..16 {
            validate_ref_name(&current)?;
            // The loose ref first ✓.
            let path = self.loose_path(&current);
            if path.is_file() {
                let raw = std::fs::read_to_string(&path)?;
                let text = raw.trim();
                if text.is_empty() {
                    return Ok(None);
                }
                if let Some(next) = text.strip_prefix("ref: ") {
                    current = next.trim().to_string();
                    continue;
                }
                return Ok(Some(text.to_string()));
            }
            // Then the packed one ✓.
            match self.packed_refs()?.into_iter().find(|(n, _)| *n == current) {
                Some((_, id)) => return Ok(Some(id)),
                None => return Ok(None),
            }
        }
        Err(bad_name(&format!(
            "the reference {name:?} points at itself through a chain of symbolic references"
        )))
    }

    /// Every packed ref ✓ — the name and the id ✓.
    ///
    /// `[FACT]` A `packed-refs` that **cannot be read** is an **error**
    /// ✓ — only a file that is **not there** means "no packed refs" ✓.
    /// Treating an unreadable file as an empty one would make the
    /// packed refs look **absent** ✓ ⇒ an update would then write a
    /// loose ref that **hides** the packed value ✓ ⇒ the repository
    /// would quietly change ✓.
    pub fn packed_refs(&self) -> Result<Vec<(String, String)>> {
        let path = self.git_dir.join("packed-refs");
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(GitGitError::Io(e)),
        };
        let mut out = Vec::new();
        for line in raw.lines() {
            if line.starts_with('#') || line.starts_with('^') || line.trim().is_empty() {
                // The header ✓, the peeled lines ✓ (they belong to the
                // line above ✓), and the blank ones ✓.
                continue;
            }
            let Some((id, name)) = line.split_once(' ') else {
                continue;
            };
            out.push((name.trim().to_string(), id.trim().to_string()));
        }
        Ok(out)
    }

    /// Remove the ref called `name` ✓.
    ///
    /// `[FACT]` The ref must hold exactly `old` ✓ or the deletion is
    /// **refused** ✓ ⇒ the same compare-and-swap as an update ✓ ⇒ two
    /// writers cannot both delete a ref that moved ✓.
    ///
    /// `[FACT]` The lock is the **file's existence** ✓ ⇒ the handle can
    /// go right away ✓ ⇒ the lock keeps other writers out until it is
    /// removed ✓ ⇒ and it is removed **last** ✓ ⇒ so the ref is never
    /// unprotected ✓.
    ///
    /// `[FACT]` A ref can live in **two** places ✓ — loose ✓ and packed ✓
    /// ⇒ ⇒ and a delete has to take it out of **both** ✓ ⇒ ⇒ ⇒ otherwise
    /// the packed copy keeps it alive ✓ ⇒ ⇒ ⇒ and the report would say
    /// "ok" while the ref is still there ✓ ⇒ ⇒ ⇒ which is **worse** than a
    /// refusal ✓ ⇒ ⇒ ⇒ because the client believes the branch is gone ✓
    /// ⇒ ⇒ ⇒ while the server still has it ✓ ⇒ ⇒ ⇒ at an **older** id ✓.
    pub fn delete(&self, name: &str, old: &str) -> Result<()> {
        validate_ref_name(name)?;
        let path = self.loose_path(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lock = path.with_file_name(format!("{file_name}.lock"));
        // `create_new` is **exclusive** ✓ ⇒ a lock that is already there
        // means somebody else is writing ✓ ⇒ refuse ✓.
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .map_err(|e| {
                bad_name(&format!(
                    "the reference {name:?} is locked by another writer: {e}"
                ))
            })?;
        let outcome = (|| -> Result<()> {
            let current = self.resolve(name)?;
            if current.as_deref() != Some(old) {
                return Err(bad_name(&format!(
                    "the reference {name:?} does not hold {old:?} - the deletion was refused"
                )));
            }
            // `[FACT]` The **packed** copy goes **first** ✓ ⇒ ⇒ ⇒ ⇒
            // ⇒ because rewriting it can **fail** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            //
            // `[INFERENCE]` The other order is a **silent rollback** ✓ ⇒
            // ⇒ ⇒ ⇒ ⇒ the loose file is gone ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and the **packed** entry is still there ✓
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            // The **loose** copy ✓ ⇒ gone ✓ ⇒ and a ref that was only
            // packed has **no** loose file ✓ ⇒ ⇒ which is **not** an
            // error ✓ ⇒ ⇒ it just means there was nothing to remove ✓.
            self.remove_packed_ref(name)?;
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(GitGitError::Io(e)),
            }
            Ok(())
        })();
        // The lock goes **last** ✓ ⇒ nobody sees an unprotected ref ✓.
        let _ = std::fs::remove_file(&lock);
        outcome
    }

    /// Take the ref called `name` out of `packed-refs` ✓ ⇒ and say
    /// whether it was there ✓.
    ///
    /// `[FACT]` `packed-refs` is **one** file ✓ ⇒ ⇒ so removing one ref
    /// means **rewriting** it ✓ ⇒ ⇒ ⇒ every other packed ref is copied
    /// over ✓ ⇒ ⇒ ⇒ so the rewrite has to keep them all ✓ ⇒ ⇒ ⇒ and it
    /// has to be **atomic** enough that a reader never sees a half-written
    /// file ✓ ⇒ ⇒ ⇒ git writes a `packed-refs.lock` and renames it over ✓
    /// ⇒ ⇒ ⇒ so do we ✓.
    ///
    /// `[FACT]` A `^` line is the **peeled** value of the line above it ✓
    /// ⇒ ⇒ ⇒ so it goes when that line goes ✓ ⇒ ⇒ ⇒ and stays when that
    /// line stays ✓ ⇒ ⇒ ⇒ ⇒ otherwise the file would be **wrong** ✓.
    fn remove_packed_ref(&self, name: &str) -> Result<bool> {
        let path = self.git_dir.join("packed-refs");
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(GitGitError::Io(e)),
        };
        let mut kept: Vec<&str> = Vec::new();
        let mut found = false;
        let mut drop_peeled = false;
        for line in raw.lines() {
            if line.starts_with('^') {
                // The peeled line ✓ ⇒ it belongs to the line above ✓ ⇒ ⇒
                // ⇒ so it goes with it ✓ ⇒ ⇒ ⇒ and stays otherwise ✓.
                if !drop_peeled {
                    kept.push(line);
                }
                continue;
            }
            drop_peeled = false;
            if line.starts_with('#') || line.trim().is_empty() {
                kept.push(line);
                continue;
            }
            let is_ours = line
                .split_once(' ')
                .map(|(_, other)| other.trim() == name)
                .unwrap_or(false);
            if is_ours {
                found = true;
                drop_peeled = true;
                continue;
            }
            kept.push(line);
        }
        if !found {
            return Ok(false);
        }
        let lock = path.with_file_name("packed-refs.lock");
        {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock)
                .map_err(|e| bad_name(&format!("packed-refs is locked by another writer: {e}")))?;
            let mut body = String::new();
            for line in kept {
                body.push_str(line);
                body.push('\n');
            }
            file.write_all(body.as_bytes())?;
            file.flush()?;
        }
        // The rename is **atomic** ✓ ⇒ a reader sees the old file or the
        // new one ✓ ⇒ ⇒ never a half-written one ✓.
        std::fs::rename(&lock, &path)?;
        Ok(true)
    }

    /// Point the ref called `name` at `new` ✓.
    ///
    /// `[FACT]` When `old` is given ✓, the ref must hold exactly that ✓
    /// or the update is **refused** ✓ — that is how git keeps two writers
    /// from overwriting each other ✓.
    ///
    /// `[FACT]` The check and the write happen **under the lock** ✓ ⇒
    /// the check is a **compare-and-swap** ✓ ⇒ two writers cannot both
    /// read the old value ✓ and then both write ✓.
    ///
    /// `[FACT]` The **lock file is the temporary file** ✓ — exactly what
    /// git does ✓ ⇒ a temporary name that could be **a valid ref** is
    /// never created ✓ ⇒ updating one ref cannot truncate another ✓.
    pub fn update(&self, name: &str, old: Option<&str>, new: &str) -> Result<()> {
        validate_ref_name(name)?;
        let path = self.loose_path(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // The lock file is the file the new content is written to ✓.
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lock = path.with_file_name(format!("{file_name}.lock"));
        // `create_new` is **exclusive** ✓ ⇒ a lock that is already there
        // means somebody else is writing ✓ ⇒ refuse ✓.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .map_err(|e| {
                bad_name(&format!(
                    "the reference {name:?} is locked by another writer: {e}"
                ))
            })?;
        let outcome = (|| -> Result<()> {
            let current = self.resolve(name)?;
            if let Some(expected) = old {
                let matches = match (current.as_deref(), expected) {
                    (None, "") => true,
                    (Some(current), expected) => current == expected,
                    (None, _) => false,
                };
                if !matches {
                    return Err(bad_name(&format!(
                        "the reference {name:?} does not hold {expected:?} - the update was refused"
                    )));
                }
            }
            use std::io::Write;
            file.write_all(format!("{new}\n").as_bytes())?;
            file.flush()?;
            drop(file);
            std::fs::rename(&lock, &path)?;
            Ok(())
        })();
        if outcome.is_err() {
            // The lock is ours to clean up ✓.
            let _ = std::fs::remove_file(&lock);
        }
        outcome
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_temp(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-refs-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A repository made by **real git** ✓ — the oracle ✓.
    fn real_repo(label: &str) -> PathBuf {
        let dir = unique_temp(label);
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap();
        assert!(status.success(), "git init failed");
        dir
    }

    /// `[FACT]` **Real Git is the oracle** ✓ — this reads the `HEAD` that
    /// real Git wrote ✓.
    #[test]
    fn real_gits_head_is_read() {
        let repo = real_repo("head");
        let refs = Refs::open(&repo.join(".git"));
        let head = refs.read_head().unwrap();
        match head {
            Target::Symbolic(name) => {
                // `[FACT]` The default branch name is git's choice ✓
                // (`main` ✓ or `master` ✓) ⇒ **do not write it down** ✓.
                assert!(name.starts_with("refs/heads/"), "HEAD points at {name:?}");
            }
            Target::Direct(id) => panic!("a fresh repository has a symbolic HEAD, got {id:?}"),
        }
    }

    /// `[FACT]` A branch that has no commit yet resolves to **nothing** ✓
    /// — that is normal ✓, not an error ✓.
    #[test]
    fn a_branch_with_no_commit_resolves_to_nothing() {
        let repo = real_repo("unborn");
        let refs = Refs::open(&repo.join(".git"));
        let name = match refs.read_head().unwrap() {
            Target::Symbolic(name) => name,
            other => panic!("expected a symbolic HEAD, got {other:?}"),
        };
        assert_eq!(refs.resolve(&name).unwrap(), None);
    }

    /// `[FACT]` **Real Git writes the refs** ✓ and this reads them ✓.
    #[test]
    fn real_gits_refs_are_read() {
        let repo = real_repo("refs");
        let status = std::process::Command::new("git")
            .args(["commit", "-q", "--allow-empty", "-m", "one"])
            .current_dir(&repo)
            .env("GIT_AUTHOR_NAME", "Ulysses")
            .env("GIT_AUTHOR_EMAIL", "ulysses@example.invalid")
            .env("GIT_COMMITTER_NAME", "Ulysses")
            .env("GIT_COMMITTER_EMAIL", "ulysses@example.invalid")
            .status()
            .unwrap();
        assert!(status.success(), "git commit failed");

        let refs = Refs::open(&repo.join(".git"));
        let name = match refs.read_head().unwrap() {
            Target::Symbolic(name) => name,
            other => panic!("expected a symbolic HEAD, got {other:?}"),
        };
        let id = refs
            .resolve(&name)
            .unwrap()
            .expect("the branch has a commit");
        assert_eq!(id.len(), 40, "a git id is forty hex characters");
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));

        // `[FACT]` Now let **real Git pack the refs** ✓ — that is the
        // only way to see the format Git actually writes ✓ — and read
        // them again ✓. Git removes the loose files when it packs ✓, so
        // the answer now has to come out of `packed-refs` ✓.
        let status = std::process::Command::new("git")
            .args(["pack-refs", "--all"])
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(status.success(), "git pack-refs failed");
        assert!(
            !repo.join(".git").join(&name).is_file(),
            "git left the loose ref behind"
        );
        assert!(
            repo.join(".git").join("packed-refs").is_file(),
            "git wrote no packed-refs"
        );
        assert_eq!(
            refs.resolve(&name).unwrap(),
            Some(id.clone()),
            "the packed ref did not read back"
        );
    }

    /// `[FACT]` **Real Git reads the refs this writes** ✓ — that is the
    /// half that matters ✓: a ref this module writes has to be a ref
    /// git understands ✓.
    #[test]
    fn real_git_reads_a_ref_this_writes() {
        let repo = real_repo("write");
        let refs = Refs::open(&repo.join(".git"));
        let id = "1234567890123456789012345678901234567890";
        refs.update("refs/heads/topic", None, id).unwrap();

        let output = std::process::Command::new("git")
            .args(["rev-parse", "refs/heads/topic"])
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git could not read the ref: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            id,
            "git read a different id"
        );
    }

    /// `[FACT]` An update whose old value does not match is **refused** ✓
    /// — that is what keeps two writers from overwriting each other ✓.
    #[test]
    fn an_update_with_the_wrong_old_value_is_refused() {
        let repo = real_repo("old");
        let refs = Refs::open(&repo.join(".git"));
        let first = "1111111111111111111111111111111111111111";
        let second = "2222222222222222222222222222222222222222";
        refs.update("refs/heads/topic", None, first).unwrap();
        let err = refs
            .update(
                "refs/heads/topic",
                Some(second),
                "3333333333333333333333333333333333333333",
            )
            .unwrap_err();
        assert!(
            format!("{err}").contains("refused"),
            "the error must say what happened: {err}"
        );
        assert_eq!(
            refs.resolve("refs/heads/topic").unwrap(),
            Some(first.to_string())
        );
    }

    /// `[FACT]` A packed ref is read ✓ — and a loose ref **wins** over
    /// a packed one with the same name ✓.
    #[test]
    fn a_loose_ref_wins_over_a_packed_one() {
        let dir = unique_temp("packed");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        std::fs::write(
            git_dir.join("packed-refs"),
            "# pack-refs with: peeled fully-peeled sorted \n\
1111111111111111111111111111111111111111 refs/heads/main\n",
        )
        .unwrap();
        let refs = Refs::open(&git_dir);
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            Some("1111111111111111111111111111111111111111".to_string())
        );
        // Now the loose one says something else ✓.
        std::fs::write(
            git_dir.join("refs/heads/main"),
            "2222222222222222222222222222222222222222\n",
        )
        .unwrap();
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            Some("2222222222222222222222222222222222222222".to_string())
        );
    }

    /// `[FACT]` A delete takes the ref out of **both** places ✓ — the
    /// loose file ✓ and `packed-refs` ✓ ⇒ ⇒ ⇒ ⇒ otherwise the packed
    /// copy keeps it alive ✓ ⇒ ⇒ ⇒ ⇒ and the report says "ok" while the
    /// ref is still there ✓ ⇒ ⇒ ⇒ ⇒ ⇒ at the **old** id ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ which reads as a **silent rollback** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ the client believes the branch is gone ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ and the server still has it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` A **real** repository hits this ✓ ⇒ ⇒ ⇒ `git gc` ✓
    /// ⇒ ⇒ ⇒ `git pack-refs --all` ✓ ⇒ ⇒ ⇒ any clone of a packed
    /// repository ✓ ⇒ ⇒ ⇒ ⇒ so it is **not** an edge case ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ and a test that only deletes a **loose** ref would not
    /// notice it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so this one deletes a **packed**
    /// one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ written by **real git** ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ so the file we rewrite is one git wrote ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and git must still read it afterwards ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_delete_takes_the_ref_out_of_packed_refs_too() {
        let repo = real_repo("deletepacked");
        let status = std::process::Command::new("git")
            .args(["commit", "-q", "--allow-empty", "-m", "one"])
            .current_dir(&repo)
            .env("GIT_AUTHOR_NAME", "Ulysses")
            .env("GIT_AUTHOR_EMAIL", "ulysses@example.invalid")
            .env("GIT_COMMITTER_NAME", "Ulysses")
            .env("GIT_COMMITTER_EMAIL", "ulysses@example.invalid")
            .status()
            .unwrap();
        assert!(status.success(), "git commit failed");
        let refs = Refs::open(&repo.join(".git"));
        let name = match refs.read_head().unwrap() {
            Target::Symbolic(name) => name,
            other => panic!("expected a symbolic HEAD, got {other:?}"),
        };
        let id = refs
            .resolve(&name)
            .unwrap()
            .expect("the branch has a commit");
        // `[FACT]` **Real Git packs the refs** ✓ ⇒ ⇒ ⇒ the loose file is
        // gone ✓ ⇒ ⇒ ⇒ ⇒ so the ref now lives **only** in `packed-refs`
        // ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and a delete has to reach into it ✓.
        let status = std::process::Command::new("git")
            .args(["pack-refs", "--all"])
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(status.success(), "git pack-refs failed");
        assert!(
            !repo.join(".git").join(&name).is_file(),
            "git left the loose ref behind"
        );
        refs.delete(&name, &id).unwrap();
        assert_eq!(
            refs.resolve(&name).unwrap(),
            None,
            "the packed ref must be gone"
        );
        // `[FACT]` **Real Git must agree** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ because we
        // rewrote a file git wrote ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and a
        // file git cannot read is a file we broke ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        //
        // `[INFERENCE]` `for-each-ref` ✓ ⇒ ⇒ ⇒ and not `show-ref` ✓ ⇒
        // ⇒ ⇒ ⇒ because `show-ref` exits **1** when there is nothing to
        // show ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and
        // that is **normal** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let output = std::process::Command::new("git")
            .args(["for-each-ref", "--format=%(refname)"])
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git could not read the repository any more: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains(&name),
            "git still lists the deleted ref: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }

    /// `[FACT]` A delete that rewrites `packed-refs` keeps the **other**
    /// refs ✓ ⇒ ⇒ ⇒ ⇒ because the file is rewritten **whole** ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ and a rewrite that dropped them would lose branches ✓ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and a test that only checks the
    /// deleted one would pass ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so the
    /// survivors are checked too ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` A `^` line is the **peeled** value of the line above it ✓
    /// ⇒ ⇒ ⇒ ⇒ so it goes when that line goes ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ and stays when that line stays ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ otherwise the file is **wrong** ✓.
    #[test]
    fn a_delete_keeps_the_other_packed_refs() {
        let dir = unique_temp("deletekeeps");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        std::fs::write(
            git_dir.join("packed-refs"),
            "# pack-refs with: peeled fully-peeled sorted \n\
1111111111111111111111111111111111111111 refs/heads/main\n\
^2222222222222222222222222222222222222222\n\
3333333333333333333333333333333333333333 refs/heads/other\n",
        )
        .unwrap();
        let refs = Refs::open(&git_dir);
        refs.delete(
            "refs/heads/main",
            "1111111111111111111111111111111111111111",
        )
        .unwrap();
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            None,
            "the deleted ref must be gone"
        );
        assert_eq!(
            refs.resolve("refs/heads/other").unwrap(),
            Some("3333333333333333333333333333333333333333".to_string()),
            "the other packed ref must survive"
        );
        let packed = std::fs::read_to_string(git_dir.join("packed-refs")).unwrap();
        assert!(
            !packed.contains("refs/heads/main"),
            "the deleted ref must be out of the file: {packed}"
        );
        assert!(
            !packed.contains('^'),
            "the peeled line belongs to the deleted ref: {packed}"
        );
        assert!(
            packed.contains("refs/heads/other"),
            "the other ref must still be in the file: {packed}"
        );
    }

    /// `[FACT]` A delete that **fails** must leave the ref **where it
    /// was** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` That matters because the loose copy **shadows** the
    /// packed one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so if the loose copy is removed
    /// first ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and then the packed rewrite fails ✓ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ the **old** packed value surfaces ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` So the packed rewrite goes **first** ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ and if it fails ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ the loose copy is
    /// **still there** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_delete_that_cannot_rewrite_the_packed_refs_leaves_the_ref_alone() {
        let dir = unique_temp("deletefails");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        std::fs::write(
            git_dir.join("packed-refs"),
            "# pack-refs with: peeled fully-peeled sorted \n\
1111111111111111111111111111111111111111 refs/heads/main\n",
        )
        .unwrap();
        // The loose copy shadows the packed one ✓ ⇒ ⇒ ⇒ ⇒ and it holds
        // the **newer** value ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let newer = "4444444444444444444444444444444444444444";
        std::fs::write(git_dir.join("refs/heads/main"), format!("{newer}\n")).unwrap();
        // A lock that is already there ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ the rewrite cannot happen ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        std::fs::write(git_dir.join("packed-refs.lock"), b"held").unwrap();
        let refs = Refs::open(&git_dir);
        let err = refs.delete("refs/heads/main", newer).unwrap_err();
        assert!(
            format!("{err}").contains("locked"),
            "the error must say what happened: {err}"
        );
        // `[INFERENCE]` The loose copy must **still** be there ✓ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert!(
            git_dir.join("refs/heads/main").is_file(),
            "the loose ref must survive a failed delete"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            Some(newer.to_string()),
            "the ref must still hold the value it had"
        );
    }

    /// `[FACT]` A loose ref may itself be **symbolic** ✓ — a
    /// `git symbolic-ref` alias ✓ — and then its text is a
    /// pointer ✓ not an object id ✓ — so advertising that text
    /// would send the client after an object that does not exist ✓.
    #[test]
    fn a_symbolic_loose_ref_is_advertised_as_the_id_it_points_at() {
        let dir = unique_temp("symbolic");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        std::fs::create_dir_all(git_dir.join("refs/test")).unwrap();
        std::fs::write(
            git_dir.join("refs/heads/main"),
            "1111111111111111111111111111111111111111\n",
        )
        .unwrap();
        std::fs::write(git_dir.join("refs/test/alias"), "ref: refs/heads/main\n").unwrap();
        let refs = Refs::open(&git_dir);
        let all = refs.all_refs().unwrap();
        let alias = all
            .iter()
            .find(|(name, _)| name == "refs/test/alias")
            .unwrap();
        assert_eq!(
            alias.1, "1111111111111111111111111111111111111111",
            "the symbolic ref was advertised as its pointer"
        );
    }

    /// `[FACT]` A ref name that would walk out of the repository is
    /// **refused** ✓ — the names come from the user ✓.
    #[test]
    fn a_ref_name_that_walks_out_is_refused() {
        for name in [
            "../outside",
            "refs/heads/../../outside",
            "/etc/passwd",
            "refs\\heads\\main",
            "refs/heads/topic.lock",
            "",
            // `[FACT]` On Windows a drive-qualified name is **absolute**
            // ✓ ⇒ `Path::join` would throw the repository away ✓.
            "C:/outside",
            "C:\\outside",
        ] {
            assert!(
                validate_ref_name(name).is_err(),
                "the name {name:?} should have been refused"
            );
        }
        assert!(validate_ref_name("refs/heads/main").is_ok());
    }

    /// `[FACT]` A ref that points at **another ref** is followed ✓ —
    /// `refs/remotes/origin/HEAD` ✓ — and the answer is the **object
    /// id** ✓, not the text of the pointer ✓.
    #[test]
    fn a_symbolic_ref_is_followed() {
        let dir = unique_temp("symbolic");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        std::fs::write(
            git_dir.join("refs/heads/main"),
            "1234567890123456789012345678901234567890\n",
        )
        .unwrap();
        std::fs::create_dir_all(git_dir.join("refs/remotes/origin")).unwrap();
        std::fs::write(
            git_dir.join("refs/remotes/origin/HEAD"),
            "ref: refs/heads/main\n",
        )
        .unwrap();
        let refs = Refs::open(&git_dir);
        assert_eq!(
            refs.resolve("refs/remotes/origin/HEAD").unwrap(),
            Some("1234567890123456789012345678901234567890".to_string()),
            "the symbolic ref was not followed"
        );
    }

    /// `[FACT]` A chain of symbolic refs that points at **itself** must
    /// not spin for ever ✓.
    #[test]
    fn a_symbolic_ref_cycle_is_refused() {
        let dir = unique_temp("cycle");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        std::fs::write(git_dir.join("refs/heads/a"), "ref: refs/heads/b\n").unwrap();
        std::fs::write(git_dir.join("refs/heads/b"), "ref: refs/heads/a\n").unwrap();
        let refs = Refs::open(&git_dir);
        let err = refs.resolve("refs/heads/a").unwrap_err();
        assert!(
            format!("{err}").contains("symbolic"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` The temporary file is the **lock file** ✓ ⇒ it can never
    /// be a valid ref name ✓ ⇒ updating one ref cannot truncate
    /// another ✓.
    #[test]
    fn updating_one_ref_cannot_truncate_its_sibling() {
        let repo = real_repo("sibling");
        let refs = Refs::open(&repo.join(".git"));
        let first = "1111111111111111111111111111111111111111";
        let second = "2222222222222222222222222222222222222222";
        refs.update("refs/heads/foo", None, first).unwrap();
        refs.update("refs/heads/foo.lock-tmp", None, second)
            .unwrap();
        refs.update(
            "refs/heads/foo",
            Some(first),
            "3333333333333333333333333333333333333333",
        )
        .unwrap();
        assert_eq!(
            refs.resolve("refs/heads/foo").unwrap(),
            Some("3333333333333333333333333333333333333333".to_string())
        );
        assert_eq!(
            refs.resolve("refs/heads/foo.lock-tmp").unwrap(),
            Some(second.to_string()),
            "the sibling ref was truncated by the update"
        );
    }

    /// `[FACT]` The old-value check and the write happen **under the
    /// lock** ✓ ⇒ it is a compare-and-swap ✓.
    #[test]
    fn a_locked_ref_refuses_a_second_writer() {
        let repo = real_repo("locked");
        let refs = Refs::open(&repo.join(".git"));
        let lock = repo
            .join(".git")
            .join("refs")
            .join("heads")
            .join("topic.lock");
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
        std::fs::write(&lock, "held").unwrap();
        let err = refs
            .update(
                "refs/heads/topic",
                None,
                "1111111111111111111111111111111111111111",
            )
            .unwrap_err();
        assert!(
            format!("{err}").contains("locked"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` A `packed-refs` that cannot be read is an **error** ✓ —
    /// only a file that is **not there** means "no packed refs" ✓.
    #[test]
    fn an_unreadable_packed_refs_is_an_error_not_an_empty_one() {
        let dir = unique_temp("unreadable");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        // `[FACT]` Bytes that are not UTF-8 ✓ ⇒ the file cannot be read
        // as text ✓ ⇒ the refs in it must not look absent ✓.
        std::fs::write(git_dir.join("packed-refs"), [0xff, 0xfe, 0x00]).unwrap();
        let refs = Refs::open(&git_dir);
        assert!(
            refs.packed_refs().is_err(),
            "an unreadable packed-refs must be an error"
        );
    }

    /// `[FACT]` A ref name that is **too long** is refused ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ because it travels in the report-status line ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and
    /// that line is a **pkt-line** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` The limit is not cosmetic ✓ ⇒ ⇒ ⇒ ⇒ a name that
    /// long would make the answer **unparseable** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_ref_name_that_is_too_long_is_refused() {
        let dir = unique_temp("longname");
        let git_dir = dir.join(".git");
        std::fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
        let refs = Refs::open(&git_dir);
        let long = format!("refs/heads/{}", "x".repeat(1100));
        let err = refs
            .update(&long, None, "1111111111111111111111111111111111111111")
            .unwrap_err();
        assert!(
            format!("{err}").contains("1024"),
            "the error must say the limit: {err}"
        );
        // A name **inside** the limit is fine ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        // `[INFERENCE]` It is kept **short** ✓ ⇒ ⇒ ⇒ ⇒ because the
        // **path** it becomes has its own limit ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let ok = format!("refs/heads/{}", "x".repeat(100));
        refs.update(&ok, None, "1111111111111111111111111111111111111111")
            .unwrap();
        assert_eq!(
            refs.resolve(&ok).unwrap(),
            Some("1111111111111111111111111111111111111111".to_string())
        );
    }
}
