//! The loose object store ✓ — where Git keeps an object that is not in
//! a packfile ✓.
//!
//! `[FACT]` A **loose** object is one file ✓: `<git-dir>/objects/<two
//! hex characters>/<the other thirty-eight>` ✓ — the split is what keeps
//! a directory from holding a hundred thousand entries ✓. The file
//! holds the object **zlib-compressed** ✓, and what is compressed is the
//! *header plus the content* ✓ — the same bytes the id is computed
//! over ✓.
//!
//! `[FACT]` Writing is **write to a temporary name, then rename** ✓ —
//! because a reader must never see half an object ✓, and a rename is
//! atomic on one filesystem ✓.
//!
//! `[INFERENCE]` This module reads **loose** objects only ✓. A
//! repository that has been packed has its objects in a packfile ✓, and
//! reading those is ADR-0026's G3 ✓ — until then, an object that is not
//! loose is **not found** ✓ rather than found wrong ✓.

use std::path::{Path, PathBuf};

use crate::error::{GitGitError, Result};

use super::object::{object_header, object_id, ObjectKind};
use super::sha1::hex;
use super::zlib;

/// The objects of one repository ✓.
pub struct ObjectStore {
    /// The repository's **git directory** ✓ — the one that holds
    /// `objects/` ✓.
    git_dir: PathBuf,
}

impl ObjectStore {
    /// The store of the repository whose git directory is `git_dir` ✓.
    pub fn open(git_dir: &Path) -> Self {
        ObjectStore {
            git_dir: git_dir.to_path_buf(),
        }
    }

    /// Where the loose object with this id lives ✓.
    pub fn loose_path(&self, id: &str) -> PathBuf {
        self.git_dir.join("objects").join(&id[..2]).join(&id[2..])
    }

    /// Whether a **loose** object with this id is here ✓.
    pub fn has_loose(&self, id: &str) -> bool {
        id.len() == 40 && self.loose_path(id).is_file()
    }

    /// Read a loose object ✓ — its kind and its bytes ✓.
    pub fn read_loose(&self, id: &str) -> Result<(ObjectKind, Vec<u8>)> {
        let path = self.loose_path(id);
        let raw = std::fs::read(&path).map_err(|e| {
            GitGitError::Io(std::io::Error::new(
                e.kind(),
                format!("the object {id} is not in the loose store: {e}"),
            ))
        })?;
        let plain = zlib::inflate(&raw)?;
        parse_object(&plain)
    }

    /// Write an object ✓ and return its id ✓.
    ///
    /// `[FACT]` Writing an object that is already there is **not an
    /// error** ✓ — the id is the content's identity ✓, so writing it
    /// twice writes the same bytes to the same path ✓.
    pub fn write(&self, kind: ObjectKind, content: &[u8]) -> Result<[u8; 20]> {
        let id = object_id(kind, content);
        let hex_id = hex(&id);
        let path = self.loose_path(&hex_id);
        if path.is_file() {
            return Ok(id);
        }
        let mut plain = object_header(kind, content.len());
        plain.extend_from_slice(content);
        let compressed = zlib::deflate(&plain);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Write under a temporary name and rename ✓ — a reader must
        // never see half an object ✓.
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, &compressed)?;
        std::fs::rename(&temporary, &path)?;
        Ok(id)
    }
}

