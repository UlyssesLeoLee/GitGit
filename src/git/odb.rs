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
//! `[FACT]` A repository that has been **packed** keeps its objects in
//! `objects/pack/pack-<id>.pack` ✓ with `pack-<id>.idx` beside it ✓ ⇒
//! reading an object means asking the **loose** store first ✓ and the
//! **packfiles** second ✓ — and a **loose** object wins ✓.
//!
//! `[INFERENCE]` The **reason** the loose one wins is that Git writes an
//! object loose **again** when it changes ✓ ⇒ the loose copy is the
//! newer one ✓ ⇒ and since the id is the content's identity ✓ the two
//! copies hold the same bytes ✓ ⇒ so the preference only shows when
//! the loose copy is **damaged** ✓ ⇒ and then the read fails ✓ rather
//! than quietly falling back ✓ — which is what Git does ✓.
//!
//! `[INFERENCE]` The packfiles are read **once** and then kept ✓ — a
//! reader that re-read a packfile for every object would read the same
//! megabytes again and again ✓ ⇒ they are loaded on the first ask ✓ and
//! kept ✓.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::error::{GitGitError, Result};

use super::object::{object_header, object_id, ObjectKind};
use super::pack::{PackIndex, Packfile};
use super::sha1::{from_hex, hex};
use super::zlib;

/// One packfile and its index ✓ — kept together ✓ because they are
/// read together ✓.
type Packed = Arc<(PackIndex, Packfile)>;

/// The objects of one repository ✓.
pub struct ObjectStore {
    /// The repository's **git directory** ✓ — the one that holds
    /// `objects/` ✓.
    git_dir: PathBuf,
    /// The packfiles ✓ — loaded on the first ask ✓ and kept ✓.
    packed: Mutex<Option<Vec<Packed>>>,
}

impl ObjectStore {
    /// The store of the repository whose git directory is `git_dir` ✓.
    pub fn open(git_dir: &Path) -> Self {
        ObjectStore {
            git_dir: git_dir.to_path_buf(),
            packed: Mutex::new(None),
        }
    }

    /// Where the loose object with this id lives ✓.
    ///
    /// `[FACT]` The id may come from the **client** ✓ ⇒ the path is
    /// built from it ✓ ⇒ only the **first two** and **the rest** go
    /// into the path ✓ ⇒ and a short id must not **panic** ✓ ⇒ so the
    /// slices are taken with `get` ✓ ⇒ a short id gives a path that
    /// cannot be a file ✓.
    pub fn loose_path(&self, id: &str) -> PathBuf {
        let head = id.get(..2).unwrap_or("");
        let tail = id.get(2..).unwrap_or("");
        self.git_dir.join("objects").join(head).join(tail)
    }

    /// Whether a **loose** object with this id is here ✓.
    ///
    /// `[FACT]` The id is **checked** before the path is built ✓ ⇒ an
    /// id that is not forty hex characters is **not** an id ✓ ⇒ and a
    /// path built from one could point **outside** the repository ✓ ⇒
    /// so it is never built ✓.
    pub fn has_loose(&self, id: &str) -> bool {
        is_id(id) && self.loose_path(id).is_file()
    }

