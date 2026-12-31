//! What can be done with a merge request (ADR-0032 §2.3).
//!
//! Every operation opens the repository under its lock, brings the record
//! up to date with the branches, and only then looks at it. Nothing relies
//! on having been told about a push.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{GitGitError, Result};
use crate::identity::{now_unix_ms, Directory, IdentityStore, Principal, Role};
use crate::repo::conflict::{
    compose_resolved, conflict_set_from_blobs, ConflictSet, Disposition, RegionChoice,
};

use super::codeowners::CodeOwners;
use super::diff::{self, FileDiff, LineMap};
use super::git::{Git, Ident};
use super::mr::{
    split_draft, suggestions, Approval, MergeRequest, Merged, Note, Position, Side, State, Thread,
    Version,
};
use crate::lfs::LfsStore;

use super::push::{check_branch_name, Gate, RefUpdate, MR_REFS};
use super::rules::{invalid, refused, wildcard, MergeMethod, Settings};
use super::{ProjectStore, RepoLock};

const MAX_TITLE: usize = 255;
pub(super) const MAX_TEXT: usize = 1024 * 1024;
/// GitLab's limit for resolving a file in the browser.
const MAX_CONFLICT_BYTES: usize = 200 * 1024;

/// The stores and the bootstrap administrator's name.
#[derive(Clone)]
pub struct Projects {
    pub store: ProjectStore,
    pub identity: IdentityStore,
    pub root_name: String,
}

/// One repository, locked, as one caller sees it.
pub struct Project<'a> {
    svc: &'a Projects,
    repo: &'a str,
    who: &'a Principal,
    pub(super) git: Git,
    pub(super) settings: Settings,
    directory: Directory,
    pub(super) lfs: LfsStore,
    _lock: RepoLock,
}

// ─── What callers send ────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewMergeRequest {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub source_branch: String,
    pub target_branch: String,
    #[serde(default)]
    pub draft: bool,
    pub squash: Option<bool>,
    pub remove_source_branch: Option<bool>,
    #[serde(default)]
    pub reviewers: BTreeSet<String>,
    #[serde(default)]
    pub assignees: BTreeSet<String>,
}

