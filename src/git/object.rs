//! Git objects: what they are, how they are named, and how the
//! structured kinds are written down.
//!
//! `[FACT]` A Git object is a **type** ✓ (blob ✓, tree ✓, commit ✓, tag
//! ✓) and **bytes** ✓. Its **id** is the SHA-1 of the header and the
//! bytes together ✓ — the header being `<type> <size>\0` ✓.
//!
//! `[FACT]` The id is the object's **identity** ✓: two objects with the
//! same type and the same bytes are the same object ✓, and the id is
//! what a ref points at ✓. So the id has to come out **byte for byte
//! the same as Git's** ✓, or the repository is a different repository ✓.
//!
//! `[FACT]` The three structured kinds are **text** ✓ with a header
//! block, a blank line, and a body ✓:
//!
//! - a **tree** is not text ✓ — it is a sequence of
//!   `<mode> <name>\0<20 raw id bytes>` ✓;
//! - a **commit** is `tree`, zero or more `parent` lines ✓, `author`
//!   ✓, `committer` ✓, a blank line ✓, and the message ✓;
//! - a **tag** is `object`, `type`, `tag`, `tagger`, a blank line, and
//!   the message ✓.
//!
//! `[INFERENCE]` The identity header is what lets one object be stored
//! once ✓ and referenced by everyone ✓; the rest of this module exists
//! so that this repository can *read* and *write* those objects without
//! asking Git for help ✓ (ADR-0026 ✓).

use crate::error::{GitGitError, Result};

use super::sha1::sha1;

/// The kind of a Git object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    /// The contents of a file.
    Blob,
    /// A directory.
    Tree,
    /// A snapshot of a tree, with its history.
    Commit,
    /// A named pointer at another object.
    Tag,
}

impl ObjectKind {
    /// The name Git writes in the header ✓.
    pub fn as_str(self) -> &'static str {
        match self {
            ObjectKind::Blob => "blob",
            ObjectKind::Tree => "tree",
            ObjectKind::Commit => "commit",
            ObjectKind::Tag => "tag",
        }
    }

    /// The kind whose header name is `name` ✓.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "blob" => Some(ObjectKind::Blob),
            "tree" => Some(ObjectKind::Tree),
            "commit" => Some(ObjectKind::Commit),
            "tag" => Some(ObjectKind::Tag),
            _ => None,
        }
    }
}

/// The bytes Git hashes before the content ✓: `<type> <size>\0` ✓.
pub fn object_header(kind: ObjectKind, len: usize) -> Vec<u8> {
    format!("{} {len}\0", kind.as_str()).into_bytes()
}

/// The id of an object ✓: the SHA-1 of its header and its content ✓.
pub fn object_id(kind: ObjectKind, content: &[u8]) -> [u8; 20] {
    let mut bytes = object_header(kind, content.len());
    bytes.extend_from_slice(content);
    sha1(&bytes)
}

/// The id of an object ✓, as the forty hex characters Git prints ✓.
pub fn object_id_hex(kind: ObjectKind, content: &[u8]) -> String {
    let mut bytes = object_header(kind, content.len());
    bytes.extend_from_slice(content);
    super::sha1::sha1_hex(&bytes)
}

/// One entry of a tree ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// The mode, as Git writes it ✓ — `100644` ✓, `100755` ✓,
    /// `120000` ✓, `040000` ✓ or `160000` ✓.
    pub mode: String,
    /// The name ✓ — a path segment ✓, never with a slash in it ✓.
    pub name: Vec<u8>,
    /// The id of the object the entry points at ✓.
    pub id: [u8; 20],
}

impl TreeEntry {
    /// `[FACT]` Whether the entry is a directory ✓.
    pub fn is_tree(&self) -> bool {
        self.mode == "40000" || self.mode == "040000"
    }
}

/// A directory ✓ — the entries Git writes in the order it writes them ✓.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    /// The entries ✓, in Git's order ✓.
    pub entries: Vec<TreeEntry>,
}

/// `[FACT]` Git sorts a tree's entries by name ✓ — and a **directory**
/// compares as if its name ended with a slash ✓, so `a.txt` sorts
/// before the directory `a` ✓. The rule is what makes a tree's bytes
/// canonical ✓, and a canonical tree is what makes its id canonical ✓.
fn sort_key(entry: &TreeEntry) -> Vec<u8> {
    let mut key = entry.name.clone();
    if entry.is_tree() {
        key.push(b'/');
    }
    key
}