    /// Read a loose object ✓ — its kind and its bytes ✓.
    pub fn read_loose(&self, id: &str) -> Result<(ObjectKind, Vec<u8>)> {
        if !is_id(id) {
            return Err(GitGitError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{id} is not an object id: it is not forty hex characters"),
            )));
        }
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

    /// Whether this store holds the object with this id ✓ — **loose** ✓
    /// or **packed** ✓.
    ///
    /// `[FACT]` A **loose** object wins ✓ ⇒ the loose file is checked
    /// first ✓ ⇒ this answers the same way `read` would ✓ ⇒ a caller
    /// that asks "do you have it" gets the same answer as one that reads
    /// it ✓.
    pub fn has(&self, id: &str) -> bool {
        if self.has_loose(id) {
            return true;
        }
        let Ok(bytes) = from_hex(id) else {
            return false;
        };
        let Ok(packs) = self.packed_objects() else {
            return false;
        };
        packs.iter().any(|packed| {
            let (index, _) = &**packed;
            index.offset_of(&bytes).is_some()
        })
    }

    /// Read an object ✓ — **loose** first ✓, then the **packfiles** ✓.
    ///
    /// `[FACT]` A **loose** object wins ✓ — Git writes an object loose
    /// when it is newer than the pack that holds it ✓ ⇒ the loose file
    /// is the newer one ✓.
    ///
    /// `[FACT]` An object that is in neither is **not found** ✓ — the
    /// error says so ✓ rather than returning empty bytes ✓.
    pub fn read(&self, id: &str) -> Result<(ObjectKind, Vec<u8>)> {
        if self.has_loose(id) {
            return self.read_loose(id);
        }
        let bytes = from_hex(id)?;
        let packs = self.packed_objects()?;
        for packed in &packs {
            let (index, pack) = &**packed;
            if let Some(offset) = index.offset_of(&bytes) {
                let lookup = |base: &[u8; 20]| self.lookup(base, &packs);
                return pack.read_at(offset, &lookup);
            }
        }
        Err(GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("the object {id} is in neither the loose store nor a packfile"),
        )))
    }

    /// Find an object that a **delta** names by id ✓.
    ///
    /// `[FACT]` A **ref-delta** names its base by id ✓ and that base may
    /// live in **another pack** ✓ ⇒ the reader asks everywhere ✓.
    ///
    /// `[INFERENCE]` This is the **lookup** the pack reader is given ✓ ⇒
    /// it answers `None` when it cannot find the base ✓ ⇒ the pack
    /// reader turns that into an error ✓ — it must not invent a base ✓.
    fn lookup(&self, id: &[u8; 20], packs: &[Packed]) -> Option<(ObjectKind, Vec<u8>)> {
        let hex_id = hex(id);
        if self.has_loose(&hex_id) {
            return self.read_loose(&hex_id).ok();
        }
        for packed in packs {
            let (index, pack) = &**packed;
            if let Some(offset) = index.offset_of(id) {
                let lookup = |base: &[u8; 20]| self.lookup(base, packs);
                return pack.read_at(offset, &lookup).ok();
            }
        }
        None
    }

    /// The packfiles of this repository ✓ — loaded on the first ask ✓.
    fn packed_objects(&self) -> Result<Vec<Packed>> {
        let mut slot = self
            .packed
            .lock()
            .map_err(|_| bad("the packfile cache is poisoned"))?;
        if let Some(packs) = slot.as_ref() {
            return Ok(packs.clone());
        }
        let packs = self.load_packs()?;
        *slot = Some(packs.clone());
        Ok(packs)
    }

    /// Read every packfile the repository has ✓.
    fn load_packs(&self) -> Result<Vec<Packed>> {
        let dir = self.git_dir.join("objects").join("pack");
        let mut paths: Vec<PathBuf> = Vec::new();
        if dir.is_dir() {
            for entry in std::fs::read_dir(&dir)? {
                let path = entry?.path();
                // `[FACT]` The index and the pack share a stem ✓ —
                // `pack-<id>.idx` ✓ and `pack-<id>.pack` ✓ ⇒ the index
                // is the one that is looked for ✓ and the pack is found
                // beside it ✓.
                if path.extension().map(|e| e == "idx").unwrap_or(false) {
                    paths.push(path);
                }
            }
        }
        // `[INFERENCE]` Sorted ✓ ⇒ the order the packs are searched in
        // does not depend on the filesystem's ✓ ⇒ the same repository
        // always answers the same way ✓.
        paths.sort();
        let mut out = Vec::new();
        for index_path in paths {
            let pack_path = index_path.with_extension("pack");
            if !pack_path.is_file() {
                continue;
            }
            let index = PackIndex::open(&std::fs::read(&index_path)?)?;
            let pack = Packfile::open(std::fs::read(&pack_path)?)?;
            out.push(Arc::new((index, pack)));
        }
        Ok(out)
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

/// Whether the text **is** an object id ✓ — forty hex characters ✓.
///
/// `[FACT]` The id may come from the **client** ✓ ⇒ it is **checked**
/// before it is used to build a path ✓ ⇒ otherwise a path could point
/// **outside** the repository ✓ ⇒ and whether that path exists would be
/// an oracle ✓ ⇒ the check is what closes it ✓.
fn is_id(id: &str) -> bool {
    id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// An error that is not about the filesystem ✓.
fn bad(message: &str) -> GitGitError {
    GitGitError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.to_string(),
    ))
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

    /// A repository with a file and a commit in it ✓.
    fn packed_repo(label: &str) -> (PathBuf, String) {
        let dir = unique_temp(label);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        std::fs::write(repo.join("a.txt"), "packed\n").unwrap();
        assert!(std::process::Command::new("git")
            .args(["add", "-A"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        assert!(std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "one",
            ])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        // `[FACT]` `repack -ad` puts the loose objects **into a packfile**
        // ✓ and drops the loose ones ✓ ⇒ what is left is only reachable
        // through the pack ✓.
        assert!(std::process::Command::new("git")
            .args(["repack", "-ad"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        let id = String::from_utf8_lossy(
            &std::process::Command::new("git")
                .args(["rev-parse", "HEAD:a.txt"])
                .current_dir(&repo)
                .output()
                .unwrap()
                .stdout,
        )
        .trim()
        .to_string();
        (repo, id)
    }

    /// `[FACT]` A packed repository keeps its objects in a **packfile** ✓
    /// ⇒ a reader that only reads loose objects finds **nothing** ✓ ⇒
    /// this one finds it ✓.
    #[test]
    fn an_object_in_a_pack_is_read_by_its_id() {
        let (repo, id) = packed_repo("packed");
        let git_dir = repo.join(".git");
        // The fixture must really be packed ✓ — otherwise this test would
        // pass for the wrong reason ✓.
        assert!(
            !ObjectStore::open(&git_dir).has_loose(&id),
            "the fixture is still loose, so the test proves nothing"
        );
        let store = ObjectStore::open(&git_dir);
        let (kind, content) = store.read(&id).unwrap();
        assert_eq!(kind, ObjectKind::Blob);
        assert_eq!(content, b"packed\n".to_vec());
    }

    /// `[FACT]` A **loose** object wins over a **packed** one ✓ — and
    /// because the id **is** the content's identity ✓ ⇒ the two copies
    /// hold **the same bytes** ✓ ⇒ so the preference cannot be shown by
    /// *different* bytes ✓ ⇒ it shows when the loose copy is **bad** ✓
    /// ⇒ and then the read **fails** ✓ ⇒ it does **not** silently fall
    /// back to the pack ✓ ⇒ which is what Git does ✓.
    #[test]
    fn a_loose_object_wins_over_a_packed_one() {
        let (repo, id) = packed_repo("both");
        let git_dir = repo.join(".git");
        let store = ObjectStore::open(&git_dir);
        // The same object, loose as well ✓ ⇒ the same id ✓ ⇒ because
        // the id is the content's identity ✓.
        let blob = store.write(ObjectKind::Blob, b"packed\n").unwrap();
        assert_eq!(hex(&blob), id, "the same content must have the same id");

        // Now make the **loose** copy bad ✓ ⇒ the reader must prefer it
        // ✓ ⇒ and so the read fails ✓ ⇒ and it does not reach for the
        // packed copy ✓.
        std::fs::write(store.loose_path(&id), b"not zlib at all").unwrap();
        let err = store.read(&id).unwrap_err();
        let text = format!("{err}");
        assert!(
            !text.contains("neither the loose store nor a packfile"),
            "the read must not have fallen through to the packed copy: {text}"
        );
    }

    /// `[FACT]` An object that is in neither is **not found** ✓ — an
    /// error ✓, not a panic ✓ and not empty bytes ✓.
    #[test]
    fn reading_an_unknown_id_is_an_error_not_a_panic() {
        let (repo, _) = packed_repo("unknown");
        let store = ObjectStore::open(&repo.join(".git"));
        let err = store
            .read("0123456789abcdef0123456789abcdef01234567")
            .unwrap_err();
        assert!(
            format!("{err}").contains("neither the loose store nor a packfile"),
            "the error must say what is wrong: {err}"
        );
    }

    /// `[FACT]` An id that is not forty hex characters is **not an id**
    /// ✓ ⇒ it is refused ✓ rather than looked up ✓.
    #[test]
    fn an_id_that_is_not_hex_is_refused() {
        let dir = unique_temp("badid");
        let store = ObjectStore::open(&dir);
        let err = store.read("not-an-id").unwrap_err();
        assert!(
            format!("{err}").contains("forty hex characters"),
            "the error must say what is wrong: {err}"
        );
    }
}
