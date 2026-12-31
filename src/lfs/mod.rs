//! Large files — Git LFS (ADR-0033).
//!
//! Git stores a small text, the *pointer*; the content lives here, under
//! `<repos_dir>/.gitgit/projects/<repo>/lfs/`, named by its SHA-256. It is
//! outside the bare repository on purpose: restoring a snapshot swaps the
//! repository's whole directory, and would take the content with it.
//!
//! Content is kept per repository. Sharing it would save space, and would
//! let anyone who knows a digest read a file of a repository they cannot.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{GitGitError, Result};
use crate::project::git::Git;

pub mod command;

/// git-lfs reads nothing longer than this as a pointer.
pub const MAX_POINTER_BYTES: u64 = 1024;

/// An upload that has not grown for this long was abandoned.
const STALE_UPLOAD: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Pointer {
    pub oid: String,
    pub size: u64,
}

pub fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Pointer {
    /// `None` for anything that is not a pointer.
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() as u64 >= MAX_POINTER_BYTES {
            return None;
        }
        let mut lines = std::str::from_utf8(raw).ok()?.lines();
        let version = lines.next()?.strip_prefix("version ")?;
        if ![
            "https://git-lfs.github.com/spec/v1",
            "https://hawser.github.com/spec/v1",
        ]
        .contains(&version)
        {
            return None;
        }
        let (mut oid, mut size) = (None, None);
        for line in lines {
            match line.split_once(' ')? {
                ("oid", v) => oid = v.strip_prefix("sha256:").filter(|h| is_digest(h)),
                ("size", v) => size = v.parse().ok(),
                _ => {}
            }
        }
        Some(Self {
            oid: oid?.to_string(),
            size: size?,
        })
    }
}

impl std::fmt::Display for Pointer {
    /// Byte for byte what git-lfs writes: the same content has to be the
    /// same blob.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { oid, size } = self;
        writeln!(f, "version https://git-lfs.github.com/spec/v1")?;
        writeln!(f, "oid sha256:{oid}")?;
        writeln!(f, "size {size}")
    }
}

/// What a blob is: its size, and the pointer if it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobInfo {
    pub size: u64,
    pub pointer: Option<Pointer>,
}

/// Look at many blobs with two processes. Ids that are not blobs here are
/// left out.
pub fn inspect(git: &Git, ids: &[&str]) -> Result<HashMap<String, BlobInfo>> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let list = ids.join("\n") + "\n";
    let sizes = git.run_in(
        &[
            "cat-file",
            "--batch-check=%(objecttype) %(objectsize) %(objectname)",
        ],
        list.as_bytes(),
    )?;
    let mut small = String::new();
    for line in String::from_utf8_lossy(&sizes).lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let ["blob", size, id] = parts[..] else {
            continue;
        };
        let Ok(size) = size.parse::<u64>() else {
            continue;
        };
        if size < MAX_POINTER_BYTES {
            small.push_str(id);
            small.push('\n');
        }
        let info = BlobInfo {
            size,
            pointer: None,
        };
        out.insert(id.to_string(), info);
    }
    if small.is_empty() {
        return Ok(out);
    }
    let raw = git.run_in(&["cat-file", "--batch"], small.as_bytes())?;
    let broken = || GitGitError::Http("git cat-file --batch printed an unknown format".into());
    let mut rest = raw.as_slice();
    while !rest.is_empty() {
        let end = rest.iter().position(|b| *b == b'\n').ok_or_else(broken)?;
        let head = String::from_utf8_lossy(&rest[..end]).into_owned();
        let mut fields = head.split(' ');
        let (id, size) = (fields.next(), fields.nth(1));
        let (Some(id), Some(size)) = (id, size.and_then(|s| s.parse::<usize>().ok())) else {
            return Err(broken());
        };
        let body = rest.get(end + 1..end + 1 + size).ok_or_else(broken)?;
        if let Some(info) = out.get_mut(id) {
            info.pointer = Pointer::parse(body);
        }
        rest = rest.get(end + 2 + size..).ok_or_else(broken)?;
    }
    Ok(out)
}

/// The pointers among the objects `revs` reach, with a path each has.
pub fn pointers_in(git: &Git, revs: &[&str]) -> Result<Vec<(Pointer, String)>> {
    let mut args = vec!["rev-list", "--objects"];
    args.extend(revs);
    let raw = git.run(&args)?;
    let text = String::from_utf8_lossy(&raw);
    // Commits have no path. A path can hold anything but a line break.
    let paths: HashMap<&str, &str> = text.lines().filter_map(|l| l.split_once(' ')).collect();
    let ids: Vec<&str> = paths.keys().copied().collect();
    Ok(inspect(git, &ids)?
        .into_iter()
        .filter_map(|(id, info)| {
            let path = paths.get(id.as_str()).copied().unwrap_or_default();
            Some((info.pointer?, path.to_string()))
        })
        .collect())
}