/// Only what is present changes.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changes {
    pub title: Option<String>,
    pub description: Option<String>,
    pub target_branch: Option<String>,
    pub draft: Option<bool>,
    pub squash: Option<bool>,
    pub remove_source_branch: Option<bool>,
    pub reviewers: Option<BTreeSet<String>>,
    pub assignees: Option<BTreeSet<String>>,
    /// `opened` or `closed`.
    pub state: Option<State>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewThread {
    pub body: String,
    pub position: Option<NewPosition>,
    /// Without a position: a thread to resolve rather than a comment.
    #[serde(default)]
    pub resolvable: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPosition {
    pub path: String,
    pub side: Side,
    pub line: u32,
    /// The commit the caller was looking at.
    pub head_sha: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Comment,
    Approve,
    RequestChanges,
}

/// Several comments and a verdict, published together.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    #[serde(default)]
    pub body: String,
    pub verdict: Verdict,
    #[serde(default)]
    pub threads: Vec<NewThread>,
    /// Needed to approve: the commit that was reviewed.
    pub head_sha: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuggestionRef {
    pub thread: u64,
    pub note: u64,
    #[serde(default)]
    pub index: usize,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeOptions {
    /// Merge only if the source is still at this commit.
    pub head_sha: Option<String>,
    pub merge_message: Option<String>,
    pub squash_message: Option<String>,
    pub remove_source_branch: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
pub enum Choice {
    Ours,
    Theirs,
    Base,
    Both,
    Custom { text: String },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedFile {
    pub path: String,
    /// One per region, in order.
    pub regions: Option<Vec<Choice>>,
    /// Or the whole file.
    pub content: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolution {
    pub head_sha: String,
    pub target_sha: String,
    pub message: Option<String>,
    pub files: Vec<ResolvedFile>,
}

// ─── What they get back ───────────────────────────────────────────────────

/// One condition for merging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MergeCheck {
    pub name: &'static str,
    pub ok: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovalStatus {
    pub name: String,
    /// `rule` or `code_owner`.
    pub kind: &'static str,
    pub required: u32,
    pub eligible: BTreeSet<String>,
    pub approved_by: BTreeSet<String>,
    pub satisfied: bool,
    /// Nobody could satisfy it, so it does not block.
    pub auto_approved: bool,
}

#[derive(Debug, Serialize)]
pub struct Permissions {
    pub edit: bool,
    pub merge: bool,
    pub approve: bool,
    pub push_to_source: bool,
}

#[derive(Debug, Serialize)]
pub struct MrView {
    #[serde(flatten)]
    pub mr: MergeRequest,
    /// Not merged yet, and every check passes.
    pub mergeable: bool,
    pub checks: Vec<MergeCheck>,
    pub approval_rules: Vec<ApprovalStatus>,
    pub can: Permissions,
    pub source_exists: bool,
    pub commits: u64,
    /// Commits on the target that the source does not have.
    pub behind: u64,
    pub method: MergeMethod,
    pub will_squash: bool,
    pub merge_message: String,
    pub squash_message: String,
}

#[derive(Debug, Serialize)]
pub struct MrSummary {
    pub iid: u64,
    pub title: String,
    pub author: String,
    pub state: State,
    pub draft: bool,
    pub source_branch: String,
    pub target_branch: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub approvals: usize,
    pub unresolved: usize,
    pub reviewers: BTreeSet<String>,
}

#[derive(Debug, Serialize)]
pub struct CommitView {
    pub sha: String,
    pub author: String,
    pub at: i64,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct RegionView {
    pub ours: String,
    pub base: String,
    pub theirs: String,
    /// The declaration it is in.
    pub scope: String,
    /// Keeping both sides is possible.
    pub both: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ConflictFile {
    pub path: String,
    /// Why it cannot be resolved here, if it cannot.
    pub reason: Option<String>,
    /// The file with conflict markers.
    pub merged: String,
    pub regions: Vec<RegionView>,
}

#[derive(Debug, Serialize)]
pub struct Conflicts {
    pub head_sha: String,
    pub target_sha: String,
    pub files: Vec<ConflictFile>,
}

#[derive(Debug, Serialize)]
pub struct BranchView {
    pub name: String,
    pub sha: String,
    pub default: bool,
    pub protected: bool,
    pub can_push: bool,
}

// ─── Merging two commits without a work tree ──────────────────────────────

#[derive(Debug, Clone)]
struct Stage {
    mode: String,
    oid: String,
}

#[derive(Debug)]
struct TreeMerge {
    tree: String,
    clean: bool,
    /// Path to its base, ours and theirs.
    files: BTreeMap<String, [Option<Stage>; 3]>,
    /// Something other than overlapping text, such as a rename.
    structural: bool,
}

fn merge_trees(git: &Git, base: Option<&str>, ours: &str, theirs: &str) -> Result<TreeMerge> {
    let base = base.map(|b| format!("--merge-base={b}"));
    let mut args = vec!["merge-tree", "--write-tree", "-z", "--messages"];
    args.extend(base.as_deref());
    args.extend([ours, theirs]);
    let out = git.output(&args, &[])?;
    if !matches!(out.status, 0 | 1) {
        return Err(GitGitError::GitExit {
            cmd: "merge-tree".into(),
            status: out.status,
            stderr: out.stderr,
        });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut fields = text.split('\0');
    let mut merge = TreeMerge {
        tree: fields.next().unwrap_or_default().trim().to_string(),
        clean: out.status == 0,
        files: BTreeMap::new(),
        structural: false,
    };
    // `<mode> <oid> <stage>\t<path>` until an empty field.
    for entry in fields.by_ref().take_while(|f| !f.is_empty()) {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let meta: Vec<&str> = meta.split(' ').collect();
        let [mode, oid, stage] = meta[..] else {
            continue;
        };
        let slot = match stage {
            "1" => 0,
            "2" => 1,
            _ => 2,
        };
        merge.files.entry(path.to_string()).or_default()[slot] = Some(Stage {
            mode: mode.to_string(),
            oid: oid.to_string(),
        });
    }
    // Then the messages: how many paths, the paths, a type and a text.
    while let Some(count) = fields.next().and_then(|n| n.trim().parse::<usize>().ok()) {
        let kind = fields.by_ref().nth(count).unwrap_or_default();
        fields.next();
        merge.structural |= kind.starts_with("CONFLICT") && kind != "CONFLICT (contents)";
    }
    Ok(merge)
}

/// Git writes seven characters and a space; the merge here writes longer
/// ones, and both can come back from a client.
fn has_markers(text: &[u8]) -> bool {
    text.split(|b| *b == b'\n').any(|line| {
        b"<>".iter().any(|mark| {
            let run = line.iter().take_while(|b| *b == mark).count();
            run >= 7 && line.get(run) == Some(&b' ')
        })
    })
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

pub(super) fn check_text(what: &str, text: &str, max: usize, required: bool) -> Result<()> {
    if required && text.trim().is_empty() {
        return Err(invalid(&format!("{what} is empty")));
    }
    if text.len() > max {
        return Err(invalid(&format!("{what} is longer than {max} bytes")));
    }
    Ok(())
}

impl Projects {
    pub fn open<'a>(
        &'a self,
        who: &'a Principal,
        repo: &'a str,
        path: PathBuf,
    ) -> Result<Project<'a>> {
        let directory = super::directory_for(&self.identity, who)?;
        let lock = self.store.lock(repo)?;
        Ok(Project {
            svc: self,
            repo,
            who,
            git: Git::open(&path)?,
            settings: self.store.settings_locked(repo)?,
            directory,
            lfs: self.store.lfs(repo)?,
            _lock: lock,
        })
    }

    /// For writing files: until the second value is dropped, no stored
    /// large file is removed, as during a push.
    pub fn open_to_commit<'a>(
        &'a self,
        who: &'a Principal,
        repo: &'a str,
        path: PathBuf,
    ) -> Result<(Project<'a>, super::RepoLock)> {
        let pushing = self.store.pushing(repo)?;
        Ok((self.open(who, repo, path)?, pushing))
    }
}

impl Project<'_> {
    pub(super) fn gate(&self) -> Gate<'_> {
        Gate {
            git: &self.git,
            settings: &self.settings,
            directory: &self.directory,
            who: self.who,
            repo: self.repo,
            lfs: &self.lfs,
        }
    }

    pub(super) fn me(&self) -> &str {
        self.who.name()
    }

    fn my_role(&self) -> Option<Role> {
        self.directory.effective_role(self.who, self.repo)
    }

    /// What a named account may do now, whatever it could do once.
    fn role_of(&self, name: &str) -> Option<Role> {
        if name == self.svc.root_name {
            return Some(Role::Owner);
        }
        let user = self.directory.users.get(name).filter(|u| !u.disabled)?;
        let as_them = Principal::User {
            name: name.to_string(),
            admin: user.admin,
            scopes: BTreeSet::new(),
        };
        self.directory.effective_role(&as_them, self.repo)
    }

    fn need(&self, role: Role, what: &str) -> Result<()> {
        if self.my_role() >= Some(role) {
            return Ok(());
        }
        Err(refused(format!("{what} needs the {} role", role.as_str())))
    }

    fn may_edit(&self, mr: &MergeRequest) -> bool {
        mr.author == self.me() || self.my_role() >= Some(Role::Developer)
    }

    fn need_edit(&self, mr: &MergeRequest) -> Result<()> {
        if self.may_edit(mr) {
            return Ok(());
        }
        Err(refused(
            "this needs the developer role, or being the author".to_string(),
        ))
    }

    fn need_open(mr: &MergeRequest) -> Result<()> {
        if mr.state == State::Opened {
            return Ok(());
        }
        Err(GitGitError::Conflict(format!(
            "merge request !{} is not open",
            mr.iid
        )))
    }

    fn known_people(&self, names: &BTreeSet<String>) -> Result<()> {
        match names.iter().find(|n| self.role_of(n).is_none()) {
            Some(n) => Err(GitGitError::NotFound(format!("member `{n}`"))),
            None => Ok(()),
        }
    }

    fn save(&self, mr: &MergeRequest) -> Result<()> {
        self.svc.store.save_merge_request(self.repo, mr)
    }

    // ─── Keeping up with the branches ─────────────────────────────────

    /// Read a merge request and bring it up to date.
    fn load(&self, iid: u64) -> Result<MergeRequest> {
        let mut mr = self.svc.store.merge_request(self.repo, iid)?;
        if self.sync(&mut mr)? {
            self.save(&mr)?;
        }
        Ok(mr)
    }

    /// Whether anything changed.
    fn sync(&self, mr: &mut MergeRequest) -> Result<bool> {
        if mr.state != State::Opened {
            return Ok(false);
        }
        let Some(target) = self.git.branch(&mr.target_branch)? else {
            return Ok(false);
        };
        let head = self
            .git
            .branch(&mr.source_branch)?
            .unwrap_or_else(|| mr.head_sha.clone());
        let interrupted = mr.merging.take();
        let recovered = interrupted.is_some();
        if let Some(merging) = interrupted {
            if self.git.is_ancestor(&merging.sha, &target)? {
                let by = merging.by.clone().unwrap_or_default();
                self.mark_merged(mr, merging);
                mr.event(&by, "merged", "");
                return Ok(true);
            }
        }
        if head == mr.head_sha && target == mr.target_sha && !mr.versions.is_empty() {
            return Ok(recovered);
        }
        // The commits reached the target some other way. They must be new
        // there: a branch without commits of its own is always contained.
        if target != mr.target_sha
            && self.git.is_ancestor(&head, &target)?
            && !self.git.is_ancestor(&head, &mr.target_sha).unwrap_or(true)
        {
            let merged = Merged {
                by: None,
                at: now_unix_ms(),
                sha: target.clone(),
            };
            mr.head_sha = head;
            self.mark_merged(mr, merged);
            mr.event("", "merged_by_push", "");
            return Ok(true);
        }
        self.describe(mr, head, target)?;
        Ok(true)
    }

    /// Make the record describe these two commits.
    fn describe(&self, mr: &mut MergeRequest, head: String, target: String) -> Result<()> {
        let first = mr.versions.is_empty();
        let (old_head, old_base) = (mr.head_sha.clone(), mr.base_sha.clone());
        let base = self.git.merge_base(&target, &head)?.unwrap_or_default();
        let patch_id = self.patch_id(&base, &head)?;
        if !first && head != old_head {
            mr.event("", "pushed", head.clone());
        }
        if first || head != old_head || base != old_base {
            mr.versions.push(Version {
                base: base.clone(),
                head: head.clone(),
                at: now_unix_ms(),
            });
            // Keeps the commits when the source branch is deleted.
            let name = format!("{MR_REFS}{}/head", mr.iid);
            let old = crate::git::refs::Refs::open(self.git.dir()).resolve(&name)?;
            self.git.update_ref(&name, Some(&head), old.as_deref())?;
        }
        let changed = patch_id != mr.patch_id;
        if !first
            && changed
            && self.settings.merge_requests.reset_approvals_on_push
            && !mr.approvals.is_empty()
        {
            mr.approvals.clear();
            mr.event("", "approvals_reset", "");
        }
        if !first {
            self.move_threads(mr, (&old_base, &old_head), (&base, &head))?;
        }
        mr.head_sha = head;
        mr.target_sha = target;
        mr.base_sha = base;
        mr.patch_id = patch_id;
        Ok(())
    }

    fn mark_merged(&self, mr: &mut MergeRequest, merged: Merged) {
        mr.state = State::Merged;
        mr.target_sha = merged.sha.clone();
        mr.merging = None;
        mr.merged = Some(merged);
    }

    fn patch_id(&self, base: &str, head: &str) -> Result<String> {
        if base.is_empty() {
            return Ok(head.to_string());
        }
        let patch = self.git.run(&[
            "diff",
            "--full-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            base,
            head,
            "--",
        ])?;
        let out = self.git.run_in(&["patch-id", "--stable"], &patch)?;
        let id = String::from_utf8_lossy(&out);
        let id = id.split_whitespace().next().unwrap_or_default();
        // A binary file contributes its name but not its content, so its
        // full ids are added: a changed picture is a changed patch.
        let binary: Vec<&str> = std::str::from_utf8(&patch)
            .unwrap_or_default()
            .lines()
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| w[0].starts_with("index ") && w[1].starts_with("Binary files "))
            .map(|w| w[0])
            .collect();
        if binary.is_empty() {
            return Ok(id.to_string());
        }
        Ok(format!("{id} {}", binary.join(" ")))
    }

    fn move_threads(
        &self,
        mr: &mut MergeRequest,
        (old_base, old_head): (&str, &str),
        (base, head): (&str, &str),
    ) -> Result<()> {
        let mut maps: BTreeMap<(String, bool), LineMap> = BTreeMap::new();
        for thread in &mut mr.threads {
            let Some(p) = thread.position.as_mut().filter(|p| !p.outdated) else {
                continue;
            };
            let on_new = p.side == Side::New;
            let (from, to) = if on_new {
                (old_head, head)
            } else {
                (old_base, base)
            };
            if from == to {
                continue;
            }
            if from.is_empty() || to.is_empty() {
                p.outdated = true;
                continue;
            }
            let key = (p.path.clone(), on_new);
            if !maps.contains_key(&key) {
                let map = LineMap::between(&self.git, from, to, &p.path)?;
                maps.insert(key.clone(), map);
            }
            match maps.get(&key).and_then(|m| m.follow(p.line)) {
                Some(line) => p.line = line,
                None => p.outdated = true,
            }
        }
        Ok(())
    }

    // ─── Reading ──────────────────────────────────────────────────────

    pub fn list(&self, state: Option<State>) -> Result<Vec<MrSummary>> {
        let mut out = Vec::new();
        for mut mr in self.svc.store.merge_requests(self.repo)? {
            if self.sync(&mut mr)? {
                self.save(&mr)?;
            }
            if state.is_some_and(|s| s != mr.state) {
                continue;
            }
            out.push(MrSummary {
                iid: mr.iid,
                approvals: mr.approvals.len(),
                unresolved: mr.unresolved(),
                title: mr.title,
                author: mr.author,
                state: mr.state,
                draft: mr.draft,
                source_branch: mr.source_branch,
                target_branch: mr.target_branch,
                created_at: mr.created_at,
                updated_at: mr.updated_at,
                reviewers: mr.reviewers,
            });
        }
        Ok(out)
    }

    pub fn view(&self, iid: u64) -> Result<MrView> {
        let mr = self.load(iid)?;
        self.view_of(mr)
    }

    fn view_of(&self, mr: MergeRequest) -> Result<MrView> {
        let source = self.git.branch(&mr.source_branch)?;
        let range = |a: &str, b: &str| self.git.count(&format!("{a}..{b}"));
        let (commits, behind) = if mr.state == State::Merged && !mr.base_sha.is_empty() {
            (range(&mr.base_sha, &mr.head_sha)?, 0)
        } else {
            (
                range(&mr.target_sha, &mr.head_sha)?,
                range(&mr.head_sha, &mr.target_sha)?,
            )
        };
        let approval_rules = self.approval_status(&mr)?;
        let checks = if mr.state == State::Opened {
            self.checks(&mr, source.is_some(), commits, behind, &approval_rules)?
        } else {
            Vec::new()
        };
        let rule = self.settings.branch(&mr.target_branch);
        let can = Permissions {
            edit: self.may_edit(&mr),
            merge: rule.may_merge(&self.directory, self.who, self.repo),
            approve: self.may_approve(&mr, &approval_rules)?,
            push_to_source: self.settings.branch(&mr.source_branch).may_push(
                &self.directory,
                self.who,
                self.repo,
            ),
        };
        let method = self.settings.merge_requests.method;
        let asked = self.settings.merge_requests.squash.resolve(mr.squash);
        Ok(MrView {
            mergeable: mr.state == State::Opened && checks.iter().all(|c| c.ok),
            checks,
            approval_rules,
            can,
            source_exists: source.is_some(),
            commits,
            behind,
            method,
            // One commit is already what squashing would make.
            will_squash: asked && commits > 1,
            merge_message: self.merge_message(&mr),
            squash_message: mr.title.clone(),
            mr,
        })
    }

    fn merge_message(&self, mr: &MergeRequest) -> String {
        format!(
            "Merge branch '{}' into '{}'\n\n{}\n\nSee merge request {}!{}",
            mr.source_branch, mr.target_branch, mr.title, self.repo, mr.iid
        )
    }

    fn checks(
        &self,
        mr: &MergeRequest,
        source_exists: bool,
        commits: u64,
        behind: u64,
        rules: &[ApprovalStatus],
    ) -> Result<Vec<MergeCheck>> {
        let settings = &self.settings.merge_requests;
        let mut out = Vec::new();
        let mut check = |name, ok, detail: String| {
            let detail = if ok { String::new() } else { detail };
            out.push(MergeCheck { name, ok, detail });
        };
        check("source_branch", source_exists, mr.source_branch.clone());
        check("has_commits", commits > 0, String::new());
        check("not_draft", !mr.draft, String::new());
        if settings.method != MergeMethod::Merge {
            check("up_to_date", behind == 0, behind.to_string());
        }
        if mr.base_sha.is_empty() {
            check("no_conflicts", false, "no common history".to_string());
        } else if commits > 0 && behind > 0 {
            let merge = merge_trees(&self.git, None, &mr.target_sha, &mr.head_sha)?;
            let paths: Vec<&str> = merge.files.keys().map(String::as_str).collect();
            check("no_conflicts", merge.clean, paths.join(", "));
        } else {
            check("no_conflicts", true, String::new());
        }
        if !mr.base_sha.is_empty() {
            let paths = self.git.changed_paths(&mr.base_sha, &mr.head_sha)?;
            match self.gate().check_unlocked(&paths) {
                Ok(()) => check("not_locked", true, String::new()),
                Err(GitGitError::Forbidden(why)) => check("not_locked", false, why),
                Err(e) => return Err(e),
            }
        }
        let waiting: Vec<&str> = rules
            .iter()
            .filter(|r| !r.satisfied)
            .map(|r| r.name.as_str())
            .collect();
        check("approved", waiting.is_empty(), waiting.join(", "));
        let asked: Vec<&str> = mr
            .changes_requested
            .iter()
            .filter(|n| self.role_of(n).is_some())
            .map(String::as_str)
            .collect();
        check("no_changes_requested", asked.is_empty(), asked.join(", "));
        if settings.require_resolved_threads {
            let open = mr.unresolved();
            check("threads_resolved", open == 0, open.to_string());
        }
        Ok(out)
    }

    pub fn commits(&self, iid: u64) -> Result<Vec<CommitView>> {
        let mr = self.load(iid)?;
        let from = if mr.state == State::Merged {
            &mr.base_sha
        } else {
            &mr.target_sha
        };
        let range = if from.is_empty() {
            mr.head_sha.clone()
        } else {
            format!("{from}..{}", mr.head_sha)
        };
        let raw = self.git.run(&[
            "log",
            "-z",
            "--no-show-signature",
            "--max-count=1000",
            "--format=%H%x1f%an%x1f%at%x1f%B",
            &range,
        ])?;
        Ok(super::git::split_nul(&raw)
            .iter()
            .filter_map(|r| {
                let mut f = r.splitn(4, '\x1f');
                Some(CommitView {
                    sha: f.next()?.trim().to_string(),
                    author: f.next()?.to_string(),
                    at: f.next()?.parse::<i64>().ok()? * 1000,
                    message: f.next()?.trim_end().to_string(),
                })
            })
            .collect())
    }

    /// The diff of the current version, or of an earlier one.
    pub fn diff(&self, iid: u64, version: Option<usize>) -> Result<Vec<FileDiff>> {
        let mr = self.load(iid)?;
        let (base, head) = match version {
            Some(n) => {
                let v = mr
                    .versions
                    .get(n)
                    .ok_or_else(|| GitGitError::NotFound(format!("version {n}")))?;
                (v.base.clone(), v.head.clone())
            }
            None => (mr.base_sha.clone(), mr.head_sha.clone()),
        };
        if base.is_empty() {
            return Err(GitGitError::Conflict(
                "the two branches have no common history".to_string(),
            ));
        }
        diff::between(&self.git, &self.lfs, &base, &head)
    }

    pub fn branches(&self) -> Result<Vec<BranchView>> {
        let default = self.git.default_branch()?;
        let refs = crate::git::refs::Refs::open(self.git.dir()).all_refs()?;
        Ok(refs
            .into_iter()
            .filter_map(|(name, sha)| {
                let name = name.strip_prefix("refs/heads/")?.to_string();
                let rule = self.settings.branch(&name);
                Some(BranchView {
                    default: default.as_deref() == Some(name.as_str()),
                    protected: rule.is_protected(),
                    can_push: rule.may_push(&self.directory, self.who, self.repo),
                    name,
                    sha,
                })
            })
            .collect())
    }

    /// Delete a branch from the web. Unlike a push, a maintainer may
    /// delete a protected one here, as in GitLab.
    pub fn delete_branch(&self, name: &str) -> Result<()> {
        check_branch_name(name)?;
        let sha = self
            .git
            .branch(name)?
            .ok_or_else(|| GitGitError::NotFound(format!("branch `{name}`")))?;
        if self.git.default_branch()?.as_deref() == Some(name) {
            return Err(refused(format!("`{name}` is the default branch")));
        }
        let role = if self.settings.branch(name).is_protected() {
            Role::Maintainer
        } else {
            Role::Developer
        };
        self.need(role, "deleting this branch")?;
        self.svc
            .identity
            .audit(self.me(), "repo.branch.delete", self.repo, name)?;
        self.git
            .update_ref(&format!("refs/heads/{name}"), None, Some(&sha))
    }

    // ─── Writing it ───────────────────────────────────────────────────

    pub fn create(&self, new: NewMergeRequest) -> Result<MrView> {
        self.need(Role::Developer, "opening a merge request")?;
        let (marked, title) = split_draft(&new.title);
        check_text("the title", title, MAX_TITLE, true)?;
        check_text("the description", &new.description, MAX_TEXT, false)?;
        self.known_people(&new.reviewers)?;
        self.known_people(&new.assignees)?;
        let head = self.existing_branch(&new.source_branch)?;
        let target = self.existing_branch(&new.target_branch)?;
        let existing = self.svc.store.merge_requests(self.repo)?;
        self.free_pair(&existing, 0, &new.source_branch, &new.target_branch)?;
        let now = now_unix_ms();
        let settings = &self.settings.merge_requests;
        let mut mr = MergeRequest {
            iid: existing.first().map_or(1, |mr| mr.iid + 1),
            title: title.to_string(),
            description: new.description,
            author: self.me().to_string(),
            source_branch: new.source_branch,
            target_branch: new.target_branch,
            state: State::Opened,
            draft: new.draft || marked,
            squash: new.squash,
            remove_source_branch: new
                .remove_source_branch
                .unwrap_or(settings.remove_source_branch),
            created_at: now,
            updated_at: now,
            head_sha: head,
            target_sha: target,
            base_sha: String::new(),
            patch_id: String::new(),
            reviewers: new.reviewers,
            assignees: new.assignees,
            approvals: Vec::new(),
            changes_requested: BTreeSet::new(),
            threads: Vec::new(),
            versions: Vec::new(),
            events: Vec::new(),
            merged: None,
            merging: None,
            last_id: 0,
        };
        mr.event(self.me(), "opened", "");
        self.sync(&mut mr)?;
        self.save(&mr)?;
        self.view_of(mr)
    }

    fn existing_branch(&self, name: &str) -> Result<String> {
        check_branch_name(name)?;
        self.git
            .branch(name)?
            .ok_or_else(|| GitGitError::NotFound(format!("branch `{name}`")))
    }

    fn free_pair(&self, all: &[MergeRequest], me: u64, source: &str, target: &str) -> Result<()> {
        if source == target {
            return Err(invalid("the source and target branch are the same"));
        }
        let same = |mr: &&MergeRequest| {
            mr.iid != me
                && mr.state == State::Opened
                && mr.source_branch == source
                && mr.target_branch == target
        };
        match all.iter().find(same) {
            Some(mr) => Err(GitGitError::Conflict(format!(
                "!{} is already open for these branches",
                mr.iid
            ))),
            None => Ok(()),
        }
    }

    pub fn update(&self, iid: u64, c: Changes) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.need_edit(&mr)?;
        if mr.state == State::Merged
            && (c.state.is_some() || c.target_branch.is_some() || c.draft.is_some())
        {
            return Err(GitGitError::Conflict("it is merged already".to_string()));
        }
        let me = self.me();
        let mut draft = c.draft;
        if let Some(title) = &c.title {
            let (marked, title) = split_draft(title);
            check_text("the title", title, MAX_TITLE, true)?;
            if marked {
                draft = Some(true);
            }
            if title != mr.title {
                mr.event(me, "retitled", mr.title.clone());
                mr.title = title.to_string();
            }
        }
        if let Some(text) = c.description {
            check_text("the description", &text, MAX_TEXT, false)?;
            mr.description = text;
        }
        if let Some(draft) = draft.filter(|d| *d != mr.draft) {
            mr.draft = draft;
            mr.event(me, if draft { "draft" } else { "ready" }, "");
        }
        if c.squash.is_some() {
            mr.squash = c.squash;
        }
        if let Some(remove) = c.remove_source_branch {
            mr.remove_source_branch = remove;
        }
        if let Some(people) = c.reviewers {
            self.known_people(&people)?;
            mr.reviewers = people;
        }
        if let Some(people) = c.assignees {
            self.known_people(&people)?;
            mr.assignees = people;
        }
        let reopening = c.state == Some(State::Opened) && mr.state == State::Closed;
        if let Some(target) = c.target_branch.filter(|t| *t != mr.target_branch) {
            self.existing_branch(&target)?;
            let all = self.svc.store.merge_requests(self.repo)?;
            self.free_pair(&all, iid, &mr.source_branch, &target)?;
            mr.event(me, "retargeted", format!("{} → {target}", mr.target_branch));
            mr.target_sha = self.existing_branch(&target)?;
            mr.target_branch = target;
            // Approved for one branch is not approved for another.
            mr.approvals.clear();
            self.rebuild(&mut mr)?;
        }
        match c.state {
            Some(State::Merged) => return Err(invalid("use the merge action")),
            Some(State::Closed) if mr.state == State::Opened => {
                mr.state = State::Closed;
                mr.event(me, "closed", "");
            }
            Some(State::Opened) if reopening => {
                self.existing_branch(&mr.source_branch)?;
                mr.target_sha = self.existing_branch(&mr.target_branch)?;
                let all = self.svc.store.merge_requests(self.repo)?;
                self.free_pair(&all, iid, &mr.source_branch, &mr.target_branch)?;
                mr.state = State::Opened;
                mr.event(me, "reopened", "");
                self.rebuild(&mut mr)?;
            }
            _ => {}
        }
        mr.updated_at = now_unix_ms();
        self.save(&mr)?;
        self.view_of(mr)
    }

    /// Describe the current branches after the target was replaced.
    /// `target_sha` is already the new one, so `sync` does not take the
    /// difference for a merge by push.
    fn rebuild(&self, mr: &mut MergeRequest) -> Result<()> {
        if mr.state != State::Opened {
            return Ok(());
        }
        let head = self
            .git
            .branch(&mr.source_branch)?
            .unwrap_or_else(|| mr.head_sha.clone());
        let target = mr.target_sha.clone();
        self.describe(mr, head, target)
    }

    // ─── Discussion ───────────────────────────────────────────────────

    fn new_thread(&self, mr: &mut MergeRequest, new: NewThread) -> Result<()> {
        check_text("the comment", &new.body, MAX_TEXT, true)?;
        let position = match new.position {
            None => None,
            Some(p) => {
                if p.head_sha != mr.head_sha {
                    return Err(GitGitError::Conflict(
                        "the source branch has new commits; reload the diff".to_string(),
                    ));
                }
                let commit = match p.side {
                    Side::New => &mr.head_sha,
                    Side::Old => &mr.base_sha,
                };
                let lines = self
                    .git
                    .file_at(commit, &p.path)?
                    .map_or(0, |c| c.split_inclusive(|b| *b == b'\n').count());
                if p.line == 0 || p.line as usize > lines {
                    return Err(invalid(&format!("{}:{} is not there", p.path, p.line)));
                }
                Some(Position {
                    path: p.path,
                    side: p.side,
                    line: p.line,
                    outdated: false,
                })
            }
        };
        let resolvable = new.resolvable || position.is_some();
        let id = mr.next_id();
        let note = self.new_note(mr, new.body);
        mr.threads.push(Thread {
            id,
            position,
            resolvable,
            resolved_by: None,
            notes: vec![note],
        });
        Ok(())
    }

    fn new_note(&self, mr: &mut MergeRequest, body: String) -> Note {
        let now = now_unix_ms();
        mr.updated_at = now;
        Note {
            id: mr.next_id(),
            author: self.me().to_string(),
            body,
            created_at: now,
            edited_at: None,
            applied: BTreeSet::new(),
        }
    }

    /// Commenting is allowed on a closed or merged request too.
    pub fn comment(&self, iid: u64, new: NewThread) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.new_thread(&mut mr, new)?;
        self.save(&mr)?;
        self.view_of(mr)
    }

    pub fn reply(&self, iid: u64, thread: u64, body: String) -> Result<MrView> {
        check_text("the comment", &body, MAX_TEXT, true)?;
        let mut mr = self.load(iid)?;
        let note = self.new_note(&mut mr, body);
        find_thread(&mut mr, thread)?.notes.push(note);
        self.save(&mr)?;
        self.view_of(mr)
    }

    pub fn edit_note(&self, iid: u64, thread: u64, note: u64, body: String) -> Result<MrView> {
        check_text("the comment", &body, MAX_TEXT, true)?;
        let mut mr = self.load(iid)?;
        let n = find_note(find_thread(&mut mr, thread)?, note)?;
        if n.author != self.me() {
            return Err(refused("only its author can edit a comment".to_string()));
        }
        if !n.applied.is_empty() {
            return Err(GitGitError::Conflict(
                "a suggestion in this comment was applied".to_string(),
            ));
        }
        n.body = body;
        n.edited_at = Some(now_unix_ms());
        self.save(&mr)?;
        self.view_of(mr)
    }

    pub fn delete_note(&self, iid: u64, thread: u64, note: u64) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        let t = find_thread(&mut mr, thread)?;
        let own = find_note(t, note)?.author == self.me();
        if !own {
            self.need(Role::Maintainer, "deleting someone else's comment")?;
        }
        t.notes.retain(|n| n.id != note);
        mr.threads.retain(|t| !t.notes.is_empty());
        self.save(&mr)?;
        self.view_of(mr)
    }

    pub fn resolve_thread(&self, iid: u64, thread: u64, resolved: bool) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.need_edit(&mr)?;
        let me = self.me().to_string();
        let t = find_thread(&mut mr, thread)?;
        if !t.resolvable {
            return Err(invalid("this comment is not a thread"));
        }
        t.resolved_by = resolved.then_some(me);
        self.save(&mr)?;
        self.view_of(mr)
    }

    // ─── Approval ─────────────────────────────────────────────────────

    /// Who put commits on the source branch: whoever pushed them, and
    /// anybody whose user name is on them.
    fn committers(&self, mr: &MergeRequest) -> Result<BTreeSet<String>> {
        let range = format!("{}..{}", mr.target_sha, mr.head_sha);
        let raw = self
            .git
            .run(&["log", "-z", "--format=%H%x1f%an%x1f%cn", &range])?;
        let mut shas = BTreeSet::new();
        let mut out = BTreeSet::new();
        for record in super::git::split_nul(&raw) {
            let mut f = record.split('\x1f');
            shas.insert(f.next().unwrap_or_default().trim().to_string());
            out.extend(f.map(str::to_lowercase));
        }
        let wanted = format!("refs/heads/{}", mr.source_branch);
        for entry in self.svc.identity.audit_entries(usize::MAX)? {
            if entry.target != self.repo || entry.action != "repo.push" {
                continue;
            }
            let pushed = entry.detail.split_whitespace().any(|word| {
                word.rsplit_once(':').is_some_and(|(name, range)| {
                    name == wanted
                        && range
                            .split_once("..")
                            .is_some_and(|(_, new)| shas.contains(new))
                })
            });
            if pushed {
                out.insert(entry.actor);
            }
        }
        Ok(out)
    }

    /// Accounts whose approval never counts here.
    fn barred(&self, mr: &MergeRequest) -> Result<BTreeSet<String>> {
        let settings = &self.settings.merge_requests;
        let mut out = BTreeSet::new();
        if settings.prevent_committer_approval {
            out = self.committers(mr)?;
        }
        if settings.prevent_author_approval {
            out.insert(mr.author.clone());
        }
        Ok(out)
    }

    fn may_approve(&self, mr: &MergeRequest, rules: &[ApprovalStatus]) -> Result<bool> {
        let me = self.me();
        let named = rules.iter().any(|r| r.eligible.contains(me));
        Ok(mr.state == State::Opened
            && (named || self.my_role() >= Some(Role::Developer))
            && !self.barred(mr)?.contains(me))
    }

    fn approval_status(&self, mr: &MergeRequest) -> Result<Vec<ApprovalStatus>> {
        let barred = self.barred(mr)?;
        let anyone = || {
            let mut all: BTreeSet<String> = self.directory.users.keys().cloned().collect();
            all.insert(self.svc.root_name.clone());
            all.retain(|n| self.role_of(n) >= Some(Role::Developer));
            all
        };
        let given: BTreeSet<&str> = mr.approvals.iter().map(|a| a.user.as_str()).collect();
        let status = |name: String, kind, required: u32, mut eligible: BTreeSet<String>| {
            eligible.retain(|n| !barred.contains(n));
            let approved_by: BTreeSet<String> = eligible
                .iter()
                .filter(|n| given.contains(n.as_str()))
                .cloned()
                .collect();
            let enough = approved_by.len() >= required as usize;
            let auto_approved = !enough && eligible.len() < required as usize;
            ApprovalStatus {
                name,
                kind,
                required,
                eligible,
                approved_by,
                satisfied: enough || auto_approved,
                auto_approved,
            }
        };
        let mut out = Vec::new();
        for rule in &self.settings.merge_requests.approval_rules {
            if !rule.branch.is_empty() && !wildcard(&rule.branch, &mr.target_branch) {
                continue;
            }
            let eligible = if rule.users.is_empty() && rule.teams.is_empty() {
                anyone()
            } else {
                let mut named = rule.users.clone();
                for team in &rule.teams {
                    named.extend(
                        self.directory
                            .teams
                            .get(team)
                            .into_iter()
                            .flatten()
                            .cloned(),
                    );
                }
                named.retain(|n| self.role_of(n) >= Some(Role::Reporter));
                named
            };
            out.push(status(rule.name.clone(), "rule", rule.required, eligible));
        }
        let owned = self.settings.branch(&mr.target_branch).needs_code_owner();
        if owned && !mr.base_sha.is_empty() && mr.state == State::Opened {
            let paths = self.git.changed_paths(&mr.base_sha, &mr.head_sha)?;
            let owners = CodeOwners::load(&self.git, &mr.target_sha)?;
            for o in owners.owning(&paths, &self.directory, self.repo) {
                let name = if o.section.is_empty() {
                    o.pattern
                } else {
                    format!("[{}] {}", o.section, o.pattern)
                };
                let required = if o.optional { 0 } else { o.required };
                out.push(status(name, "code_owner", required, o.users));
            }
        }
        Ok(out)
    }

    fn give_approval(&self, mr: &mut MergeRequest, seen: Option<&str>) -> Result<()> {
        Self::need_open(mr)?;
        if seen.is_some_and(|s| s != mr.head_sha) {
            return Err(GitGitError::Conflict(
                "the source branch has new commits; review them first".to_string(),
            ));
        }
        let rules = self.approval_status(mr)?;
        if !self.may_approve(mr, &rules)? {
            return Err(refused(format!(
                "`{}` may not approve this merge request",
                self.me()
            )));
        }
        let me = self.me().to_string();
        mr.changes_requested.remove(&me);
        if mr.approvals.iter().any(|a| a.user == me) {
            return Ok(());
        }
        mr.approvals.push(Approval {
            user: me.clone(),
            at: now_unix_ms(),
            sha: mr.head_sha.clone(),
        });
        mr.event(&me, "approved", "");
        Ok(())
    }

    pub fn approve(&self, iid: u64, head_sha: Option<&str>) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.give_approval(&mut mr, head_sha)?;
        self.save(&mr)?;
        self.view_of(mr)
    }

    pub fn unapprove(&self, iid: u64) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        Self::need_open(&mr)?;
        let me = self.me();
        let before = mr.approvals.len();
        mr.approvals.retain(|a| a.user != me);
        if mr.approvals.len() < before {
            mr.event(me, "unapproved", "");
        }
        self.save(&mr)?;
        self.view_of(mr)
    }

    /// All of it is published, or none of it.
    pub fn review(&self, iid: u64, review: Review) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        Self::need_open(&mr)?;
        if review.body.trim().is_empty()
            && review.threads.is_empty()
            && review.verdict == Verdict::Comment
        {
            return Err(invalid("the review is empty"));
        }
        for thread in review.threads {
            self.new_thread(&mut mr, thread)?;
        }
        if !review.body.trim().is_empty() {
            self.new_thread(
                &mut mr,
                NewThread {
                    body: review.body,
                    position: None,
                    resolvable: false,
                },
            )?;
        }
        let me = self.me();
        match review.verdict {
            Verdict::Comment => {}
            Verdict::Approve => self.give_approval(&mut mr, review.head_sha.as_deref())?,
            Verdict::RequestChanges => {
                self.need(Role::Developer, "requesting changes")?;
                if mr.author == me {
                    return Err(invalid("you cannot request changes from yourself"));
                }
                mr.approvals.retain(|a| a.user != me);
                if mr.changes_requested.insert(me.to_string()) {
                    mr.event(me, "changes_requested", "");
                }
            }
        }
        self.save(&mr)?;
        self.view_of(mr)
    }

    // ─── Commits on the source branch ─────────────────────────────────

    /// Move the source branch, under the same rules as a push.
    fn move_source(&self, mr: &mut MergeRequest, new: &str) -> Result<()> {
        self.move_branch(&mr.source_branch, Some(&mr.head_sha), new)?;
        self.sync(mr)?;
        Ok(())
    }

    /// Move a branch to a commit made here, or create it, under the same
    /// rules as a push.
    pub(super) fn move_branch(&self, branch: &str, old: Option<&str>, new: &str) -> Result<()> {
        let update = RefUpdate {
            name: format!("refs/heads/{branch}"),
            old: old.map(str::to_string),
            new: Some(new.to_string()),
        };
        let updates = [update];
        let gate = self.gate();
        gate.check_names(&updates)?;
        gate.check_contents(&self.git, &updates)?;
        let [update] = updates;
        self.svc.identity.audit(
            self.me(),
            "repo.push",
            self.repo,
            &format!("web {}", update.describe()),
        )?;
        self.git.update_ref(&update.name, Some(new), old)
    }

    fn need_source(&self, mr: &MergeRequest) -> Result<()> {
        Self::need_open(mr)?;
        if self.git.branch(&mr.source_branch)?.is_none() {
            return Err(GitGitError::Conflict(format!(
                "the source branch `{}` no longer exists",
                mr.source_branch
            )));
        }
        Ok(())
    }

    pub fn apply_suggestions(
        &self,
        iid: u64,
        picks: &[SuggestionRef],
        message: Option<String>,
    ) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.need_source(&mr)?;
        if picks.is_empty() {
            return Err(invalid("no suggestion was named"));
        }
        let mut edits: BTreeMap<String, Vec<(u32, u32, String)>> = BTreeMap::new();
        let mut authors = BTreeSet::new();
        for pick in picks {
            let t = find_thread(&mut mr, pick.thread)?;
            let position = t.position.clone();
            let n = find_note(t, pick.note)?;
            let s = suggestions(&n.body)
                .into_iter()
                .nth(pick.index)
                .ok_or_else(|| GitGitError::NotFound("suggestion".to_string()))?;
            if n.applied.contains(&pick.index) {
                return Err(GitGitError::Conflict("it was applied already".to_string()));
            }
            let p = position
                .filter(|p| p.side == Side::New && !p.outdated)
                .ok_or_else(|| {
                    GitGitError::Conflict("the code under this suggestion has changed".to_string())
                })?;
            authors.insert(n.author.clone());
            let first = p.line.saturating_sub(s.above).max(1);
            edits
                .entry(p.path)
                .or_default()
                .push((first, p.line + s.below, s.text));
        }
        let mut files = Vec::new();
        for (path, mut edits) in edits {
            edits.sort();
            if edits.windows(2).any(|w| w[1].0 <= w[0].1) {
                return Err(GitGitError::Conflict(format!(
                    "two of these suggestions change the same lines of `{path}`"
                )));
            }
            files.push(self.edited(&mr.head_sha, path, &edits)?);
        }
        let mut message = message.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| {
            format!(
                "Apply {} suggestion(s) to {} file(s)",
                picks.len(),
                files.len()
            )
        });
        authors.remove(self.me());
        if !authors.is_empty() {
            message.push_str("\n\n");
            for a in &authors {
                let i = Ident::of_user(a);
                message.push_str(&format!("Co-authored-by: {} <{}>\n", i.name, i.email));
            }
        }
        let tree = self
            .git
            .tree_with(&format!("{}^{{tree}}", mr.head_sha), &files)?;
        let me = Ident::of_user(self.me());
        let head = mr.head_sha.clone();
        let commit = self.git.commit_tree(&tree, &[&head], &message, &me, &me)?;
        self.move_source(&mut mr, &commit)?;
        let resolver = self.me().to_string();
        for pick in picks {
            let t = find_thread(&mut mr, pick.thread)?;
            t.resolved_by = Some(resolver.clone());
            find_note(t, pick.note)?.applied.insert(pick.index);
        }
        self.save(&mr)?;
        self.view_of(mr)
    }

    /// `(mode, blob, path)` of a file with line ranges replaced. The
    /// ranges are sorted and do not overlap.
    fn edited(
        &self,
        commit: &str,
        path: String,
        edits: &[(u32, u32, String)],
    ) -> Result<(String, String, String)> {
        let gone = || GitGitError::Conflict(format!("`{path}` is no longer there"));
        let raw = self.git.file_at(commit, &path)?.ok_or_else(gone)?;
        let text = String::from_utf8(raw)
            .map_err(|_| GitGitError::Conflict(format!("`{path}` is not UTF-8 text")))?;
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let crlf = lines.first().is_some_and(|l| l.ends_with("\r\n"));
        let mut out = String::new();
        let mut at = 0usize;
        for (first, last, new) in edits {
            let (first, last) = (*first as usize - 1, *last as usize);
            if last > lines.len() {
                return Err(invalid(&format!("the suggestion reaches past `{path}`")));
            }
            out.extend(lines[at..first].iter().copied());
            let mut new = new.clone();
            if crlf {
                new = new.replace('\n', "\r\n");
            }
            // Keep a file that had no final newline that way.
            if last == lines.len() && !text.ends_with('\n') {
                let trimmed = new.trim_end_matches(['\n', '\r']).len();
                new.truncate(trimmed);
            }
            out.push_str(&new);
            at = last;
        }
        out.extend(lines[at..].iter().copied());
        let mode = self.mode_of(commit, &path)?.ok_or_else(gone)?;
        Ok((mode, self.git.write_blob(out.as_bytes())?, path))
    }

    fn mode_of(&self, commit: &str, path: &str) -> Result<Option<String>> {
        let raw = self
            .git
            .run(&["--literal-pathspecs", "ls-tree", "-z", commit, "--", path])?;
        let entry = String::from_utf8_lossy(&raw);
        Ok(entry
            .split_once(' ')
            .map(|(mode, _)| mode.to_string())
            .filter(|m| !m.is_empty()))
    }

    /// Replay the source commits on top of the target.
    pub fn rebase(&self, iid: u64) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.need_source(&mr)?;
        let range = format!("{}..{}", mr.target_sha, mr.head_sha);
        let commits = self.git.text(&[
            "rev-list",
            "--reverse",
            "--topo-order",
            "--no-merges",
            &range,
        ])?;
        let me = Ident::of_user(self.me());
        let mut onto = mr.target_sha.clone();
        for commit in commits.lines() {
            let info = self.git.text(&[
                "log",
                "-1",
                "--no-show-signature",
                "--date=raw",
                "--format=%P%x1f%an%x1f%ae%x1f%ad%x1f%B",
                commit,
            ])?;
            let f: Vec<&str> = info.splitn(5, '\x1f').collect();
            let [parent, name, email, date, message] = f[..] else {
                return Err(GitGitError::Http(
                    "git log printed an unknown format".into(),
                ));
            };
            if parent.is_empty() {
                return Err(GitGitError::Conflict(
                    "the branches have no common history to rebase on".to_string(),
                ));
            }
            let merge = merge_trees(&self.git, Some(parent), &onto, commit)?;
            if !merge.clean {
                let paths: Vec<&str> = merge.files.keys().map(String::as_str).collect();
                return Err(GitGitError::Conflict(format!(
                    "commit {} conflicts in {}; rebase on your own machine",
                    &commit[..10],
                    paths.join(", ")
                )));
            }
            // Already on the target in another commit.
            if merge.tree == self.git.text(&["rev-parse", &format!("{onto}^{{tree}}")])? {
                continue;
            }
            let author = Ident {
                name: name.to_string(),
                email: email.to_string(),
                date: Some(format!("@{date}")),
            };
            onto = self
                .git
                .commit_tree(&merge.tree, &[&onto], message, &author, &me)?;
        }
        if onto == mr.head_sha {
            return self.view_of(mr);
        }
        self.move_source(&mut mr, &onto)?;
        self.save(&mr)?;
        self.view_of(mr)
    }

    // ─── Conflicts ────────────────────────────────────────────────────

    /// Merging the target **into** the source, so "ours" is the source.
    fn conflict_merge(&self, mr: &MergeRequest) -> Result<TreeMerge> {
        merge_trees(&self.git, None, &mr.head_sha, &mr.target_sha)
    }

    /// The three versions as text regions, or why that is not possible.
    fn conflict_file(
        &self,
        path: &str,
        [base, ours, theirs]: &[Option<Stage>; 3],
    ) -> Result<std::result::Result<(ConflictSet, String), &'static str>> {
        let (Some(ours), Some(theirs)) = (ours, theirs) else {
            return Ok(Err("it was deleted or renamed on one side"));
        };
        let regular = |s: &Stage| s.mode == "100644" || s.mode == "100755";
        if !regular(ours) || !regular(theirs) {
            return Ok(Err("it is not a regular file"));
        }
        if ours.mode != theirs.mode {
            return Ok(Err("its permissions differ"));
        }
        let read = |s: &Stage| self.git.run(&["cat-file", "blob", &s.oid]);
        let (o, t) = (read(ours)?, read(theirs)?);
        let (b, b_oid) = match base {
            Some(s) => (read(s)?, s.oid.as_str()),
            // Added on both sides.
            None => (Vec::new(), ""),
        };
        if [&o, &b, &t].iter().any(|c| has_markers(c)) {
            return Ok(Err("it already contains conflict markers"));
        }
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|e| GitGitError::Http(format!("no runtime: {e}")))?;
        let set = runtime.block_on(conflict_set_from_blobs(path, b_oid, &o, &b, &t))?;
        if set.disposition != Disposition::Arbitrated {
            return Ok(Err("it is binary or not UTF-8 text"));
        }
        if set.merged.len() > MAX_CONFLICT_BYTES {
            return Ok(Err("it is larger than 200 KB"));
        }
        Ok(Ok((set, ours.mode.clone())))
    }

    pub fn conflicts(&self, iid: u64) -> Result<Conflicts> {
        let mr = self.load(iid)?;
        Self::need_open(&mr)?;
        let merge = self.conflict_merge(&mr)?;
        let mut files = Vec::new();
        for (path, stages) in &merge.files {
            let mut file = ConflictFile {
                path: path.clone(),
                reason: None,
                merged: String::new(),
                regions: Vec::new(),
            };
            if merge.structural {
                file.reason = Some("a file was renamed, moved or deleted on one side".into());
            } else {
                match self.conflict_file(path, stages)? {
                    Err(why) => file.reason = Some(why.to_string()),
                    Ok((set, _)) => {
                        file.regions = set
                            .regions
                            .iter()
                            .map(|r| RegionView {
                                ours: r.ours.clone(),
                                base: r.base.clone(),
                                theirs: r.theirs.clone(),
                                scope: r.scope.label.clone(),
                                both: r.both.clone(),
                            })
                            .collect();
                        file.merged = set.merged;
                    }
                }
            }
            files.push(file);
        }
        Ok(Conflicts {
            head_sha: mr.head_sha,
            target_sha: mr.target_sha,
            files,
        })
    }

    pub fn resolve_conflicts(&self, iid: u64, r: Resolution) -> Result<MrView> {
        let mut mr = self.load(iid)?;
        self.need_source(&mr)?;
        if r.head_sha != mr.head_sha || r.target_sha != mr.target_sha {
            return Err(GitGitError::Conflict(
                "one of the branches moved; reload the conflicts".to_string(),
            ));
        }
        let merge = self.conflict_merge(&mr)?;
        if merge.clean {
            return Err(GitGitError::Conflict("there is no conflict".to_string()));
        }
        if merge.structural {
            return Err(GitGitError::Conflict(
                "these conflicts have to be resolved on your own machine".to_string(),
            ));
        }
        let mut answers: BTreeMap<&str, &ResolvedFile> = BTreeMap::new();
        for f in &r.files {
            if !merge.files.contains_key(&f.path) || answers.insert(&f.path, f).is_some() {
                return Err(invalid(&format!("`{}` is not one conflict", f.path)));
            }
        }
        let mut files = Vec::new();
        for (path, stages) in &merge.files {
            let answer = answers
                .get(path.as_str())
                .ok_or_else(|| invalid(&format!("`{path}` is not resolved")))?;
            let (set, mode) = self
                .conflict_file(path, stages)?
                .map_err(|why| GitGitError::Conflict(format!("`{path}`: {why}")))?;
            let text = match (&answer.regions, &answer.content) {
                (Some(choices), None) => compose(&set, path, choices)?,
                (None, Some(text)) => text.clone(),
                _ => {
                    return Err(invalid(&format!(
                        "`{path}` needs either `regions` or `content`"
                    )))
                }
            };
            if has_markers(text.as_bytes()) {
                return Err(invalid(&format!("`{path}` still has conflict markers")));
            }
            files.push((mode, self.git.write_blob(text.as_bytes())?, path.clone()));
        }
        let tree = self.git.tree_with(&merge.tree, &files)?;
        let message = r
            .message
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "Merge branch '{}' into '{}'",
                    mr.target_branch, mr.source_branch
                )
            });
        let me = Ident::of_user(self.me());
        let parents = [mr.head_sha.as_str(), mr.target_sha.as_str()];
        let commit = self.git.commit_tree(&tree, &parents, &message, &me, &me)?;
        self.move_source(&mut mr, &commit)?;
        self.save(&mr)?;
        self.view_of(mr)
    }

    // ─── Merging ──────────────────────────────────────────────────────

    pub fn merge(&self, iid: u64, options: MergeOptions) -> Result<MrView> {
        let mr = self.load(iid)?;
        Self::need_open(&mr)?;
        if options.head_sha.as_ref().is_some_and(|s| *s != mr.head_sha) {
            return Err(GitGitError::Conflict(
                "the source branch has new commits; review them first".to_string(),
            ));
        }
        let view = self.view_of(mr)?;
        if !view.can.merge {
            return Err(refused(format!(
                "`{}` may not merge into `{}`",
                self.me(),
                view.mr.target_branch
            )));
        }
        let failing: Vec<String> = view
            .checks
            .iter()
            .filter(|c| !c.ok)
            .map(|c| {
                if c.detail.is_empty() {
                    c.name.to_string()
                } else {
                    format!("{} ({})", c.name, c.detail)
                }
            })
            .collect();
        if !failing.is_empty() {
            return Err(GitGitError::Conflict(format!(
                "it cannot be merged yet: {}",
                failing.join("; ")
            )));
        }
        let text = |given: Option<String>, default: &str| {
            given
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| default.to_string())
        };
        let merge_message = text(options.merge_message, &view.merge_message);
        let squash_message = text(options.squash_message, &view.squash_message);
        let mut mr = view.mr;
        let me = Ident::of_user(self.me());
        let rules = &self.settings.push_rules;
        let mut head = mr.head_sha.clone();
        if view.will_squash {
            rules.check_message(&squash_message)?;
            // As the author's work, committed by whoever merges.
            let author = Ident::of_user(&mr.author);
            let tree = format!("{head}^{{tree}}");
            head = self
                .git
                .commit_tree(&tree, &[&mr.base_sha], &squash_message, &author, &me)?;
        }
        if view.method != MergeMethod::FastForward {
            rules.check_message(&merge_message)?;
            let merge = merge_trees(&self.git, None, &mr.target_sha, &head)?;
            if !merge.clean {
                return Err(GitGitError::Conflict("the branches conflict".to_string()));
            }
            let parents = [mr.target_sha.as_str(), head.as_str()];
            head = self
                .git
                .commit_tree(&merge.tree, &parents, &merge_message, &me, &me)?;
        }
        let name = format!("refs/heads/{}", mr.target_branch);
        let old = mr.target_sha.clone();
        let done = Merged {
            by: Some(self.me().to_string()),
            at: now_unix_ms(),
            sha: head.clone(),
        };
        mr.merging = Some(done.clone());
        self.save(&mr)?;
        self.svc.identity.audit(
            self.me(),
            "mr.merge",
            self.repo,
            &format!("!{} {name}:{old}..{head}", mr.iid),
        )?;
        if let Err(e) = self.git.update_ref(&name, Some(&head), Some(&old)) {
            mr.merging = None;
            self.save(&mr)?;
            return Err(e);
        }
        self.mark_merged(&mut mr, done);
        mr.event(self.me(), "merged", first_line(&merge_message).to_string());
        self.save(&mr)?;
        if options
            .remove_source_branch
            .unwrap_or(mr.remove_source_branch)
        {
            // The merge is done; a branch that stays is not a failure.
            if let Err(e) = self.remove_source(&mr) {
                tracing::warn!(error = %e, branch = %mr.source_branch, "source branch kept");
            }
        }
        self.view_of(mr)
    }

    fn remove_source(&self, mr: &MergeRequest) -> Result<()> {
        let branch = &mr.source_branch;
        let default = self.git.default_branch()?;
        let used = self.svc.store.merge_requests(self.repo)?.iter().any(|o| {
            o.state == State::Opened && (o.source_branch == *branch || o.target_branch == *branch)
        });
        if used || default.as_ref() == Some(branch) || self.settings.branch(branch).is_protected() {
            return Ok(());
        }
        // Only what was merged: a newer commit stays.
        self.git
            .update_ref(&format!("refs/heads/{branch}"), None, Some(&mr.head_sha))
    }
}