/// The order Git writes a tree's entries in ✓.
pub fn sorted(mut entries: Vec<TreeEntry>) -> Vec<TreeEntry> {
    entries.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
    entries
}

impl Tree {
    /// Read a tree ✓.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut entries = Vec::new();
        let mut at = 0usize;
        while at < bytes.len() {
            let space = bytes[at..].iter().position(|b| *b == b' ').ok_or_else(|| {
                GitGitError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "a tree entry has no mode separator",
                ))
            })?;
            let mode = String::from_utf8_lossy(&bytes[at..at + space]).into_owned();
            at += space + 1;
            let nul = bytes[at..].iter().position(|b| *b == 0).ok_or_else(|| {
                GitGitError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "a tree entry has no name terminator",
                ))
            })?;
            let name = bytes[at..at + nul].to_vec();
            at += nul + 1;
            if bytes.len() - at < 20 {
                return Err(GitGitError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "a tree entry is cut short",
                )));
            }
            let mut id = [0u8; 20];
            id.copy_from_slice(&bytes[at..at + 20]);
            at += 20;
            entries.push(TreeEntry { mode, name, id });
        }
        Ok(Tree { entries })
    }

    /// The bytes of the tree ✓.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for entry in sorted(self.entries.clone()) {
            out.extend_from_slice(entry.mode.as_bytes());
            out.push(b' ');
            out.extend_from_slice(&entry.name);
            out.push(0);
            out.extend_from_slice(&entry.id);
        }
        out
    }

    /// The id of the tree ✓.
    pub fn id(&self) -> [u8; 20] {
        object_id(ObjectKind::Tree, &self.write())
    }
}

/// A signature ✓ — who did something, and when ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// The name ✓.
    pub name: String,
    /// The email ✓.
    pub email: String,
    /// The moment ✓, in seconds since the Unix epoch ✓.
    pub when_unix: i64,
    /// The offset from UTC ✓, in seconds ✓ — `+0900` is `9 * 3600` ✓.
    pub offset_seconds: i32,
}

impl Signature {
    /// Write the signature the way Git writes it ✓.
    pub fn write(&self) -> String {
        format!(
            "{} <{}> {} {}",
            self.name,
            self.email,
            self.when_unix,
            offset_text(self.offset_seconds)
        )
    }

    /// Read a signature the way Git writes it ✓.
    ///
    /// `[FACT]` The shape is `name <email> <unix seconds> <±hhmm>` ✓ —
    /// the offset has **no colon** ✓.
    pub fn parse(text: &str) -> Option<Self> {
        let open = text.rfind('<')?;
        let close = text[open..].find('>')? + open;
        let name = text[..open].trim_end().to_string();
        let email = text[open + 1..close].to_string();
        let rest = text[close + 1..].trim();
        let mut parts = rest.split_whitespace();
        let when_unix = parts.next()?.parse().ok()?;
        let offset = parts.next().and_then(parse_offset)?;
        Some(Signature {
            name,
            email,
            when_unix,
            offset_seconds: offset,
        })
    }
}

/// The `+0900` form Git writes ✓.
pub fn offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let magnitude = seconds.abs();
    format!(
        "{sign}{:02}{:02}",
        magnitude / 3600,
        (magnitude % 3600) / 60
    )
}

/// The `+0900` form, read back ✓.
pub fn parse_offset(text: &str) -> Option<i32> {
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if digits.len() != 4 {
        return None;
    }
    let hours: i32 = digits[..2].parse().ok()?;
    let minutes: i32 = digits[2..].parse().ok()?;
    Some(sign * (hours * 3600 + minutes * 60))
}

/// A commit ✓ — a tree, its parents, who made it, and the message ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// The tree the commit points at ✓.
    pub tree: String,
    /// The parents ✓ — empty for the first commit ✓.
    pub parents: Vec<String>,
    /// Who wrote it ✓.
    pub author: Signature,
    /// Who committed it ✓.
    pub committer: Signature,
    /// The message ✓ — everything after the blank line ✓.
    pub message: String,
}

