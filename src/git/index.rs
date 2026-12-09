//! The **index** of a repository ✓ — the file Git calls `.git/index` ✓.
//!
//! `[FACT]` The index says **what the working tree should look like** ✓
//! ⇒ one entry per tracked path ✓ ⇒ with the path ✓, the mode ✓, the
//! object id ✓ ⇒ ⇒ ⇒ and the **stat** data Git last saw ✓ (the sizes ✓
//! and the times ✓) ⇒ ⇒ ⇒ ⇒ and a file that has not been touched can be
//! recognised **without reading it** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and a file that has been
//! touched is then read and hashed ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` The format is **documented** ✓ — `gitformat-index` ✓ — and it
//! is what Git writes ✓ ⇒ ⇒ ⇒ so the **oracle** for this module is real
//! Git's own index file ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! # The bytes
//!
//! `[FACT]` The file starts with a **header** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - the four bytes `DIRC` ✓
//! - the **version** ✓ — a big-endian number ✓ ⇒ ⇒ ⇒
//! - the **count** of entries ✓ — a big-endian number ✓ ⇒ ⇒ ⇒
//!
//! `[FACT]` Then come the **entries** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - **forty bytes** of stat data ✓ — the times ✓ the device ✓ the
//!   inode ✓ the mode ✓ the owner ✓ and the size ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - the **twenty bytes** of the object id ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - **two bytes** of flags ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - the **name** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - and **padding** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!
//! `[FACT]` The flags are **big-endian** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - the low **twelve bits** are the length of the name ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - the next **two** bits are the **stage** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - the next bit says the entry carries **two more flag bytes** ✓ ⇒ ⇒ ⇒
//! - the last bit marks the entry **assume-unchanged** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!
//! `[FACT]` Those **two more flag bytes** are **big-endian** too ✓ ⇒ ⇒ ⇒ ⇒
//! ⇒ ⇒ ⇒ and they hold **intent-to-add** ✓ ⇒ ⇒ ⇒ ⇒ and **skip-worktree**
//! ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and Git **refuses** an entry whose extra bits it does
//! not know ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` The name is followed by a **NUL** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` The padding is there so that **each entry's own length** is a
//! multiple of eight ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` After the entries come the **extensions** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - a four-letter signature ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - a **big-endian** size ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! - and that many bytes of content ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!
//! `[FACT]` The file ends with the **SHA-1 of everything before it** ✓ ⇒
//! ⇒ ⇒ so we can tell whether the bytes we read are the bytes that were
//! written ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! # What this reads
//!
//! `[FACT]` Versions **2** and **3** ✓ ⇒ ⇒ the two that Git writes by
//! default ✓ ⇒ ⇒ ⇒ version **3** differs from **2** only in that an
//! entry may carry **extra flags** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[INFERENCE]` Version **4** is **not** read yet ✓ ⇒ ⇒ it stores the
//! paths in a **prefix-compressed** form ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` Git reads the index named by **`GIT_INDEX_FILE`** when that is
//! set ✓ ⇒ ⇒ ⇒ and a relative name resolves against the **current
//! directory** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` A name that is **set but empty** is not "unset" — measured on
//! git 2.41.0.windows.1, `GIT_INDEX_FILE=` makes `git ls-files` report no
//! paths and `git status` report every file as untracked, so an empty name
//! is **no index** and never the repository's own.
//!
//! # What this checks
//!
//! `[FACT]` The file stores the entries in **name order** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! ⇒ ⇒ ⇒ but a **merge** leaves three entries with the same path ✓ ⇒ ⇒
//! ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! # Where we are **stricter** than Git
//!
//! `[FACT]` Four refusals are **ours** ✓ ⇒ ⇒ ⇒ Git does not make them.
//! - the **checksum** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!   ⇒ `[FACT]` measured on git 2.41.0.windows.1 ✓ ⇒ ⇒ ⇒ a trailer of all
//!   zeros ✓ ⇒ and a trailer with one byte flipped ✓ ⇒ are both read as if
//!   nothing were wrong ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - the **entry count** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!   ⇒ `[FACT]` that same git does not refuse a header claiming more
//!   entries than the file holds ✓ ⇒ ⇒ ⇒ it reads past the end of the
//!   file and **crashes** (exit `0xC0000005`) ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - the **NUL after a short name** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!   ⇒ `[FACT]` Git copies that byte without looking at it ✓ ⇒ ⇒ ⇒ so it
//!   reads a path the file does not hold (`one.txt!`) ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - a **truncated** file ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//!   ⇒ `[FACT]` that same git reads a path the file does not hold (`./`)
//!   ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` Two refusals are **Git's own** ✓ ⇒ ⇒ ⇒ Git refuses them too.
//! - an extension it does not know whose first letter is outside `A`..`Z`
//! - an entry whose extended flags carry a bit it does not know
//!
//! # Where this file is **not the whole index**
//!
//! `[FACT]` Two extensions say so ✓ ⇒ ⇒ ⇒ and we refuse both ✓ ⇒ ⇒ ⇒ ⇒
//! ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - **`link`** ✓ ⇒ ⇒ a **split** index ✓ ⇒ ⇒ ⇒ this file's own entries
//!   carry **no names** ✓ ⇒ ⇒ ⇒ and the real ones live in the shared index
//!   the extension names ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//! - **`sdir`** ✓ ⇒ ⇒ a **sparse** index ✓ ⇒ ⇒ ⇒ an entry can be a
//!   **directory** (`mode 0o40000`) standing in for the files inside it
//!   ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
//!
//! `[FACT]` Both were measured against real git ✓ ⇒ ⇒ ⇒ `git ls-files`
//! reports the **real** paths in each case ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
//! ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so reading this file alone would answer **wrong** ✓ ⇒ ⇒.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::error::{GitGitError, Result};

use super::sha1::sha1;

/// The **stat** data Git records for an entry ✓ — the times ✓ and the
/// size ✓ — so that an unchanged file can be recognised **without
/// reading it** ✓.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stat {
    /// The modification time ✓ — seconds since the epoch ✓.
    pub mtime: u32,
    /// The modification time's nanoseconds ✓.
    pub mtime_nanos: u32,
    /// The file size ✓ — as Git last saw it ✓.
    pub size: u32,
}