/// One file nobody but its owner may push a change to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileLock {
    pub id: String,
    pub path: String,
    pub owner: String,
    pub locked_at: i64,
}

/// Paths are compared with those git prints, so they have to look the same.
pub fn check_path(path: &str) -> Result<()> {
    let ok = !path.is_empty()
        && path.len() <= 4096
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..");
    if ok {
        return Ok(());
    }
    Err(GitGitError::InvalidRequest(format!(
        "{path:?} is not a path in a repository"
    )))
}

/// The large files of one repository.
#[derive(Debug, Clone)]
pub struct LfsStore {
    dir: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub objects: u64,
    pub bytes: u64,
}

impl LfsStore {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Where an object is, or would be. The digest was checked by whoever
    /// made it a digest; anything else must not become a path.
    pub fn path(&self, oid: &str) -> Result<PathBuf> {
        if !is_digest(oid) {
            return Err(GitGitError::InvalidRequest(format!(
                "{oid:?} is not a SHA-256"
            )));
        }
        Ok(self
            .dir
            .join("objects")
            .join(&oid[..2])
            .join(&oid[2..4])
            .join(oid))
    }

    /// The size of a stored object.
    pub fn size(&self, oid: &str) -> Result<Option<u64>> {
        match std::fs::metadata(self.path(oid)?) {
            Ok(m) => Ok(Some(m.len())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether what a pointer names is here.
    pub fn has(&self, pointer: &Pointer) -> Result<bool> {
        Ok(self.size(&pointer.oid)? == Some(pointer.size))
    }

    /// The size of an object a client is about to name. If it is the
    /// announced one, the client need not send the object again, and it
    /// counts as new from here on, so that [`Self::prune`] leaves it for
    /// the push that names it.
    pub fn reuse(&self, oid: &str, announced: u64) -> Result<Option<u64>> {
        let guard = self.removals()?;
        guard.lock_shared()?;
        let size = self.size(oid)?;
        if size == Some(announced) {
            let file = std::fs::OpenOptions::new()
                .append(true)
                .open(self.path(oid)?)?;
            file.set_modified(SystemTime::now())?;
        }
        Ok(size)
    }

    /// Locked while an object is removed, and shared while one is reused.
    pub(crate) fn removals(&self) -> Result<File> {
        std::fs::create_dir_all(&self.dir)?;
        Ok(std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.dir.join("removals"))?)
    }

    /// Start storing `oid`. Nothing is visible before [`Upload::finish`].
    pub fn upload(&self, oid: &str) -> Result<Upload> {
        self.path(oid)?;
        self.receive(Some(oid.to_string()))
    }

    /// Start storing content whose digest is not known yet.
    pub fn upload_any(&self) -> Result<Upload> {
        self.receive(None)
    }

    fn receive(&self, oid: Option<String>) -> Result<Upload> {
        let tmp = self.dir.join("tmp");
        std::fs::create_dir_all(&tmp)?;
        remove_stale(&tmp);
        let at = tmp.join(uuid::Uuid::new_v4().simple().to_string());
        Ok(Upload {
            file: Some(File::create(&at)?),
            at,
            store: self.clone(),
            oid,
            hash: Sha256::new(),
            size: 0,
        })
    }

    fn each_object(
        &self,
        mut f: impl FnMut(&str, &Path, &std::fs::Metadata) -> Result<()>,
    ) -> Result<()> {
        let mut dirs = vec![self.dir.join("objects")];
        while let Some(dir) = dirs.pop() {
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            for entry in entries {
                let entry = entry?;
                let meta = entry.metadata()?;
                let name = entry.file_name();
                if meta.is_dir() {
                    dirs.push(entry.path());
                } else if let Some(oid) = name.to_str().filter(|n| is_digest(n)) {
                    f(oid, &entry.path(), &meta)?;
                }
            }
        }
        Ok(())
    }

    pub fn usage(&self) -> Result<Usage> {
        let mut out = Usage::default();
        self.each_object(|_, _, meta| {
            out.objects += 1;
            out.bytes += meta.len();
            Ok(())
        })?;
        Ok(out)
    }

    /// Objects no commit refers to, older than `age`: their push never
    /// came, or the history that named them is gone. Removed if `delete`:
    /// hold [`ProjectStore::no_pushes`] then, or a push that was checked
    /// already loses what it names.
    ///
    /// [`ProjectStore::no_pushes`]: crate::project::ProjectStore::no_pushes
    pub fn prune(&self, git: &Git, age: Duration, delete: bool) -> Result<Usage> {
        // Newer ones may belong to a push that is still on its way.
        let limit = SystemTime::now() - age;
        let mut old = Vec::new();
        self.each_object(|oid, path, meta| {
            if meta.modified()? < limit {
                old.push((oid.to_string(), path.to_path_buf(), meta.len()));
            }
            Ok(())
        })?;
        let used: HashSet<String> = pointers_in(git, &["--all"])?
            .into_iter()
            .map(|(p, _)| p.oid)
            .collect();
        let mut out = Usage::default();
        for (oid, path, size) in old {
            if used.contains(&oid) {
                continue;
            }
            if delete {
                // A client may have been told since that it is here.
                let guard = self.removals()?;
                guard.lock()?;
                if std::fs::metadata(&path)?.modified()? >= limit {
                    continue;
                }
                std::fs::remove_file(&path)?;
            }
            out.objects += 1;
            out.bytes += size;
        }
        Ok(out)
    }

    // ─── Locks. Changes are made under the repository's lock. ─────────

    fn locks_file(&self) -> PathBuf {
        self.dir.join("locks.json")
    }

    pub fn locks(&self) -> Result<Vec<FileLock>> {
        Ok(crate::project::read_json(&self.locks_file())?.unwrap_or_default())
    }

    pub(crate) fn save_locks(&self, locks: &[FileLock]) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        crate::project::write_json(&self.locks_file(), &locks)
    }
}

fn remove_stale(tmp: &Path) {
    let Ok(entries) = std::fs::read_dir(tmp) else {
        return;
    };
    for entry in entries.flatten() {
        let age = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok());
        if age.is_some_and(|a| a > STALE_UPLOAD) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// An object that is still arriving. Dropping it throws it away.
pub struct Upload {
    file: Option<File>,
    at: PathBuf,
    store: LfsStore,
    /// What it has to be, if that was said.
    oid: Option<String>,
    hash: Sha256,
    size: u64,
}

impl Upload {
    pub fn write(&mut self, chunk: &[u8]) -> Result<()> {
        if let Some(file) = &mut self.file {
            file.write_all(chunk)?;
        }
        self.hash.update(chunk);
        self.size += chunk.len() as u64;
        Ok(())
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Keep it, if it is what its name says.
    pub fn finish(mut self) -> Result<Pointer> {
        let oid = hex::encode(std::mem::take(&mut self.hash).finalize());
        if let Some(expected) = self.oid.as_ref().filter(|e| **e != oid) {
            return Err(GitGitError::InvalidRequest(format!(
                "the content does not match its id: expected {expected}, received {oid}"
            )));
        }
        let to = self.store.path(&oid)?;
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if let Err(e) = std::fs::rename(&self.at, &to) {
            // Windows does not replace a file somebody is reading, and the
            // same name is the same content.
            if !to.is_file() {
                return Err(e.into());
            }
        }
        Ok(Pointer {
            oid,
            size: self.size,
        })
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        self.file = None;
        let _ = std::fs::remove_file(&self.at);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn store(label: &str) -> (LfsStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-lfs-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        (LfsStore::new(dir.clone()), dir)
    }

    #[test]
    fn only_a_pointer_is_read_as_one() {
        let oid = "a".repeat(64);
        let good =
            format!("version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize 12\n");
        assert_eq!(
            Pointer::parse(good.as_bytes()),
            Some(Pointer {
                oid: oid.clone(),
                size: 12
            })
        );
        for bad in [
            String::new(),
            good.replace("spec/v1", "spec/v2"),
            good.replace("size 12", "size -1"),
            good.replace("size 12\n", ""),
            good.replace(&oid, "../../etc/passwd"),
            good.replace(&oid, &"A".repeat(64)),
            good.clone() + &"x".repeat(1024),
            format!("# notes\n{good}"),
        ] {
            assert_eq!(Pointer::parse(bad.as_bytes()), None, "{bad:?}");
        }
    }

    #[test]
    fn content_is_kept_only_under_its_own_digest() {
        let (store, dir) = store("digest");
        let oid = hex::encode(Sha256::digest(b"hello"));
        let mut wrong = store.upload(&oid).unwrap();
        wrong.write(b"hullo").unwrap();
        assert!(wrong.finish().is_err());
        drop(store.upload(&oid).unwrap());
        assert_eq!(store.size(&oid).unwrap(), None);

        for _ in 0..2 {
            let mut up = store.upload(&oid).unwrap();
            up.write(b"hel").unwrap();
            up.write(b"lo").unwrap();
            assert_eq!(up.finish().unwrap().size, 5);
        }
        assert_eq!(store.size(&oid).unwrap(), Some(5));
        let usage = Usage {
            objects: 1,
            bytes: 5,
        };
        assert_eq!(store.usage().unwrap(), usage);
        assert_eq!(std::fs::read_dir(dir.join("tmp")).unwrap().count(), 0);
        assert!(store.path("../../../x").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_locked_path_is_one_git_would_print() {
        for good in ["a", "a/b c.mp4", "模型/飞船.glb"] {
            assert!(check_path(good).is_ok(), "{good}");
        }
        for bad in ["", "/a", "a/", "a//b", "../a", "a/./b", "a\nb"] {
            assert!(check_path(bad).is_err(), "{bad:?}");
        }
    }
}