impl Commit {
    /// The bytes of the commit ✓.
    pub fn write(&self) -> Vec<u8> {
        let mut out = String::new();
        out.push_str(&format!("tree {}\n", self.tree));
        for parent in &self.parents {
            out.push_str(&format!("parent {parent}\n"));
        }
        out.push_str(&format!("author {}\n", self.author.write()));
        out.push_str(&format!("committer {}\n", self.committer.write()));
        out.push('\n');
        out.push_str(&self.message);
        out.into_bytes()
    }

    /// The id of the commit ✓.
    pub fn id(&self) -> [u8; 20] {
        object_id(ObjectKind::Commit, &self.write())
    }

    /// Read a commit ✓.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let text = String::from_utf8_lossy(bytes);
        let (head, message) = text.split_once("\n\n").ok_or_else(|| {
            GitGitError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a commit has no message",
            ))
        })?;
        let mut tree = None;
        let mut parents = Vec::new();
        let mut author = None;
        let mut committer = None;
        for line in head.lines() {
            if let Some(value) = line.strip_prefix("tree ") {
                tree = Some(value.trim().to_string());
            } else if let Some(value) = line.strip_prefix("parent ") {
                parents.push(value.trim().to_string());
            } else if let Some(value) = line.strip_prefix("author ") {
                author = Signature::parse(value);
            } else if let Some(value) = line.strip_prefix("committer ") {
                committer = Signature::parse(value);
            }
        }
        let tree = tree.ok_or_else(|| {
            GitGitError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a commit has no tree",
            ))
        })?;
        let author = author.ok_or_else(|| {
            GitGitError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a commit has no author",
            ))
        })?;
        let committer = committer.ok_or_else(|| {
            GitGitError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a commit has no committer",
            ))
        })?;
        Ok(Commit {
            tree,
            parents,
            author,
            committer,
            message: message.to_string(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// The id of an empty blob ✓ — the one every Git repository has ✓.
    #[test]
    fn an_empty_blob_has_the_id_git_gives_it() {
        // `[FACT]` `git hash-object -t blob --stdin` on empty input.
        assert_eq!(
            object_id_hex(ObjectKind::Blob, b""),
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
    }

    /// `[FACT]` The id of a blob is the SHA-1 of its header and its
    /// bytes ✓ — so the header is part of the hash ✓ and a blob with
    /// the same bytes as a tree has a **different** id ✓.
    #[test]
    fn the_kind_is_part_of_the_id() {
        let content = b"hello\n";
        assert_ne!(
            object_id_hex(ObjectKind::Blob, content),
            object_id_hex(ObjectKind::Tree, content)
        );
    }

    /// `[FACT]` A tree's entries are sorted by name ✓, and a directory
    /// compares as if its name ended with a slash ✓ — so `a.txt` comes
    /// before the directory `a` ✓.
    #[test]
    fn a_tree_is_sorted_the_way_git_sorts_it() {
        let entries = vec![
            TreeEntry {
                mode: "40000".to_string(),
                name: b"a".to_vec(),
                id: [1u8; 20],
            },
            TreeEntry {
                mode: "100644".to_string(),
                name: b"a.txt".to_vec(),
                id: [2u8; 20],
            },
            TreeEntry {
                mode: "100644".to_string(),
                name: b"b".to_vec(),
                id: [3u8; 20],
            },
        ];
        let names: Vec<String> = sorted(entries)
            .iter()
            .map(|e| String::from_utf8_lossy(&e.name).into_owned())
            .collect();
        assert_eq!(names, vec!["a.txt", "a", "b"]);
    }

    /// `[FACT]` A tree round-trips ✓: what is written is what is read ✓.
    #[test]
    fn a_tree_round_trips() {
        let tree = Tree {
            entries: vec![TreeEntry {
                mode: "100644".to_string(),
                name: b"file.txt".to_vec(),
                id: [7u8; 20],
            }],
        };
        let bytes = tree.write();
        let read = Tree::parse(&bytes).unwrap();
        assert_eq!(read.entries, tree.entries);
        assert_eq!(read.id(), tree.id());
    }

    /// `[FACT]` A signature round-trips ✓ — including the offset ✓,
    /// which Git writes **without** a colon ✓.
    #[test]
    fn a_signature_round_trips() {
        let signature = Signature {
            name: "Ulysses".to_string(),
            email: "ulysses@example.invalid".to_string(),
            when_unix: 1_700_000_000,
            offset_seconds: 9 * 3600,
        };
        let text = signature.write();
        assert!(text.ends_with("+0900"), "got: {text}");
        assert_eq!(Signature::parse(&text), Some(signature));
    }

    /// `[FACT]` A commit round-trips ✓.
    #[test]
    fn a_commit_round_trips() {
        let commit = Commit {
            tree: "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_string(),
            parents: vec!["1111111111111111111111111111111111111111".to_string()],
            author: Signature {
                name: "Ulysses".to_string(),
                email: "ulysses@example.invalid".to_string(),
                when_unix: 1_700_000_000,
                offset_seconds: 0,
            },
            committer: Signature {
                name: "Ulysses".to_string(),
                email: "ulysses@example.invalid".to_string(),
                when_unix: 1_700_000_000,
                offset_seconds: 0,
            },
            message: "the first commit\n".to_string(),
        };
        let bytes = commit.write();
        assert_eq!(Commit::parse(&bytes).unwrap(), commit);
    }

    // ── the oracle: real Git, right here ────────────────────────────────────
    //
    // `[FACT]` ADR-0026 §2 ✓: real Git stays in the **tests** ✓, as the
    // **oracle** ✓ — the fixtures are made by Git ✓ and the answers come
    // from Git ✓ ⇒ "we agree with Git" is a thing with evidence behind
    // it ✓ rather than a thing this repository says about itself ✓.

    /// The id real Git gives a blob ✓.
    fn git_blob_id(content: &[u8]) -> String {
        let mut child = std::process::Command::new("git")
            .args(["hash-object", "-t", "blob", "--stdin"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("git is not on PATH - the oracle is missing");
        {
            use std::io::Write;
            child.stdin.as_mut().unwrap().write_all(content).unwrap();
        }
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "git hash-object failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// The id real Git gives a tree ✓ — built from `entries` ✓, each one
    /// `(<mode>, <type>, <id>, <name>)` ✓.
    fn git_tree_id(entries: &[(&str, &str, &str, &str)]) -> String {
        let mut input = String::new();
        for (mode, kind, id, name) in entries {
            input.push_str(&format!("{mode} {kind} {id}\t{name}\n"));
        }
        let mut child = std::process::Command::new("git")
            .args(["mktree", "--missing"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("git is not on PATH - the oracle is missing");
        {
            use std::io::Write;
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
        }
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "git mktree failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// `[FACT]` The id of a blob is the one real Git computes ✓ — byte
    /// for byte ✓. A different byte here means our object naming is
    /// wrong ✓, and every object in every repository would be wrong ✓.
    #[test]
    fn real_git_gives_the_same_id_for_the_same_blob() {
        for content in [
            b"".to_vec(),
            b"hello".to_vec(),
            b"a blob with a newline\n".to_vec(),
            "a blob with a non-ascii byte: \u{e9}\n".as_bytes().to_vec(),
        ] {
            assert_eq!(
                object_id_hex(ObjectKind::Blob, &content),
                git_blob_id(&content),
                "our blob id differs from Git's for {content:?}"
            );
        }
    }

    /// `[FACT]` The id of a tree is the one real Git computes ✓ — which
    /// means the **order** of the entries has to be Git's ✓ (a directory
    /// compares as if its name ended with a slash ✓) and the bytes of
    /// each entry have to be Git's ✓.
    #[test]
    fn real_git_gives_the_same_id_for_the_same_tree() {
        let empty_blob = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
        let entries = vec![
            TreeEntry {
                mode: "100644".to_string(),
                name: b"a.txt".to_vec(),
                id: hex_to_id(empty_blob),
            },
            TreeEntry {
                mode: "40000".to_string(),
                name: b"a".to_vec(),
                id: hex_to_id(empty_blob),
            },
            TreeEntry {
                mode: "100755".to_string(),
                name: b"run.sh".to_vec(),
                id: hex_to_id(empty_blob),
            },
        ];
        let tree = Tree {
            entries: entries.clone(),
        };
        let expected = git_tree_id(&[
            ("100644", "blob", empty_blob, "a.txt"),
            ("40000", "tree", empty_blob, "a"),
            ("100755", "blob", empty_blob, "run.sh"),
        ]);
        assert_eq!(
            super::super::sha1::hex(&tree.id()),
            expected,
            "our tree id differs from Git's"
        );
    }

    /// Twenty bytes from forty hex characters ✓.
    fn hex_to_id(hex: &str) -> [u8; 20] {
        let mut id = [0u8; 20];
        for (i, byte) in id.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
        }
        id
    }
}