/// The kind and the bytes of an object ✓, from its plain form ✓.
///
/// `[FACT]` The plain form is `<type> <size>\0<content>` ✓ — the size
/// is in **bytes** ✓ and the content follows the NUL ✓.
pub fn parse_object(plain: &[u8]) -> Result<(ObjectKind, Vec<u8>)> {
    let nul = plain.iter().position(|b| *b == 0).ok_or_else(|| {
        GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "an object has no header terminator",
        ))
    })?;
    let header = String::from_utf8_lossy(&plain[..nul]);
    let (name, size) = header.split_once(' ').ok_or_else(|| {
        GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "an object header has no size",
        ))
    })?;
    let kind = ObjectKind::parse(name).ok_or_else(|| {
        GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("an object names a kind that does not exist: {name}"),
        ))
    })?;
    let size: usize = size.parse().map_err(|_| {
        GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "an object header has a size that is not a number",
        ))
    })?;
    let content = &plain[nul + 1..];
    if content.len() != size {
        return Err(GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "an object says it holds {size} bytes but holds {}",
                content.len()
            ),
        )));
    }
    Ok((kind, content.to_vec()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A fresh, unique temp directory ✓ — no `tempfile` crate ✓ (the
    /// 0-new-external-deps rule ✓).
    fn unique_temp(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-odb-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `[FACT]` A written object comes back with the same bytes ✓ — and
    /// the file is where Git puts it ✓.
    #[test]
    fn an_object_written_comes_back() {
        let dir = unique_temp("roundtrip");
        let store = ObjectStore::open(&dir);
        let content = b"a loose object\n";
        let id = store.write(ObjectKind::Blob, content).unwrap();
        let hex_id = hex(&id);
        assert!(store.has_loose(&hex_id));
        assert!(store.loose_path(&hex_id).is_file());
        let (kind, read) = store.read_loose(&hex_id).unwrap();
        assert_eq!(kind, ObjectKind::Blob);
        assert_eq!(read, content.to_vec());
    }

    /// `[FACT]` The id of the object is the one Git computes ✓ — the
    /// same bytes, the same hash ✓.
    #[test]
    fn the_id_is_the_one_git_computes() {
        let dir = unique_temp("id");
        let store = ObjectStore::open(&dir);
        let content = b"hello\n";
        let id = store.write(ObjectKind::Blob, content).unwrap();
        assert_eq!(hex(&id), "ce013625030ba8dba906f756967f9e9ca394464a");
    }

    /// `[FACT]` An object that is not there is **not found** ✓ — the
    /// error says so ✓ rather than returning empty bytes ✓.
    #[test]
    fn an_object_that_is_not_there_is_an_error() {
        let dir = unique_temp("missing");
        let store = ObjectStore::open(&dir);
        let err = store
            .read_loose("0123456789abcdef0123456789abcdef01234567")
            .unwrap_err();
        assert!(
            format!("{err}").contains("not in the loose store"),
            "the error must say what is wrong: {err}"
        );
    }

    /// `[FACT]` The plain form is parsed ✓ — the kind ✓, the size ✓,
    /// and the content ✓.
    #[test]
    fn the_plain_form_is_parsed() {
        let (kind, content) = parse_object(b"blob 5\0hello").unwrap();
        assert_eq!(kind, ObjectKind::Blob);
        assert_eq!(content, b"hello".to_vec());
    }

    /// `[FACT]` A plain form whose size does not match its bytes is
    /// **refused** ✓ — a truncated object must not read as a shorter
    /// one ✓.
    #[test]
    fn a_plain_form_whose_size_does_not_match_is_refused() {
        let err = parse_object(b"blob 9\0hello").unwrap_err();
        assert!(
            format!("{err}").contains("says it holds"),
            "the error must say what is wrong: {err}"
        );
    }

    /// `[FACT]` **Real Git is the oracle** ✓ — Git writes the object ✓
    /// and this reader reads **Git's own file** ✓.
    ///
    /// `[FACT]` That is the proof that this store reads what Git writes
    /// ✓: the same bytes ✓, the same compression ✓, the same path ✓.
    #[test]
    fn real_gits_loose_object_is_read_by_this_store() {
        let dir = unique_temp("oracle");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(status.success(), "git init failed");

        let content = b"the bytes real git wrote\n";
        let mut child = std::process::Command::new("git")
            .args(["hash-object", "-w", "-t", "blob", "--stdin"])
            .current_dir(&repo)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child.stdin.as_mut().unwrap().write_all(content).unwrap();
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "git hash-object failed");
        let id = String::from_utf8_lossy(&out.stdout).trim().to_string();

        let store = ObjectStore::open(&repo.join(".git"));
        assert!(store.has_loose(&id), "git did not write a loose object");
        let (kind, read) = store.read_loose(&id).unwrap();
        assert_eq!(kind, ObjectKind::Blob);
        assert_eq!(read, content.to_vec(), "the bytes we read are not git's");
    }
}
