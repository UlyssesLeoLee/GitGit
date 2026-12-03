//! Which objects a client needs ✓ — the walk that answers "what has to
//! be in the pack" ✓.
//!
//! `[FACT]` A **commit** names a **tree** ✓ and its **parents** ✓ ⇒
//! the objects a client needs are everything those trees name ✓ ⇒
//! walked **all the way down** ✓ ⇒ plus the whole **history** ✓.
//!
//! `[FACT]` A **tree**'s entries name **blobs** ✓ and **subtrees** ✓ ⇒
//! a subtree is walked too ✓ ⇒ the walk ends at the blobs ✓.
//!
//! `[FACT]` A tree entry with the mode `160000` ✓ is a **gitlink** ✓ —
//! a commit that lives in **another** repository ✓ ⇒ its object is **not
//! here** ✓ ⇒ the walk must **skip** it ✓ ⇒ a reader that walked into
//! it would fail on an object that does not exist ✓.
//!
//! `[INFERENCE]` The list is **sorted** ✓ ⇒ the pack written from it is
//! the same every time ✓ ⇒ two servers answer the same fetch the same
//! way ✓ ⇒ and a pack can be compared byte for byte ✓.

use std::collections::HashSet;

use crate::error::Result;

use super::object::{Commit, ObjectKind, Tree};
use super::odb::ObjectStore;
use super::sha1::{from_hex, hex};

/// The mode Git writes for a **gitlink** ✓ — a commit in another
/// repository ✓.
const GITLINK_MODE: &str = "160000";

/// Every object a client needs to have the wanted ones ✓.
///
/// `[FACT]` The wanted object is **in** the list ✓ — a client that
/// wanted a commit needs that commit ✓ ⇒ and everything it reaches ✓.
pub fn reachable(store: &ObjectStore, wants: &[String]) -> Result<Vec<[u8; 20]>> {
    let mut seen: HashSet<[u8; 20]> = HashSet::new();
    let mut out: Vec<[u8; 20]> = Vec::new();
    let mut pending: Vec<String> = wants.to_vec();

    while let Some(id) = pending.pop() {
        let bytes = from_hex(&id)?;
        // `[FACT]` An object is only walked **once** ✓ — a commit's
        // history can reach the same tree twice ✓ ⇒ without this the
        // list would hold the same object many times over ✓.
        if !seen.insert(bytes) {
            continue;
        }
        let (kind, content) = store.read(&id)?;
        match kind {
            ObjectKind::Commit => {
                out.push(bytes);
                let commit = Commit::parse(&content)?;
                if let Some(tree) = commit.tree() {
                    pending.push(tree);
                }
                for parent in commit.parents() {
                    pending.push(parent);
                }
            }
            ObjectKind::Tree => {
                out.push(bytes);
                let tree = Tree::parse(&content)?;
                for entry in &tree.entries {
                    // `[FACT]` A gitlink points at another repository ✓ ⇒
                    // there is no object here to read ✓ ⇒ it is skipped ✓.
                    if entry.mode == GITLINK_MODE {
                        continue;
                    }
                    pending.push(hex(&entry.id));
                }
            }
            ObjectKind::Tag => {
                out.push(bytes);
                // `[FACT]` An annotated tag names the object it points at
                // ✓ ⇒ the client needs that one too ✓ ⇒ it is followed ✓.
                if let Some(target) = tag_target(&content) {
                    pending.push(target);
                }
            }
            ObjectKind::Blob => {
                out.push(bytes);
            }
        }
    }

    out.sort_unstable();
    Ok(out)
}

