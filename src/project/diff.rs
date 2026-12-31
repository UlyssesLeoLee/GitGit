//! A diff as data, and where a line went when the code around it changed.

use serde::Serialize;

use crate::error::{GitGitError, Result};

use super::files::{self, Blob};
use super::git::{Git, ZERO_ID};
use crate::lfs::LfsStore;

/// More than this in one answer helps nobody read it.
const MAX_PATCH_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FILE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    /// `" "`, `"+"`, `"-"`, or `"\\"` for git's note about a last line.
    pub kind: char,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileDiff {
    pub old_path: String,
    pub new_path: String,
    /// `added`, `deleted`, `renamed`, `copied`, `type_changed`, `modified`.
    pub status: &'static str,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
    /// Too large to show here.
    pub truncated: bool,
    pub hunks: Vec<Hunk>,
    /// What the file was before and is after, for a file whose lines say
    /// nothing.
    pub old_blob: Option<Blob>,
    pub new_blob: Option<Blob>,
}

pub fn between(git: &Git, lfs: &LfsStore, base: &str, head: &str) -> Result<Vec<FileDiff>> {
    let raw = git.run(&[
        "diff",
        "--raw",
        "-z",
        "-M",
        "--abbrev=40",
        "--no-ext-diff",
        base,
        head,
        "--",
    ])?;
    let (mut files, ids) = parse_raw(&raw)?;
    let (patch, complete) = git.run_capped(
        &[
            "diff",
            "--patch",
            "-M",
            "-U3",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            head,
            "--",
        ],
        MAX_PATCH_BYTES,
    )?;
    let patch = String::from_utf8_lossy(&patch);
    let mut chunks = split_files(&patch).into_iter().peekable();
    for file in &mut files {
        // A file that became a link, say, is printed as two patches.
        let parts = if file.status == "type_changed" { 2 } else { 1 };
        for _ in 0..parts {
            let Some(chunk) = chunks.next() else {
                file.truncated = true;
                break;
            };
            let cut = !complete && chunks.peek().is_none();
            if cut || chunk.len() > MAX_FILE_BYTES {
                file.truncated = true;
                file.hunks.clear();
            } else {
                read_patch(chunk, file);
            }
        }
    }
    let all: Vec<&str> = ids
        .iter()
        .flat_map(|(a, b)| [a.as_str(), b.as_str()])
        .filter(|id| *id != ZERO_ID)
        .collect();
    let blobs = files::blobs(git, lfs, &all)?;
    for (file, (old, new)) in files.iter_mut().zip(&ids) {
        file.old_blob = blobs.get(old).cloned();
        file.new_blob = blobs.get(new).cloned();
    }
    Ok(files)
}

/// The files, and the blob each was and is.
#[allow(clippy::type_complexity)]
fn parse_raw(raw: &[u8]) -> Result<(Vec<FileDiff>, Vec<(String, String)>)> {
    let fields = super::git::split_nul(raw);
    let mut fields = fields.into_iter();
    let (mut out, mut ids) = (Vec::new(), Vec::new());
    while let Some(meta) = fields.next() {
        // `:<mode> <mode> <id> <id> <letter>`
        let id = |n| meta.split(' ').nth(n).unwrap_or_default().to_string();
        ids.push((id(2), id(3)));
        let letter = meta.rsplit(' ').next().and_then(|s| s.chars().next());
        let status = match letter {
            Some('A') => "added",
            Some('D') => "deleted",
            Some('R') => "renamed",
            Some('C') => "copied",
            Some('T') => "type_changed",
            _ => "modified",
        };
        let missing = || GitGitError::Http("git diff --raw printed no path".into());
        let old_path = fields.next().ok_or_else(missing)?;
        let new_path = if matches!(letter, Some('R' | 'C')) {
            fields.next().ok_or_else(missing)?
        } else {
            old_path.clone()
        };
        out.push(FileDiff {
            old_path,
            new_path,
            status,
            additions: 0,
            deletions: 0,
            binary: false,
            truncated: false,
            hunks: Vec::new(),
            old_blob: None,
            new_blob: None,
        });
    }
    Ok((out, ids))
}