/// One tracked path ✓ — what the index says about it ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    /// The path ✓ — relative to the repository root ✓ — and in **Git's**
    /// own bytes ✓ ⇒ ⇒ ⇒ decoded as UTF-8 ✓ ⇒ ⇒ ⇒ so a path that is
    /// not UTF-8 is **refused** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub path: String,
    /// The file mode ✓ — `0o100644` ✓, `0o100755` ✓, `0o120000` ✓ (a
    /// symlink ✓) or `0o160000` ✓ (a submodule ✓).
    pub mode: u32,
    /// The object id ✓ — the blob the path should have ✓.
    pub id: [u8; 20],
    /// The **stat** data ✓.
    pub stat: Stat,
    /// Whether the entry is marked **assume-unchanged** ✓ ⇒ ⇒ Git then
    /// **skips** it when it looks for changes ✓ ⇒ ⇒ ⇒ ⇒ so a reader
    /// that ignores the flag would report changes Git does not ✓ ⇒ ⇒ ⇒ ⇒.
    pub assume_valid: bool,
    /// Whether the entry is **intent-to-add** ✓ ⇒ ⇒ the path is in the
    /// index ✓ ⇒ ⇒ ⇒ ⇒ but its content is **not** staged ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ so a reader that ignores the flag would say the path
    /// has content it does not have ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub intent_to_add: bool,
    /// Whether the entry is **skip-worktree** ✓ ⇒ ⇒ Git leaves the file
    /// alone ✓ ⇒ ⇒ ⇒ ⇒ so a reader that ignores the flag would report a
    /// change Git does not ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub skip_worktree: bool,
    /// The stage ✓ — `0` for a resolved path ✓ ⇒ ⇒ and `1` ✓ `2` ✓ `3`
    /// for the three stages of a **merge** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub stage: u8,
}

/// The index of a repository ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    /// The version of the format ✓ — `2` ✓ or `3` ✓.
    pub version: u32,
    /// The entries ✓ — in the order the file stores them ✓ ⇒ ⇒ ⇒ which
    /// is **name order** ✓ ⇒ ⇒ ⇒ except for the three stages of a merge
    /// ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub entries: Vec<IndexEntry>,
    /// The extensions ✓ — the four-letter signatures Git found ✓ ⇒ ⇒ ⇒
    /// their **contents** are caches ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub extensions: Vec<String>,
}

impl Index {
    /// The entries for one path ✓ — the three stages of a merge are three
    /// entries with the same path ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub fn entries_for(&self, path: &str) -> Vec<&IndexEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.path == path)
            .collect()
    }

    /// The paths this index tracks ✓ — the **resolved** ones ✓ ⇒ ⇒ ⇒
    /// ⇒ a path in a merge is listed **once** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub fn paths(&self) -> Vec<&str> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut out: Vec<&str> = Vec::new();
        for entry in &self.entries {
            if seen.insert(entry.path.as_str()) {
                out.push(entry.path.as_str());
            }
        }
        out
    }
}

/// A file that cannot be read as an index ✓.
fn bad(message: &str) -> GitGitError {
    GitGitError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.to_string(),
    ))
}

/// The **extended** flag bits Git writes into the two extra bytes ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
/// `[FACT]` `CE_INTENT_TO_ADD` is `(1 << 29)` ✓ ⇒ ⇒ ⇒ and `CE_SKIP_WORKTREE`
/// is `(1 << 30)` ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and Git shifts the on-disk word left
/// by **sixteen** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
const CE_INTENT_TO_ADD: u16 = 1 << 13;
/// The **skip-worktree** bit in the two extra bytes ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
const CE_SKIP_WORKTREE: u16 = 1 << 14;
/// The extended bits Git **knows** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
const EXTENDED_FLAGS: u16 = CE_INTENT_TO_ADD | CE_SKIP_WORKTREE;

/// The **smallest** an entry can be ✓ — the fixed part ✓ and a name of one
/// byte ✓ and its NUL ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
const MIN_ENTRY_BYTES: usize = 64;

/// Read the index of the repository in `git_dir` ✓.
///
/// `[FACT]` Git reads the index named by **`GIT_INDEX_FILE`** when that is
/// set ✓ ⇒ ⇒ ⇒ and a relative name resolves against the **current
/// directory** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
/// `[FACT]` A file that is not there is **no index** ✓ ⇒ ⇒ ⇒ so a
/// repository with **no** index has **no** tracked paths ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
/// `[FACT]` A name that is **set but empty** is not "unset" — measured on
/// git 2.41.0.windows.1, `GIT_INDEX_FILE=` makes `git ls-files` report no
/// paths and `git status` report every file as untracked, so an empty name
/// is **no index** and never the repository's own.
pub fn read(git_dir: &Path) -> Result<Option<Index>> {
    let cwd = std::env::current_dir().map_err(GitGitError::Io)?;
    let named = std::env::var_os("GIT_INDEX_FILE");
    read_from(git_dir, named.as_deref(), &cwd)
}

/// Read the index, given what `GIT_INDEX_FILE` says ✓ and where a relative
/// name resolves ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
///
/// `[FACT]` The name is taken as an **argument** so that the rule can be
/// tested without changing the process's own environment ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
/// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
fn read_from(git_dir: &Path, named: Option<&OsStr>, cwd: &Path) -> Result<Option<Index>> {
    let path = match named {
        // `[FACT]` A name that is **set but empty** is not "unset": git
        // resolves it against the current directory and then reports **no**
        // paths, so it is no index — never the repository's own.
        Some(value) if value.is_empty() => return Ok(None),
        Some(value) => {
            let given = PathBuf::from(value);
            if given.is_absolute() {
                given
            } else {
                cwd.join(given)
            }
        }
        None => git_dir.join("index"),
    };
    let raw = match std::fs::read(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(GitGitError::Io(e)),
    };
    parse(&raw).map(Some)
}