fn compose(set: &ConflictSet, path: &str, choices: &[Choice]) -> Result<String> {
    if choices.len() != set.regions.len() {
        return Err(invalid(&format!(
            "`{path}` has {} conflicts, and {} were answered",
            set.regions.len(),
            choices.len()
        )));
    }
    let mut map = BTreeMap::new();
    for (i, choice) in choices.iter().enumerate() {
        let choice = match choice {
            Choice::Ours => RegionChoice::Ours,
            Choice::Theirs => RegionChoice::Theirs,
            Choice::Base => RegionChoice::Base,
            Choice::Both if set.regions[i].both.is_none() => {
                return Err(invalid(&format!(
                    "conflict {} of `{path}` cannot keep both sides",
                    i + 1
                )))
            }
            Choice::Both => RegionChoice::Both,
            Choice::Custom { text } => RegionChoice::Custom(text.clone()),
        };
        map.insert(i, choice);
    }
    compose_resolved(set, &map)
}

fn find_thread(mr: &mut MergeRequest, id: u64) -> Result<&mut Thread> {
    mr.threads
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or_else(|| GitGitError::NotFound(format!("thread {id}")))
}

fn find_note(thread: &mut Thread, id: u64) -> Result<&mut Note> {
    thread
        .notes
        .iter_mut()
        .find(|n| n.id == id)
        .ok_or_else(|| GitGitError::NotFound(format!("comment {id}")))
}
