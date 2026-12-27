//! A merge request as it is stored.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::identity::now_unix_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Opened,
    Closed,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Old,
    New,
}

/// A line of the diff that a thread is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub path: String,
    pub side: Side,
    /// In the current diff, or the last one that had the line.
    pub line: u32,
    /// The line itself changed since.
    #[serde(default)]
    pub outdated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub created_at: i64,
    #[serde(default)]
    pub edited_at: Option<i64>,
    /// Which of the suggestions in `body` were applied, by position.
    #[serde(default)]
    pub applied: BTreeSet<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: u64,
    #[serde(default)]
    pub position: Option<Position>,
    /// A plain comment is not something to resolve.
    pub resolvable: bool,
    #[serde(default)]
    pub resolved_by: Option<String>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub user: String,
    pub at: i64,
    pub sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub at: i64,
    pub actor: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// One state of the source branch, so a reviewer can go back to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub base: String,
    pub head: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merged {
    /// `None` when the commits reached the target without a merge here.
    pub by: Option<String>,
    pub at: i64,
    /// Where the target branch ended up.
    pub sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeRequest {
    pub iid: u64,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub author: String,
    pub source_branch: String,
    pub target_branch: String,
    pub state: State,
    #[serde(default)]
    pub draft: bool,
    /// What the author asked for; the project's setting has the last word.
    #[serde(default)]
    pub squash: Option<bool>,
    #[serde(default)]
    pub remove_source_branch: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// The source and target commits this record describes.
    pub head_sha: String,
    pub target_sha: String,
    /// Their merge base; empty when the histories are unrelated.
    pub base_sha: String,
    /// Identifies the change itself, whatever it is based on.
    #[serde(default)]
    pub patch_id: String,
    #[serde(default)]
    pub reviewers: BTreeSet<String>,
    #[serde(default)]
    pub assignees: BTreeSet<String>,
    #[serde(default)]
    pub approvals: Vec<Approval>,
    #[serde(default)]
    pub changes_requested: BTreeSet<String>,
    #[serde(default)]
    pub threads: Vec<Thread>,
    #[serde(default)]
    pub versions: Vec<Version>,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub merged: Option<Merged>,
    /// Written before the target branch moves and cleared after, so a
    /// crash in between is not mistaken for a merge that never happened.
    #[serde(default)]
    pub merging: Option<Merged>,
    /// For threads and notes.
    #[serde(default)]
    pub last_id: u64,
}

impl MergeRequest {
    pub fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    pub fn event(&mut self, actor: &str, kind: &str, detail: impl Into<String>) {
        let at = now_unix_ms();
        self.updated_at = at;
        self.events.push(Event {
            at,
            actor: actor.to_string(),
            kind: kind.to_string(),
            detail: detail.into(),
        });
    }

    pub fn unresolved(&self) -> usize {
        self.threads
            .iter()
            .filter(|t| t.resolvable && t.resolved_by.is_none())
            .count()
    }
}

/// A ` ```suggestion:-1+2 ` block: replace the commented line, and so many
/// around it, with this text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub above: u32,
    pub below: u32,
    pub text: String,
}

/// Lines a suggestion may reach in each direction.
const MAX_REACH: u32 = 100;

pub fn suggestions(body: &str) -> Vec<Suggestion> {
    let mut out = Vec::new();
    let mut lines = body.lines();
    while let Some(line) = lines.next() {
        let ticks = line.bytes().take_while(|b| *b == b'`').count();
        let Some(info) = line[ticks..].trim_end().strip_prefix("suggestion") else {
            continue;
        };
        let Some((above, below)) = reach(info).filter(|_| ticks >= 3) else {
            continue;
        };
        let mut text = String::new();
        let mut closed = false;
        for line in lines.by_ref() {
            let end = line.trim_end();
            if end.len() >= ticks && end.bytes().all(|b| b == b'`') {
                closed = true;
                break;
            }
            text.push_str(line);
            text.push('\n');
        }
        if closed {
            out.push(Suggestion { above, below, text });
        }
    }
    out
}

fn reach(info: &str) -> Option<(u32, u32)> {
    if info.is_empty() {
        return Some((0, 0));
    }
    let (above, below) = info.strip_prefix(":-")?.split_once('+')?;
    let (above, below) = (above.parse().ok()?, below.parse().ok()?);
    (above <= MAX_REACH && below <= MAX_REACH).then_some((above, below))
}

/// GitLab marks a draft in the title; that spelling works here too.
pub fn split_draft(title: &str) -> (bool, &str) {
    let title = title.trim();
    match title.get(..6) {
        Some(head) if head.eq_ignore_ascii_case("draft:") => (true, title[6..].trim()),
        _ => (false, title),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_are_read_out_of_a_comment() {
        let body = "Try:\n```suggestion:-1+2\nlet x = 1;\n```\nor\n````suggestion\n```\n````\n```rust\nno\n```\n```suggestion:-101+0\nfar\n```\n```suggestion\nopen";
        assert_eq!(
            suggestions(body),
            [
                Suggestion {
                    above: 1,
                    below: 2,
                    text: "let x = 1;\n".into()
                },
                Suggestion {
                    above: 0,
                    below: 0,
                    text: "```\n".into()
                },
            ]
        );
    }

    #[test]
    fn a_draft_can_be_marked_in_the_title() {
        assert_eq!(split_draft("Draft: add x"), (true, "add x"));
        assert_eq!(split_draft("DRAFT:x"), (true, "x"));
        assert_eq!(split_draft("Drafting"), (false, "Drafting"));
        assert_eq!(split_draft("修复登录"), (false, "修复登录"));
    }
}