/// Every line of content starts with a space, `+`, `-` or `\`, so a line
/// that starts with `diff --git ` can only be a header.
fn split_files(patch: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    let mut at = 0;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            starts.push(at);
        }
        at += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(i, s)| &patch[*s..starts.get(i + 1).copied().unwrap_or(patch.len())])
        .collect()
}

fn read_patch(chunk: &str, file: &mut FileDiff) {
    let (mut old, mut new) = (0, 0);
    let mut in_hunks = false;
    for line in chunk.split('\n') {
        if let Some((o, _, n, _)) = hunk_header(line) {
            in_hunks = true;
            (old, new) = (o, n);
            file.hunks.push(Hunk {
                header: line.trim_end_matches('\r').to_string(),
                lines: Vec::new(),
            });
            continue;
        }
        if !in_hunks {
            file.binary |= line.starts_with("Binary files ");
            continue;
        }
        let Some(kind) = line.chars().next() else {
            continue;
        };
        let (o, n) = match kind {
            '+' => (None, Some(new)),
            '-' => (Some(old), None),
            ' ' => (Some(old), Some(new)),
            _ => (None, None),
        };
        old += u32::from(o.is_some());
        new += u32::from(n.is_some());
        file.additions += u32::from(kind == '+');
        file.deletions += u32::from(kind == '-');
        if let Some(hunk) = file.hunks.last_mut() {
            hunk.lines.push(Line {
                kind,
                old: o,
                new: n,
                text: line[1..].to_string(),
            });
        }
    }
}

/// `(old start, old count, new start, new count)` of an `@@` line.
fn hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let (old, rest) = line.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let range = |s: &str| -> Option<(u32, u32)> {
        match s.split_once(',') {
            Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let ((a, b), (c, d)) = (range(old)?, range(new)?);
    Some((a, b, c, d))
}

/// How the lines of one file moved between two commits.
pub struct LineMap(Vec<(u32, u32, u32, u32)>);

impl LineMap {
    pub fn between(git: &Git, from: &str, to: &str, path: &str) -> Result<Self> {
        let out = git.run(&[
            "--literal-pathspecs",
            "diff",
            "-U0",
            "--no-renames",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            from,
            to,
            "--",
            path,
        ])?;
        let text = String::from_utf8_lossy(&out);
        Ok(Self(text.split('\n').filter_map(hunk_header).collect()))
    }

    /// The line's new number, or `None` if the line itself changed.
    pub fn follow(&self, line: u32) -> Option<u32> {
        let mut shift: i64 = 0;
        for &(start, count, _, added) in &self.0 {
            // With no old lines, `start` is the line **before** the insert.
            let first = if count == 0 { start + 1 } else { start };
            if line < first {
                break;
            }
            if line < first + count {
                return None;
            }
            shift += i64::from(added) - i64::from(count);
        }
        u32::try_from(i64::from(line) + shift).ok()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_followed_past_inserts_and_deletes() {
        // Two lines inserted after line 2, line 5 replaced, 8-9 deleted.
        let map = LineMap(vec![(2, 0, 3, 2), (5, 1, 7, 1), (8, 2, 9, 0)]);
        let got: Vec<_> = (1..=10).map(|l| map.follow(l)).collect();
        let want = [
            Some(1),
            Some(2),
            Some(5),
            Some(6),
            None,
            Some(8),
            Some(9),
            None,
            None,
            Some(10),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn content_that_looks_like_a_header_does_not_split_a_file() {
        let patch = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n-diff --git a/y b/y\n+one\n+@@ -1 +1 @@\n";
        let chunks = split_files(patch);
        assert_eq!(chunks.len(), 1);
        let mut file = parse_raw(b":100644 100644 a b M\0x\0").unwrap().0.remove(0);
        read_patch(chunks[0], &mut file);
        assert_eq!((file.additions, file.deletions), (2, 1));
        assert_eq!(file.hunks.len(), 1);
        assert_eq!(file.hunks[0].lines[2].new, Some(2));
    }
}