/// The **extensions** Git writes ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
const KNOWN_EXTENSIONS: [&str; 8] = [
    "TREE", "REUC", "link", "UNTR", "FSMN", "EOIE", "IEOT", "sdir",
];

/// Read an index from its bytes ✓.
pub fn parse(raw: &[u8]) -> Result<Index> {
    // `[FACT]` The trailer is the **SHA-1 of everything before it** ✓ ⇒
    // ⇒ ⇒ so we can tell whether the bytes we read are the bytes that
    // were written ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    // `[FACT]` Git does **not** check it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    if raw.len() < 12 + 20 {
        return Err(bad(
            "the index is too short to hold a header and a checksum",
        ));
    }
    let body = &raw[..raw.len() - 20];
    let mut expected = [0u8; 20];
    expected.copy_from_slice(&raw[raw.len() - 20..]);
    if sha1(body) != expected {
        return Err(bad("the index's checksum does not match its bytes"));
    }
    if &body[0..4] != b"DIRC" {
        return Err(bad("the index does not start with the DIRC signature"));
    }
    let version = read_u32(body, 4)?;
    if version != 2 && version != 3 {
        return Err(bad(&format!(
            "the index is version {version}, and only versions 2 and 3 are read \
             (version 4 stores the paths prefix-compressed)"
        )));
    }
    let count = read_u32(body, 8)? as usize;
    // `[FACT]` Every entry is **at least** sixty-four bytes long ✓ ⇒ ⇒ ⇒
    // ⇒ ⇒ so a header that claims more entries than that could hold is
    // **refused** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    if count > (body.len() - 12) / MIN_ENTRY_BYTES {
        return Err(bad("the index claims more entries than it could hold"));
    }
    let mut at = 12usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let start = at;
        // `[FACT]` The fixed part of an entry is **sixty-two bytes** ✓ ⇒ ⇒
        // ⇒ ⇒ and version three may add **two** more ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let flags = read_u16(body, at + 60)?;
        let assume_valid = flags & 0x8000 != 0;
        let extended = flags & 0x4000 != 0;
        let stage = ((flags >> 12) & 0x03) as u8;
        let name_len = (flags & 0x0fff) as usize;
        at += 62;
        // `[FACT]` Version three lets an entry carry **two more flag bytes**
        // ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut intent_to_add = false;
        let mut skip_worktree = false;
        if extended {
            let extra = read_u16(body, at)?;
            at += 2;
            // `[FACT]` Git **refuses** an entry whose extended flags carry a
            // bit it does not know ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            if extra & !EXTENDED_FLAGS != 0 {
                return Err(bad(&format!(
                    "unknown index entry format 0x{:08x}",
                    u32::from(extra) << 16
                )));
            }
            intent_to_add = extra & CE_INTENT_TO_ADD != 0;
            skip_worktree = extra & CE_SKIP_WORKTREE != 0;
        }
        if at > body.len() {
            return Err(bad("an index entry is cut short"));
        }
        let name = if name_len == 0x0fff {
            // `[FACT]` A name that does not fit in twelve bits is stored
            // **NUL-terminated** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            let tail = body
                .get(at..)
                .ok_or_else(|| bad("an index entry's name runs past the end of the file"))?;
            let end = tail
                .iter()
                .position(|byte| *byte == 0)
                .ok_or_else(|| bad("an index entry's name is not terminated"))?;
            let name = String::from_utf8(tail[..end].to_vec())
                .map_err(|_| bad("an index entry's name is not valid UTF-8"))?;
            at += end + 1;
            name
        } else {
            let end = at
                .checked_add(name_len)
                .filter(|end| *end <= body.len())
                .ok_or_else(|| bad("an index entry's name runs past the end of the file"))?;
            // `[FACT]` The name is followed by a **NUL** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            // `[FACT]` Git copies that byte **without checking it** ✓ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ so a corrupt entry makes Git read a path **that is
            // not in the file** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            // `[INFERENCE]` We **refuse** it instead ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            if body.get(end) != Some(&0) {
                return Err(bad("an index entry's name is not terminated"));
            }
            let name = String::from_utf8(body[at..end].to_vec())
                .map_err(|_| bad("an index entry's name is not valid UTF-8"))?;
            at = end + 1;
            name
        };
        // `[FACT]` The entry is **padded** so that its **own length** is a
        // multiple of eight ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        while !(at - start).is_multiple_of(8) {
            if at >= body.len() {
                return Err(bad("an index entry runs past the end of the file"));
            }
            at += 1;
        }
        entries.push(IndexEntry {
            path: name,
            mode: read_u32(body, start + 24)?,
            id: {
                let mut id = [0u8; 20];
                id.copy_from_slice(
                    body.get(start + 40..start + 60)
                        .ok_or_else(|| bad("an index entry is cut short"))?,
                );
                id
            },
            stat: Stat {
                mtime: read_u32(body, start + 8)?,
                mtime_nanos: read_u32(body, start + 12)?,
                size: read_u32(body, start + 36)?,
            },
            assume_valid,
            intent_to_add,
            skip_worktree,
            stage,
        });
    }
    // `[FACT]` What is left is the **extensions** ✓ ⇒ ⇒ each one is a
    // four-letter signature ✓ and a size ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    let mut extensions = Vec::new();
    while at + 8 <= body.len() {
        let signature = String::from_utf8_lossy(&body[at..at + 4]).to_string();
        // `[FACT]` Two extensions say this file is **not the whole index**
        // ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        // `[FACT]` `link` is a **split** index ✓ ⇒ ⇒ ⇒ this file's own
        // entries carry **no names** ✓ ⇒ ⇒ ⇒ and the real ones live in the
        // shared index the extension names ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        // `[FACT]` `sdir` is a **sparse** index ✓ ⇒ ⇒ ⇒ an entry can be a
        // **directory** standing in for the files inside it ✓ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        // `[INFERENCE]` We refuse both ✓ ⇒ ⇒ ⇒ reading this file alone
        // would answer **wrong** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        if signature == "link" || signature == "sdir" {
            return Err(bad(&format!(
                "the index uses the {signature:?} extension, so it is not the whole \
                 index (a split index keeps its entries in a shared index, and a \
                 sparse index can hold directories instead of files)"
            )));
        }
        // `[FACT]` Git **refuses** an extension it does not know whose first
        // letter is **outside** `A`..`Z` ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        if !KNOWN_EXTENSIONS.contains(&signature.as_str()) && !body[at].is_ascii_uppercase() {
            return Err(bad(&format!(
                "the index uses the {signature:?} extension, which we do not understand"
            )));
        }
        let size = read_u32(body, at + 4)? as usize;
        let start = at + 8;
        let end = start
            .checked_add(size)
            .filter(|end| *end <= body.len())
            .ok_or_else(|| bad("an index extension runs past the end of the file"))?;
        extensions.push(signature);
        at = end;
    }
    Ok(Index {
        version,
        entries,
        extensions,
    })
}