/// The object an **annotated tag** points at ✓.
///
/// `[FACT]` A tag object starts with `object <id>` ✓ ⇒ that line is
/// where the target is ✓ ⇒ a tag that does not have one is **refused**
/// ✓ rather than walked into nothing ✓.
fn tag_target(content: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(content);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("object ") {
            let id = rest.trim();
            if id.len() == 40 {
                return Some(id.to_string());
            }
            return None;
        }
        // `[FACT]` The header ends at the blank line ✓ ⇒ a line after it
        // is the message ✓ ⇒ not a header line ✓ ⇒ the walk stops ✓.
        if line.is_empty() {
            return None;
        }
    }
    None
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
            "gitgit-test-reachable-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git(repo: &PathBuf, args: &[&str]) -> std::process::Output {
        std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap()
    }

    /// A repository with two commits ✓ — each with its own file ✓.
    fn two_commits(label: &str) -> (PathBuf, String) {
        let dir = unique_temp(label);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(git(&repo, &["init", "-q"]).status.success());
        std::fs::write(repo.join("a.txt"), "first\n").unwrap();
        assert!(git(&repo, &["add", "-A"]).status.success());
        assert!(git(
            &repo,
            &[
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "one",
            ]
        )
        .status
        .success());
        std::fs::write(repo.join("b.txt"), "second\n").unwrap();
        assert!(git(&repo, &["add", "-A"]).status.success());
        assert!(git(
            &repo,
            &[
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "two",
            ]
        )
        .status
        .success());
        let head = String::from_utf8_lossy(&git(&repo, &["rev-parse", "HEAD"]).stdout)
            .trim()
            .to_string();
        (repo, head)
    }

    /// `[FACT]` **Real Git is the oracle** ✓ — the objects a commit needs
    /// ✓ are the ones `git rev-list --objects` lists ✓ ⇒ this walk must
    /// find **the same set** ✓ ⇒ not the same order ✓ ⇒ not a guess ✓.
    #[test]
    fn the_objects_a_commit_needs_are_exactly_the_ones_git_lists() {
        let (repo, head) = two_commits("oracle");
        let store = ObjectStore::open(&repo.join(".git"));
        let ours = reachable(&store, std::slice::from_ref(&head)).unwrap();

        let out = git(&repo, &["rev-list", "--objects", &head]);
        assert!(out.status.success(), "git rev-list failed");
        let theirs: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .map(|id| id.to_string())
            .collect();

        let ours_hex: Vec<String> = ours.iter().map(|id| hex(id)).collect();
        assert_eq!(
            ours_hex.len(),
            theirs.len(),
            "we found {} objects, git found {}: ours={ours_hex:?} theirs={theirs:?}",
            ours_hex.len(),
            theirs.len()
        );
        for id in &theirs {
            assert!(
                ours_hex.contains(id),
                "git lists {id} and we do not: ours={ours_hex:?}"
            );
        }
    }

    /// `[FACT]` A **subtree** is walked too ✓ ⇒ the blobs under it are in
    /// the list ✓ ⇒ otherwise a client would get a tree it cannot read ✓.
    #[test]
    fn a_blob_under_a_subtree_is_in_the_list() {
        let (repo, _head) = two_commits("subtree");
        std::fs::create_dir_all(repo.join("deep/nested")).unwrap();
        std::fs::write(repo.join("deep/nested/c.txt"), "deep\n").unwrap();
        assert!(git(&repo, &["add", "-A"]).status.success());
        assert!(git(
            &repo,
            &[
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "three",
            ]
        )
        .status
        .success());
        let head = String::from_utf8_lossy(&git(&repo, &["rev-parse", "HEAD"]).stdout)
            .trim()
            .to_string();

        let store = ObjectStore::open(&repo.join(".git"));
        let ours = reachable(&store, std::slice::from_ref(&head)).unwrap();
        let ours_hex: Vec<String> = ours.iter().map(|id| hex(id)).collect();

        let blob =
            String::from_utf8_lossy(&git(&repo, &["rev-parse", "HEAD:deep/nested/c.txt"]).stdout)
                .trim()
                .to_string();
        assert!(
            ours_hex.contains(&blob),
            "the blob under the subtree is missing: {ours_hex:?}"
        );
    }

    /// `[FACT]` A **gitlink** points at a commit in **another**
    /// repository ✓ ⇒ there is no object here for it ✓ ⇒ the walk must
    /// skip it ✓ ⇒ a reader that followed it would fail on an object
    /// that does not exist ✓.
    #[test]
    fn a_gitlink_is_not_walked_into() {
        let (repo, _head) = two_commits("gitlink");
        // A commit in **another** repository ✓ ⇒ its object is not here ✓.
        let other = unique_temp("gitlink-other");
        assert!(git(&other, &["init", "-q"]).status.success());
        std::fs::write(other.join("x.txt"), "x\n").unwrap();
        assert!(git(&other, &["add", "-A"]).status.success());
        assert!(git(
            &other,
            &[
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "other",
            ]
        )
        .status
        .success());
        let other_head = String::from_utf8_lossy(&git(&other, &["rev-parse", "HEAD"]).stdout)
            .trim()
            .to_string();

        // The tree is written by hand ✓ — `git submodule` needs more
        // setup than this test wants ✓ ⇒ the entry is written the way
        // git writes it ✓ ⇒ mode `160000` ✓ ⇒ the object is another
        // repository's commit ✓.
        let blob_id = String::from_utf8_lossy(&git(&repo, &["rev-parse", "HEAD:a.txt"]).stdout)
            .trim()
            .to_string();
        let entries = super::super::object::sorted(vec![
            super::super::object::TreeEntry {
                mode: "100644".to_string(),
                name: b"a.txt".to_vec(),
                id: from_hex(&blob_id).unwrap(),
            },
            super::super::object::TreeEntry {
                mode: GITLINK_MODE.to_string(),
                name: b"sub".to_vec(),
                id: from_hex(&other_head).unwrap(),
            },
        ]);
        let tree = super::super::object::Tree { entries };
        let tree_bytes = tree.write();

        let store = ObjectStore::open(&repo.join(".git"));
        let tree_id = store.write(ObjectKind::Tree, &tree_bytes).unwrap();

        // The walk must not fail on the gitlink ✓ ⇒ and the gitlink's id
        // must not be in the list ✓.
        let ours = reachable(&store, &[hex(&tree_id)]).unwrap();
        let ours_hex: Vec<String> = ours.iter().map(|id| hex(id)).collect();
        assert!(
            !ours_hex.contains(&other_head),
            "the gitlink was walked into: {ours_hex:?}"
        );
    }
}