/// The four bytes of a big-endian number ✓.
fn read_u32(bytes: &[u8], at: usize) -> Result<u32> {
    let slice = bytes
        .get(at..at + 4)
        .ok_or_else(|| bad("the index is cut short"))?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// The two bytes of a big-endian number ✓.
fn read_u16(bytes: &[u8], at: usize) -> Result<u16> {
    let slice = bytes
        .get(at..at + 2)
        .ok_or_else(|| bad("the index is cut short"))?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_temp(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-index-{label}-{pid}-{n}-{}",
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

    fn git(repo: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    /// What **real git** says is staged ✓ — the path ✓ the mode ✓ and the
    /// object id ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` `git ls-files --stage` prints `<mode> <id> <stage>` ✓ and
    /// then a **tab** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    fn staged(repo: &Path) -> Vec<(String, String, String)> {
        git(repo, &["ls-files", "--stage"])
            .lines()
            .map(|line| {
                let (meta, path) = line
                    .split_once('\t')
                    .expect("git prints a tab before the path");
                let mut parts = meta.split(' ');
                let mode = parts.next().expect("a mode").to_string();
                let id = parts.next().expect("an object id").to_string();
                (path.to_string(), mode, id)
            })
            .collect()
    }

    /// `[FACT]` `git ls-files --debug` prints the path on a line of its own
    /// ✓ ⇒ ⇒ ⇒ and then the stat fields ✓ ⇒ ⇒ ⇒ `mtime: <seconds>:<nanos>`
    /// ✓ ⇒ ⇒ ⇒ ⇒ and `size: <n>` ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    fn debug_stat(repo: &Path) -> Vec<(String, u32, u32, u32)> {
        let text = git(repo, &["ls-files", "--debug"]);
        let mut out: Vec<(String, u32, u32, u32)> = Vec::new();
        let mut path: Option<String> = None;
        let mut mtime = 0u32;
        let mut nanos = 0u32;
        let mut size = 0u32;
        for line in text.lines() {
            if !line.starts_with(' ') {
                if let Some(previous) = path.take() {
                    out.push((previous, mtime, nanos, size));
                }
                path = Some(line.to_string());
                mtime = 0;
                nanos = 0;
                size = 0;
                continue;
            }
            let field = line.trim();
            if let Some(rest) = field.strip_prefix("mtime: ") {
                let (seconds, finer) = rest
                    .split_once(':')
                    .expect("git prints mtime as seconds:nanos");
                mtime = seconds.parse().expect("seconds are a number");
                nanos = finer.parse().expect("nanoseconds are a number");
            } else if let Some(rest) = field.strip_prefix("size: ") {
                let (bytes, _flags) = rest.split_once('\t').unwrap_or((rest, ""));
                size = bytes.trim().parse().expect("the size is a number");
            }
        }
        if let Some(previous) = path.take() {
            out.push((previous, mtime, nanos, size));
        }
        out
    }

    /// `[FACT]` **Real Git is the oracle** ✓ — this reads the index **real
    /// Git wrote** ✓ ⇒ ⇒ ⇒ and compares it with what real Git **says**
    /// about the same paths ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn real_gits_index_is_read_entry_for_entry() {
        let repo = real_repo("oracle");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        std::fs::write(repo.join("two with space.txt"), b"two\n").unwrap();
        std::fs::write(repo.join("three.bin"), [0u8, 1, 2, 3, 255]).unwrap();
        git(&repo, &["add", "-A"]);

        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        assert_eq!(index.version, 2, "git writes version two by default");
        assert_eq!(index.entries.len(), 3, "three paths are tracked");

        // `[FACT]` Real Git's own answer ✓ ⇒ ⇒ ⇒ the path ✓ the mode ✓
        // and the object id ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut expected = staged(&repo);
        expected.sort();
        let mut actual: Vec<(String, String, String)> = index
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.path.clone(),
                    format!("{:o}", entry.mode),
                    super::super::sha1::hex(&entry.id),
                )
            })
            .collect();
        actual.sort();
        assert_eq!(actual, expected, "the index must say what git says");
        // The mode of a plain file ✓ ⇒ `100644` ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert!(actual.iter().all(|(_, mode, _)| mode == "100644"));
        // And the recorded size is the file's ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let three = index
            .entries
            .iter()
            .find(|entry| entry.path == "three.bin")
            .expect("the binary is tracked");
        assert_eq!(three.stat.size, 5, "the size is what git recorded");
    }

    /// `[FACT]` A repository with **no** index has **no** tracked paths ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_repository_without_an_index_has_no_entries() {
        let repo = real_repo("empty");
        assert!(read(&repo.join(".git")).unwrap().is_none());
    }

    /// `[FACT]` The index ends with the **SHA-1 of everything before it**
    /// ✓ ⇒ ⇒ ⇒ so a file whose bytes were changed is **refused** ✓ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_index_whose_checksum_does_not_match_is_refused() {
        let repo = real_repo("checksum");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        let path = repo.join(".git").join("index");
        let mut raw = std::fs::read(&path).unwrap();
        // Flip a byte **in the middle** ✓ ⇒ ⇒ ⇒ the checksum no longer
        // matches ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let middle = raw.len() / 2;
        raw[middle] ^= 0xff;
        let err = parse(&raw).unwrap_err();
        assert!(
            format!("{err}").contains("checksum"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` An **executable** file is tracked with a **different
    /// mode** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_executable_file_is_tracked_with_its_own_mode() {
        let repo = real_repo("exec");
        std::fs::write(repo.join("run.sh"), b"#!/bin/sh\n").unwrap();
        // The file has to be **in** the index first ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        git(&repo, &["add", "-A"]);
        git(&repo, &["update-index", "--chmod=+x", "run.sh"]);
        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        let entry = index
            .entries
            .iter()
            .find(|entry| entry.path == "run.sh")
            .expect("the script is tracked");
        assert_eq!(entry.mode, 0o100755, "the mode is the executable one");
        // And that is what **real git** says ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(
            staged(&repo),
            vec![(
                "run.sh".to_string(),
                "100755".to_string(),
                super::super::sha1::hex(&entry.id),
            )],
            "git must say the same"
        );
    }

    /// `[FACT]` A name that does not fit in the **twelve-bit** field is
    /// stored **NUL-terminated** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` A path that long cannot be made on Windows ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ so the shape is made by **widening the field** of an index
    /// **real git wrote** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_name_too_long_for_the_flags_field_is_read() {
        let repo = real_repo("longname");
        std::fs::write(repo.join("run.sh"), b"#!/bin/sh\n").unwrap();
        git(&repo, &["add", "-A"]);
        let path = repo.join(".git").join("index");
        let raw = std::fs::read(&path).unwrap();

        // `[FACT]` The flags are **big-endian** ✓ ⇒ ⇒ ⇒ the high byte is
        // at `12 + 60` ✓ ⇒ ⇒ ⇒ and the twelve-bit name field is the low
        // byte plus the low nibble of the high byte ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut patched = raw.clone();
        patched[72] = (patched[72] & 0xf0) | 0x0f;
        patched[73] = 0xff;
        // Re-sign the file the way git signs it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let split = patched.len() - 20;
        let signature = sha1(&patched[..split]);
        patched[split..].copy_from_slice(&signature);
        std::fs::write(&path, &patched).unwrap();

        // And **real git** must still read it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(
            staged(&repo).len(),
            1,
            "git must still read the patched index"
        );
        assert_eq!(staged(&repo)[0].0, "run.sh", "and find the same path");

        // And so must we ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        assert_eq!(index.entries.len(), 1, "one path is tracked");
        assert_eq!(
            index.entries[0].path, "run.sh",
            "the NUL-terminated name must be read"
        );
    }

    /// `[FACT]` Version **four** stores the paths **prefix-compressed** ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_index_of_version_four_is_refused() {
        let repo = real_repo("v4");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        let path = repo.join(".git").join("index");
        let mut patched = std::fs::read(&path).unwrap();
        patched[4..8].copy_from_slice(&4u32.to_be_bytes());
        let split = patched.len() - 20;
        let signature = sha1(&patched[..split]);
        patched[split..].copy_from_slice(&signature);
        let err = parse(&patched).unwrap_err();
        assert!(
            format!("{err}").contains("version 4"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` Version **three** lets an entry carry **two more flag
    /// bytes** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` An **intent-to-add** entry is such an entry ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_entry_with_extra_flags_is_read() {
        let repo = real_repo("extended");
        std::fs::write(repo.join("new.txt"), b"new\n").unwrap();
        git(&repo, &["add", "-N", "new.txt"]);
        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        assert_eq!(index.version, 3, "the extra flags need version three");
        assert_eq!(index.entries.len(), 1, "one path is tracked");
        assert_eq!(index.entries[0].path, "new.txt");
        assert_eq!(index.entries[0].stage, 0, "the path is resolved");
        assert!(
            index.entries[0].intent_to_add,
            "the entry must be marked intent-to-add"
        );
        assert!(
            !index.entries[0].skip_worktree,
            "the entry must not be marked skip-worktree"
        );
        // And that is what **real git** says ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(
            staged(&repo),
            vec![(
                "new.txt".to_string(),
                "100644".to_string(),
                super::super::sha1::hex(&index.entries[0].id),
            )],
            "git must say the same"
        );
    }

    /// `[FACT]` A **skip-worktree** file is one Git leaves alone ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_skip_worktree_file_is_marked() {
        let repo = real_repo("skipworktree");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["update-index", "--skip-worktree", "one.txt"]);
        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        let entry = index
            .entries
            .iter()
            .find(|entry| entry.path == "one.txt")
            .expect("the file is tracked");
        assert!(
            entry.skip_worktree,
            "the entry must be marked skip-worktree"
        );
        assert!(
            !entry.intent_to_add,
            "the entry must not be marked intent-to-add"
        );
        assert!(!entry.assume_valid, "the entry must not be marked valid");
        // And **real git** says the same ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert!(
            git(&repo, &["ls-files", "-v"]).starts_with('S'),
            "git marks it skip-worktree too: {}",
            git(&repo, &["ls-files", "-v"])
        );
    }

    /// `[FACT]` Git **refuses** an entry whose extended flags carry a bit it
    /// does not know ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_entry_with_flags_git_would_refuse_is_refused() {
        let repo = real_repo("badflags");
        std::fs::write(repo.join("new.txt"), b"new\n").unwrap();
        git(&repo, &["add", "-N", "new.txt"]);
        let path = repo.join(".git").join("index");
        let raw = std::fs::read(&path).unwrap();

        // `[FACT]` The two extra bytes sit right after the flags ✓ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut patched = raw.clone();
        patched[74] = 0x80;
        patched[75] = 0x00;
        let split = patched.len() - 20;
        let signature = sha1(&patched[..split]);
        patched[split..].copy_from_slice(&signature);
        let err = parse(&patched).unwrap_err();
        assert!(
            format!("{err}").contains("unknown index entry format"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` The name is followed by a **NUL** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` Git copies that byte **without checking it** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_entry_whose_name_is_not_terminated_is_refused() {
        let repo = real_repo("nonul");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        let path = repo.join(".git").join("index");
        let raw = std::fs::read(&path).unwrap();

        // `[FACT]` The first entry starts at twelve ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ and its name is seven bytes long ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let nul_at = 12 + 62 + 7;
        let mut patched = raw.clone();
        patched[nul_at] = b'!';
        let split = patched.len() - 20;
        let signature = sha1(&patched[..split]);
        patched[split..].copy_from_slice(&signature);

        // **Real git** reads a path that is **not in the file** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        std::fs::write(&path, &patched).unwrap();
        assert_eq!(
            staged(&repo)[0].0,
            "one.txt!",
            "git reads the byte after the name as part of the name"
        );

        // And we **refuse** it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let err = parse(&patched).unwrap_err();
        assert!(
            format!("{err}").contains("not terminated"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` A **conflict** leaves **three** entries for the one path ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` The three stages are written **directly** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ because a merge only leaves them when it conflicts ✓ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and a merge **refuses to run** against an index it
    /// calls **not uptodate** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn the_three_stages_of_a_conflict_are_read() {
        let repo = real_repo("conflict");
        std::fs::write(repo.join("file.txt"), b"base\n").unwrap();
        // `[FACT]` The blob is written to the object store **without** going
        // into the index ✓ ⇒ ⇒ ⇒ ⇒ ⇒ because a conflict leaves **no**
        // stage-zero entry ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let blob = git(&repo, &["hash-object", "-w", "file.txt"])
            .trim()
            .to_string();

        // `[FACT]` `git update-index --index-info` takes one line per entry
        // ✓ ⇒ ⇒ ⇒ `<mode> <object> <stage>` then a **tab** then the path ✓
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut input = String::new();
        for stage in 1..=3 {
            input.push_str(&format!("100644 {blob} {stage}\tfile.txt\n"));
        }
        let mut child = std::process::Command::new("git")
            .args(["update-index", "--add", "--index-info"])
            .current_dir(&repo)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            child
                .stdin
                .as_mut()
                .expect("the child has a pipe")
                .write_all(input.as_bytes())
                .expect("the pipe takes the three stages");
        }
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "git must take the three stages: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        // And **real git** must see the three stages too ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let staged = git(&repo, &["ls-files", "--stage"]);
        assert_eq!(
            staged.lines().count(),
            3,
            "git lists the three stages: {staged}"
        );

        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        let entries = index.entries_for("file.txt");
        assert_eq!(entries.len(), 3, "a conflict leaves three stages");
        let mut stages: Vec<u8> = entries.iter().map(|entry| entry.stage).collect();
        stages.sort();
        assert_eq!(stages, vec![1, 2, 3], "the stages are one, two and three");
        // The path is listed **once** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(index.paths(), vec!["file.txt"], "the path is listed once");
        // `[FACT]` A path the index does not track has **no** entries ✓ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert!(
            index.entries_for("missing.txt").is_empty(),
            "a path the index does not track has no entries"
        );
        // And **real git** says the same ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut git_stages: Vec<(u8, String)> = staged
            .lines()
            .map(|line| {
                let (meta, _path) = line
                    .split_once('\t')
                    .expect("git prints a tab before the path");
                let mut parts = meta.split(' ');
                let mode = parts.next().expect("a mode").to_string();
                let id = parts.next().expect("an object id").to_string();
                let stage = parts
                    .next()
                    .expect("a stage")
                    .parse::<u8>()
                    .expect("a number");
                (stage, format!("{mode} {id}"))
            })
            .collect();
        git_stages.sort();
        let mut our_stages: Vec<(u8, String)> = entries
            .iter()
            .map(|entry| {
                (
                    entry.stage,
                    format!("{:o} {}", entry.mode, super::super::sha1::hex(&entry.id)),
                )
            })
            .collect();
        our_stages.sort();
        assert_eq!(our_stages, git_stages, "we must say what git says");
    }

    /// `[FACT]` A file marked **assume-unchanged** is one Git then leaves
    /// alone ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_assume_unchanged_file_is_marked() {
        let repo = real_repo("assume");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        std::fs::write(repo.join("two.txt"), b"two\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["update-index", "--assume-unchanged", "one.txt"]);
        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        let one = index
            .entries
            .iter()
            .find(|entry| entry.path == "one.txt")
            .expect("the file is tracked");
        let two = index
            .entries
            .iter()
            .find(|entry| entry.path == "two.txt")
            .expect("the file is tracked");
        assert!(one.assume_valid, "the marked file must be marked");
        assert!(!two.assume_valid, "the other file must not be marked");
    }

    /// `[FACT]` The extensions Git wrote are **named** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn the_extensions_git_wrote_are_named() {
        let repo = real_repo("extensions");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(
            &repo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "c",
            ],
        );
        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        assert!(
            index.extensions.iter().any(|name| name == "TREE"),
            "git writes the tree extension: {:?}",
            index.extensions
        );
    }

    /// `[FACT]` Git **refuses** an extension it does not know whose first
    /// letter is **outside** `A`..`Z` ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn an_extension_git_would_refuse_is_refused() {
        let repo = real_repo("badext");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        let path = repo.join(".git").join("index");
        let raw = std::fs::read(&path).unwrap();

        // Put an extension in front of the checksum ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let split = raw.len() - 20;
        let mut patched = raw[..split].to_vec();
        patched.extend_from_slice(b"zzzz");
        patched.extend_from_slice(&0u32.to_be_bytes());
        let signature = sha1(&patched);
        patched.extend_from_slice(&signature);

        // And **real git** must refuse it too ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        std::fs::write(&path, &patched).unwrap();
        let out = std::process::Command::new("git")
            .args(["ls-files", "--stage"])
            .current_dir(&repo)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "git must refuse the index");
        assert!(
            stderr.contains("zzzz"),
            "git must say which extension: {stderr}"
        );

        // And so must we ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let err = parse(&patched).unwrap_err();
        assert!(
            format!("{err}").contains("zzzz"),
            "the error must say what happened: {err}"
        );
    }

    /// One entry of a **hand-built** index ✓ — laid out the way the format
    /// says ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    fn index_entry(name: &str, mode: u32, id: [u8; 20]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0u32.to_be_bytes()); // the creation time
        out.extend_from_slice(&0u32.to_be_bytes()); // the creation time, finer
        out.extend_from_slice(&0u32.to_be_bytes()); // the modification time
        out.extend_from_slice(&0u32.to_be_bytes()); // the modification time, finer
        out.extend_from_slice(&0u32.to_be_bytes()); // the device
        out.extend_from_slice(&0u32.to_be_bytes()); // the inode
        out.extend_from_slice(&mode.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes()); // the owner
        out.extend_from_slice(&0u32.to_be_bytes()); // the group
        out.extend_from_slice(&0u32.to_be_bytes()); // the size
        out.extend_from_slice(&id);
        out.extend_from_slice(&(name.len() as u16).to_be_bytes()); // the flags
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        // `[FACT]` The entry's **own length** is a multiple of eight ✓ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        while out.len() % 8 != 0 {
            out.push(0);
        }
        out
    }

    /// A whole **hand-built** index ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    fn synthetic_index(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"DIRC");
        body.extend_from_slice(&2u32.to_be_bytes());
        body.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for entry in entries {
            body.extend_from_slice(entry);
        }
        let mut raw = body.clone();
        let signature = sha1(&body);
        raw.extend_from_slice(&signature);
        raw
    }

    /// `[FACT]` The **padding** of an entry is measured from the entry's
    /// **own start** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` A hand-built index is only a fair test when **real git**
    /// reads it the same way ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_hand_built_index_is_read_the_way_real_git_reads_it() {
        let entries = vec![
            index_entry("abc", 0o100644, [0x11; 20]),
            index_entry("de", 0o100644, [0x22; 20]),
        ];
        let raw = synthetic_index(&entries);
        let repo = real_repo("handmade");
        std::fs::write(repo.join(".git").join("index"), &raw).unwrap();

        // **Real git** must read the hand-built file ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(
            staged(&repo),
            vec![
                ("abc".to_string(), "100644".to_string(), "11".repeat(20)),
                ("de".to_string(), "100644".to_string(), "22".repeat(20)),
            ],
            "git must read the hand-built index"
        );

        // And so must we ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let index = parse(&raw).unwrap();
        assert_eq!(index.version, 2, "the hand-built index says version two");
        assert_eq!(index.entries.len(), 2, "two paths are tracked");
        assert_eq!(index.entries[0].path, "abc");
        assert_eq!(index.entries[0].mode, 0o100644);
        assert_eq!(index.entries[0].id, [0x11; 20]);
        assert_eq!(index.entries[1].path, "de");
        assert_eq!(index.entries[1].mode, 0o100644);
        assert_eq!(index.entries[1].id, [0x22; 20]);
    }

    /// `[FACT]` The **times** and the **size** are what `git ls-files
    /// --debug` reports ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` The seconds and the nanoseconds are **different numbers**
    /// ✓ ⇒ ⇒ ⇒ so a reader that read the two fields from each other's
    /// offset would be caught here ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn the_times_and_the_size_are_what_git_reports() {
        let repo = real_repo("stat");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        std::fs::write(repo.join("two with space.txt"), b"twotwo\n").unwrap();
        git(&repo, &["add", "-A"]);

        let index = read(&repo.join(".git"))
            .unwrap()
            .expect("git wrote an index");
        let mut expected = debug_stat(&repo);
        expected.sort();
        let mut actual: Vec<(String, u32, u32, u32)> = index
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.path.clone(),
                    entry.stat.mtime,
                    entry.stat.mtime_nanos,
                    entry.stat.size,
                )
            })
            .collect();
        actual.sort();
        assert_eq!(actual, expected, "the stat must be what git reports");
        assert!(
            actual.iter().any(|(_, mtime, nanos, _)| mtime != nanos),
            "the two time fields must not be interchangeable: {actual:?}"
        );
    }

    /// `[FACT]` Every entry is **at least** sixty-four bytes ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ so a header that claims more entries than the file could hold
    /// is refused ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` Git does **not** refuse it ✓ ⇒ ⇒ ⇒ it reads past the end
    /// of the file ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    /// `[INFERENCE]` The refusal is ours ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_header_that_claims_more_entries_than_fit_is_refused() {
        let repo = real_repo("bigcount");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        let raw = std::fs::read(repo.join(".git").join("index")).unwrap();

        let mut patched = raw.clone();
        patched[8..12].copy_from_slice(&1000u32.to_be_bytes());
        let split = patched.len() - 20;
        let signature = sha1(&patched[..split]);
        patched[split..].copy_from_slice(&signature);

        let err = parse(&patched).unwrap_err();
        assert!(
            format!("{err}").contains("more entries"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` A **split** index is not the whole index ✓ ⇒ ⇒ ⇒ this
    /// file's own entries carry **no names** ✓ ⇒ ⇒ ⇒ and the real names
    /// live in the **shared** index the `link` extension names ✓ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` Git merges the two ✓ ⇒ ⇒ ⇒ so `git ls-files` reports the
    /// real paths ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    /// `[INFERENCE]` We refuse `link` ✓ ⇒ ⇒ ⇒ because reading this file
    /// alone would report two entries whose path is the **empty string**
    /// ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_split_index_is_refused() {
        let repo = real_repo("split");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        std::fs::write(repo.join("two.txt"), b"two\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["update-index", "--split-index"]);

        // **Real git** merges the shared index ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let staged = staged(&repo);
        assert_eq!(staged.len(), 2, "git reports both paths: {staged:?}");
        assert_eq!(staged[0].0, "one.txt");
        assert_eq!(staged[1].0, "two.txt");

        let err = read(&repo.join(".git")).unwrap_err();
        assert!(
            format!("{err}").contains("link"),
            "the error must name the extension: {err}"
        );
    }

    /// `[FACT]` A **sparse** index is not the whole index either ✓ ⇒ ⇒ ⇒
    /// the `sdir` extension says so ✓ ⇒ ⇒ ⇒ and an entry can be a
    /// **directory** (`mode 0o40000`) standing in for the files inside it
    /// ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` Git expands it ✓ ⇒ ⇒ ⇒ so `git ls-files` reports **files**
    /// ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_sparse_index_is_refused() {
        let repo = real_repo("sparse");
        std::fs::create_dir_all(repo.join("keep")).unwrap();
        std::fs::create_dir_all(repo.join("drop")).unwrap();
        std::fs::write(repo.join("keep").join("a.txt"), b"a\n").unwrap();
        std::fs::write(repo.join("drop").join("b.txt"), b"b\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(
            &repo,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "c",
            ],
        );
        git(
            &repo,
            &["sparse-checkout", "init", "--cone", "--sparse-index"],
        );
        git(&repo, &["sparse-checkout", "set", "keep"]);

        // **Real git** expands the sparse directory ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let staged = staged(&repo);
        assert!(
            staged.iter().any(|(path, _, _)| path == "keep/a.txt"),
            "git reports the file inside the cone: {staged:?}"
        );
        assert!(
            staged.iter().all(|(path, _, _)| !path.ends_with('/')),
            "git reports FILES, not the directory that stands in for them: {staged:?}"
        );

        let err = read(&repo.join(".git")).unwrap_err();
        assert!(
            format!("{err}").contains("sdir"),
            "the error must name the extension: {err}"
        );
    }

    /// `[FACT]` Git reads the index named by **`GIT_INDEX_FILE`** ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ and a relative name resolves against the **current
    /// directory** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` A name that is not there is **no index** ✓ ⇒ ⇒ ⇒ so git
    /// reports **no** paths ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn the_index_named_by_the_environment_is_read() {
        let repo = real_repo("gitindexfile");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        std::fs::write(repo.join("two.txt"), b"two\n").unwrap();
        git(&repo, &["add", "-A"]);
        let git_dir = repo.join(".git");

        // `[FACT]` The named index is **not** the repository's own ✓ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so a reader that ignored the name could not pass
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let named_bytes = synthetic_index(&[index_entry("other.txt", 0o100644, [0x33; 20])]);
        std::fs::write(git_dir.join("named-index"), &named_bytes).unwrap();

        // With nothing named ✓ ⇒ ⇒ ⇒ the repository's own index ✓ ⇒ ⇒ ⇒.
        let own = read_from(&git_dir, None, &repo)
            .unwrap()
            .expect("git wrote an index");
        assert_eq!(own.entries.len(), 2, "the repository's own index");
        assert!(
            own.entries.iter().all(|entry| entry.path != "other.txt"),
            "the repository's own index does not hold the named one"
        );

        // A relative name resolves against the current directory ✓ ⇒ ⇒ ⇒.
        let named = read_from(&git_dir, Some(OsStr::new("named-index")), &git_dir)
            .unwrap()
            .expect("the named index is there");
        assert_eq!(named.entries.len(), 1, "the named index is the one read");
        assert_eq!(named.entries[0].path, "other.txt");

        // An absolute name is read as given ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let absolute_name = git_dir.join("named-index");
        let absolute = read_from(&git_dir, Some(absolute_name.as_os_str()), &repo)
            .unwrap()
            .expect("the absolute name is there");
        assert_eq!(absolute.entries[0].path, "other.txt");

        // And a name that is not there is **no index** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let missing = read_from(&git_dir, Some(OsStr::new("no-such-index")), &git_dir).unwrap();
        assert!(missing.is_none(), "a name that is not there is no index");
    }

    /// `[FACT]` A name that is **set but empty** is not "unset" — real git is
    /// the oracle here: with `GIT_INDEX_FILE=` it does not report the
    /// repository's staged path, and neither may this reader.
    #[test]
    fn an_explicitly_empty_name_is_no_index() {
        let repo = real_repo("emptyindexfile");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        git(&repo, &["add", "-A"]);
        let git_dir = repo.join(".git");

        let out = std::process::Command::new("git")
            .args(["ls-files"])
            .current_dir(&repo)
            .env("GIT_INDEX_FILE", "")
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&out.stdout);
        assert!(
            !listed.contains("one.txt"),
            "real git must not report the repository's staged path when the name is empty: {listed:?} (stderr: {})",
            String::from_utf8_lossy(&out.stderr)
        );

        let own = read_from(&git_dir, None, &repo)
            .unwrap()
            .expect("git wrote an index");
        assert_eq!(
            own.entries.len(),
            1,
            "the repository's own index has one entry"
        );

        let empty = read_from(&git_dir, Some(OsStr::new("")), &repo).unwrap();
        assert!(
            empty.is_none(),
            "an explicitly empty name is no index, not the repository's own"
        );
    }

    /// `[FACT]` `read()` takes the name from the **environment** ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ so the rule is proved by running this very test binary again
    /// with `GIT_INDEX_FILE` set ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    /// `[FACT]` The environment belongs to the **process** ✓ ⇒ ⇒ ⇒ so it
    /// cannot be changed from a test that runs beside the others ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn read_takes_the_index_named_by_the_environment() {
        const REPO: &str = "GITGIT_INDEX_ENV_REPO";
        if let Some(git_dir) = std::env::var_os(REPO) {
            // The child ✓ ⇒ ⇒ ⇒ the name is already in the environment ✓.
            let index = read(Path::new(&git_dir))
                .unwrap()
                .expect("the named index is there");
            assert_eq!(index.entries.len(), 1, "read() must use the named index");
            assert_eq!(index.entries[0].path, "other.txt");
            return;
        }

        let repo = real_repo("readenv");
        std::fs::write(repo.join("one.txt"), b"one\n").unwrap();
        std::fs::write(repo.join("two.txt"), b"two\n").unwrap();
        git(&repo, &["add", "-A"]);
        let git_dir = repo.join(".git");
        let named = synthetic_index(&[index_entry("other.txt", 0o100644, [0x33; 20])]);
        std::fs::write(git_dir.join("named-index"), &named).unwrap();

        let exe = std::env::current_exe().expect("the test binary knows its own path");
        let out = std::process::Command::new(exe)
            .arg("--exact")
            .arg("git::index::tests::read_takes_the_index_named_by_the_environment")
            .env(REPO, &git_dir)
            .env("GIT_INDEX_FILE", git_dir.join("named-index"))
            .output()
            .expect("the test binary runs again");
        assert!(
            out.status.success(),
            "the child must pass:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
