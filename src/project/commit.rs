//! Commits made through the API: writing files, and bringing old versions
//! of them back (ADR-0035).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::error::{GitGitError, Result};
use crate::lfs::{check_path, inspect, Pointer, MAX_POINTER_BYTES};

use super::files::commit_of;
use super::git::{split_nul, Git, Ident, ZERO_ID};
use super::push::{check_branch_name, RefUpdate};
use super::service::{check_text, Project, MAX_TEXT};

/// Longer content has to be a large file: git would keep every version in
/// every clone.
const MAX_PLAIN_BYTES: u64 = 50 * 1024 * 1024;
const MAX_ACTIONS: usize = 10_000;
const ATTRIBUTES: &str = ".gitattributes";
const PLAIN: &str = "100644";
const EXECUTABLE: &str = "100755";

// ─── What callers send ────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCommit {
    pub branch: String,
    /// Where a **new** branch starts: a branch, a tag or a commit id.
    pub start: Option<String>,
    /// The commit the caller believes the branch is at.
    pub head: Option<String>,
    pub message: String,
    /// Patterns to keep with Git LFS from this commit on.
    #[serde(default)]
    pub lfs_track: Vec<String>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Create or replace.
    Put(NewFile),
    /// Only if there is no such file.
    Create(NewFile),
    /// Only if there is one.
    Update(NewFile),
    /// A file, or a directory with all it holds.
    Delete {
        path: String,
    },
    Move {
        from: String,
        to: String,
    },
}

/// A file with exactly one kind of content.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFile {
    pub path: String,
    pub text: Option<String>,
    pub base64: Option<String>,
    /// What an upload answered.
    pub upload: Option<Pointer>,
    /// Left as it is, if not given.
    pub executable: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    pub branch: String,
    pub head: Option<String>,
    /// The version to go back to: a commit id, a tag or a branch.
    pub commit: String,
    #[serde(default)]
    pub paths: Vec<RestorePath>,
    /// All files instead of `paths`.
    #[serde(default)]
    pub everything: bool,
    pub message: Option<String>,
    /// Only say what would change.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestorePath {
    /// A file or a directory.
    pub path: String,
    /// The name it had then, if that was another.
    pub from: Option<String>,
}

// ─── What they get back ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub path: String,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Committed {
    pub branch: String,
    /// Where the branch is now.
    pub commit: Option<String>,
    /// Where it was, or started.
    pub parent: Option<String>,
    /// `false` if there was nothing to change, or for a dry run.
    pub created: bool,
    pub changes: Vec<Change>,
}

// ─── The files of a commit being made ─────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// An object of the repository.
    Object(String),
    Bytes(Vec<u8>),
    Large(Pointer),
}

type Tree = BTreeMap<String, (String, Content)>;

fn invalid(message: impl Into<String>) -> GitGitError {
    GitGitError::InvalidRequest(message.into())
}

fn conflict(message: impl Into<String>) -> GitGitError {
    GitGitError::Conflict(message.into())
}

fn load(git: &Git, tree: &str) -> Result<Tree> {
    let raw = git.run(&["ls-tree", "-r", "-z", "--full-tree", tree])?;
    split_nul(&raw)
        .iter()
        .map(|line| {
            let broken = || GitGitError::Http("git ls-tree printed an unknown format".into());
            let (meta, path) = line.split_once('\t').ok_or_else(broken)?;
            let [mode, _, id] = meta.split(' ').collect::<Vec<_>>()[..] else {
                return Err(broken());
            };
            let content = Content::Object(id.to_string());
            Ok((path.to_string(), (mode.to_string(), content)))
        })
        .collect()
}

/// `path` itself, or what is below it.
fn found_at(tree: &Tree, path: &str) -> Vec<String> {
    if tree.contains_key(path) {
        return vec![path.to_string()];
    }
    let below = format!("{path}/");
    tree.range(below.clone()..)
        .take_while(|(p, _)| p.starts_with(&below))
        .map(|(p, _)| p.clone())
        .collect()
}

fn take(tree: &mut Tree, path: &str) -> Vec<(String, (String, Content))> {
    let found = found_at(tree, path);
    found
        .into_iter()
        .filter_map(|p| tree.remove_entry(&p))
        .collect()
}

fn place_file(tree: &mut Tree, path: &str, mode: String, content: Content) -> Result<()> {
    check_new_path(path)?;
    for (at, _) in path.match_indices('/') {
        if tree.contains_key(&path[..at]) {
            return Err(conflict(format!("`{}` is a file", &path[..at])));
        }
    }
    if !tree.contains_key(path) && !found_at(tree, path).is_empty() {
        return Err(conflict(format!("`{path}` is a directory")));
    }
    tree.insert(path.to_string(), (mode, content));
    Ok(())
}

fn check_new_path(path: &str) -> Result<()> {
    check_path(path)?;
    let not_ours = path.split('/').any(|p| p.eq_ignore_ascii_case(".git"));
    // What git prints for a name that is not UTF-8.
    if not_ours || path.contains(char::REPLACEMENT_CHARACTER) {
        return Err(invalid(format!("{path:?} cannot be written")));
    }
    Ok(())
}

fn changes(base: &Tree, now: &Tree) -> Vec<Change> {
    let paths: BTreeSet<&String> = base.keys().chain(now.keys()).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let status = match (base.get(path), now.get(path)) {
                (None, _) => Status::Added,
                (_, None) => Status::Deleted,
                (old, new) if old != new => Status::Modified,
                _ => return None,
            };
            let path = path.clone();
            Some(Change { path, status })
        })
        .collect()
}

/// The paths that git will know by the names read from it.
fn readable(tree: &Tree) -> Vec<String> {
    let odd = |p: &&String| !p.contains(char::REPLACEMENT_CHARACTER);
    tree.keys().filter(odd).cloned().collect()
}

fn is_regular(mode: &str) -> bool {
    matches!(mode, PLAIN | EXECUTABLE)
}

impl NewFile {
    fn content(&mut self) -> Result<Content> {
        match (self.text.take(), self.base64.take(), self.upload.take()) {
            (Some(text), None, None) => Ok(Content::Bytes(text.into_bytes())),
            (None, Some(raw), None) => base64::engine::general_purpose::STANDARD
                .decode(raw)
                .map(Content::Bytes)
                .map_err(|e| invalid(format!("`{}`: {e}", self.path))),
            (None, None, Some(pointer)) => Ok(Content::Large(pointer)),
            _ => Err(invalid(format!(
                "`{}` needs one of `text`, `base64` and `upload`",
                self.path
            ))),
        }
    }
}

fn apply(tree: &mut Tree, action: Action) -> Result<()> {
    let missing = |path: &str| GitGitError::NotFound(format!("`{path}`"));
    match action {
        Action::Put(file) => put(tree, file),
        Action::Create(file) if tree.contains_key(&file.path) => {
            Err(conflict(format!("`{}` exists already", file.path)))
        }
        Action::Create(file) => put(tree, file),
        Action::Update(file) if !tree.contains_key(&file.path) => Err(missing(&file.path)),
        Action::Update(file) => put(tree, file),
        Action::Delete { path } => match take(tree, &path).is_empty() {
            true => Err(missing(&path)),
            false => Ok(()),
        },
        Action::Move { from, to } => {
            check_path(&to)?;
            let moved = take(tree, &from);
            if moved.is_empty() {
                return Err(missing(&from));
            }
            if !found_at(tree, &to).is_empty() {
                return Err(conflict(format!("`{to}` exists already")));
            }
            for (path, (mode, content)) in moved {
                place_file(tree, &(to.clone() + &path[from.len()..]), mode, content)?;
            }
            Ok(())
        }
    }
}

fn put(tree: &mut Tree, mut file: NewFile) -> Result<()> {
    let content = file.content()?;
    let before = tree.get(&file.path).map(|(mode, _)| mode.as_str());
    let mode = match (file.executable, before) {
        (Some(true), _) => EXECUTABLE,
        (None, Some(EXECUTABLE)) => EXECUTABLE,
        _ => PLAIN,
    };
    place_file(tree, &file.path, mode.to_string(), content)
}

/// The line `git lfs track` writes for a pattern.
fn track_line(pattern: &str) -> Result<String> {
    let odd = |c: char| c.is_control() || matches!(c, '"' | '\\');
    if pattern.trim().is_empty() || pattern.starts_with(['!', '#', '[']) || pattern.contains(odd) {
        return Err(invalid(format!("{pattern:?} is not a pattern to track")));
    }
    let pattern = pattern.replace(' ', "[[:space:]]");
    Ok(format!("{pattern} filter=lfs diff=lfs merge=lfs -text"))
}

// ─── Doing it ─────────────────────────────────────────────────────────────

/// Where a commit goes.
struct Place {
    old: Option<String>,
    parent: Option<String>,
}

impl Project<'_> {
    pub fn commit_files(&self, new: NewCommit) -> Result<Committed> {
        check_text("the message", &new.message, MAX_TEXT, true)?;
        if new.actions.is_empty() && new.lfs_track.is_empty() {
            return Err(invalid("there is nothing to do"));
        }
        if new.actions.len() > MAX_ACTIONS {
            return Err(invalid(format!("at most {MAX_ACTIONS} actions at once")));
        }
        let place = self.place_for(&new.branch, new.start.as_deref(), new.head.as_deref())?;
        let base = self.tree_of(place.parent.as_deref())?;
        let mut now = base.clone();
        for action in new.actions {
            apply(&mut now, action)?;
        }
        self.track(&mut now, &new.lfs_track)?;
        // Files that are here already follow a new pattern too: a clone
        // would show them as modified for ever.
        let all = !new.lfs_track.is_empty();
        self.finish_commit(&new.branch, place, base, now, all, &new.message)
    }

    pub fn restore(&self, r: Restore) -> Result<Committed> {
        if r.everything != r.paths.is_empty() {
            return Err(invalid("give either `paths` or `everything`"));
        }
        if r.paths.len() > MAX_ACTIONS {
            return Err(invalid(format!("at most {MAX_ACTIONS} paths at once")));
        }
        let commit = commit_of(&self.git, &r.commit)?
            .filter(|_| !r.commit.is_empty())
            .ok_or_else(|| GitGitError::NotFound("the commit to restore".into()))?;
        let short = commit.get(..10).unwrap_or(&commit);
        let place = self.place_for(&r.branch, None, r.head.as_deref())?;
        let base = self.tree_of(place.parent.as_deref())?;
        let then = self.tree_of(Some(&commit))?;
        let mut now = base.clone();
        let mut what = "all files".to_string();
        if r.everything {
            now = then;
        } else {
            for (i, item) in r.paths.iter().enumerate() {
                let from = item.from.as_deref().unwrap_or(&item.path);
                check_path(from)?;
                let found = found_at(&then, from);
                if found.is_empty() {
                    let m = format!("`{from}` did not exist in {short}");
                    return Err(GitGitError::NotFound(m));
                }
                take(&mut now, &item.path);
                for path in found {
                    if let Some((mode, content)) = then.get(&path).cloned() {
                        let to = item.path.clone() + &path[from.len()..];
                        place_file(&mut now, &to, mode, content)?;
                    }
                }
                if i == 0 {
                    what = match r.paths.len() {
                        1 => format!("`{}`", item.path),
                        n => format!("{n} paths"),
                    };
                }
            }
        }
        if r.dry_run {
            return Ok(Committed {
                branch: r.branch,
                commit: None,
                parent: place.parent,
                created: false,
                changes: changes(&base, &now),
            });
        }
        let message = r
            .message
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| format!("Restore {what} to {short}"));
        check_text("the message", &message, MAX_TEXT, true)?;
        self.finish_commit(&r.branch, place, base, now, false, &message)
    }

    /// Find the branch, and refuse who may not write to it before anything
    /// is stored.
    fn place_for(&self, branch: &str, start: Option<&str>, head: Option<&str>) -> Result<Place> {
        check_branch_name(branch)?;
        let old = self.git.branch(branch)?;
        let parent = match (&old, start) {
            (Some(_), Some(_)) => {
                return Err(conflict(format!("the branch `{branch}` exists already")));
            }
            (Some(at), None) => Some(at.clone()),
            (None, Some(start)) => {
                let at = commit_of(&self.git, start)?;
                Some(at.ok_or_else(|| GitGitError::NotFound(format!("commit `{start}`")))?)
            }
            (None, None) => match self.git.default_branch()? {
                Some(d) if d == branch => None,
                Some(d) if self.git.branch(&d)?.is_none() => {
                    return Err(conflict(format!(
                        "the repository is empty; its first commit has to go to `{d}`"
                    )));
                }
                _ => {
                    return Err(GitGitError::NotFound(format!(
                        "branch `{branch}`; name a `start` to create it"
                    )));
                }
            },
        };
        if head.is_some_and(|h| parent.as_deref() != Some(h)) {
            return Err(conflict(format!(
                "`{branch}` moved in the meantime; reload and try again"
            )));
        }
        self.gate().check_names(&[RefUpdate {
            name: format!("refs/heads/{branch}"),
            old: old.clone(),
            // Only whether there is one matters here.
            new: Some(ZERO_ID.to_string()),
        }])?;
        Ok(Place { old, parent })
    }

    fn tree_of(&self, commit: Option<&str>) -> Result<Tree> {
        match commit {
            Some(c) => load(&self.git, c),
            None => Ok(Tree::new()),
        }
    }

    fn track(&self, now: &mut Tree, patterns: &[String]) -> Result<()> {
        if patterns.is_empty() {
            return Ok(());
        }
        if !self.settings.lfs.enabled {
            return Err(conflict("Git LFS is turned off for this repository"));
        }
        let mut text = match now.get(ATTRIBUTES) {
            Some((_, Content::Bytes(b))) => b.clone(),
            Some((_, Content::Object(id))) => self.git.run(&["cat-file", "blob", id])?,
            Some((_, Content::Large(_))) => {
                return Err(invalid(format!("`{ATTRIBUTES}` cannot be an upload")));
            }
            None => Vec::new(),
        };
        for pattern in patterns {
            let line = track_line(pattern)?;
            let there = |l: &[u8]| l.trim_ascii_end() == line.as_bytes();
            if text.split(|b| *b == b'\n').any(there) {
                continue;
            }
            if text.last().is_some_and(|b| *b != b'\n') {
                text.push(b'\n');
            }
            text.extend_from_slice(line.as_bytes());
            text.push(b'\n');
        }
        place_file(now, ATTRIBUTES, PLAIN.into(), Content::Bytes(text))
    }

    /// Store what is new and move the branch. With `all`, files that did
    /// not change are looked at as well.
    fn finish_commit(
        &self,
        branch: &str,
        place: Place,
        base: Tree,
        mut now: Tree,
        all: bool,
        message: &str,
    ) -> Result<Committed> {
        let parent = place.parent.as_deref();
        let tree = self.store(parent, &base, &mut now, all)?;
        let changes = changes(&base, &now);
        let created = parent.is_none() || !changes.is_empty();
        let commit = match (parent, created) {
            (Some(parent), false) => parent.to_string(),
            _ => {
                let me = Ident::of_user(self.me());
                let parents: Vec<&str> = parent.into_iter().collect();
                self.git.commit_tree(&tree, &parents, message, &me, &me)?
            }
        };
        if place.old.as_ref() != Some(&commit) {
            self.move_branch(branch, place.old.as_deref(), &commit)?;
        }
        Ok(Committed {
            branch: branch.to_string(),
            commit: Some(commit),
            parent: place.parent,
            created,
            changes,
        })
    }

    /// Turn every content into an object, and the whole into a tree.
    fn store(
        &self,
        parent: Option<&str>,
        base: &Tree,
        now: &mut Tree,
        all: bool,
    ) -> Result<String> {
        self.git.with_index(|git| {
            match parent {
                Some(p) => git.run(&["read-tree", p])?,
                None => git.run(&["read-tree", "--empty"])?,
            };
            // First what goes, so that a file can take a directory's name;
            // then the rules, which say how the rest is stored.
            let mut spec = String::new();
            for path in base.keys().filter(|p| !now.contains_key(*p)) {
                spec.push_str(&format!("0 {ZERO_ID}\t{path}\0"));
            }
            let touched: Vec<String> = now
                .iter()
                .filter(|(path, new)| base.get(*path) != Some(new))
                .map(|(path, _)| path.clone())
                .collect();
            let gone = base.keys().filter(|p| !now.contains_key(*p));
            let mut written = touched.iter().chain(gone);
            // What a name that is not UTF-8 was turned into when it was read.
            if let Some(p) = written.find(|p| p.contains(char::REPLACEMENT_CHARACTER)) {
                return Err(conflict(format!(
                    "the name `{p}` is not UTF-8; use git for it"
                )));
            }
            let is_rules = |p: &str| p.rsplit('/').next() == Some(ATTRIBUTES);
            // Other rules, by whatever way they came, are other rules for
            // the files that are here already.
            let gone = base.keys().filter(|p| !now.contains_key(*p));
            let all = all || touched.iter().chain(gone).any(|p| is_rules(p));
            let had_rule = match all {
                true => self.tracked(git, &readable(base))?,
                false => BTreeSet::new(),
            };
            for path in touched.iter().filter(|p| is_rules(p)) {
                if let Some((mode, content)) = now.get_mut(path) {
                    let id = self.object_for(path, content, false)?;
                    spec.push_str(&format!("{mode} {id}\t{path}\0"));
                    *content = Content::Object(id);
                }
            }
            update_index(git, &spec)?;

            let look_at: Vec<String> = match all {
                true => readable(now),
                false => touched,
            };
            let tracked = self.tracked(git, &look_at)?;
            let ids: Vec<&str> = look_at
                .iter()
                .filter_map(|p| match now.get(p) {
                    Some((mode, Content::Object(id))) if is_regular(mode) => Some(id.as_str()),
                    _ => None,
                })
                .collect();
            let known = inspect(&self.git, &ids)?;
            let mut spec = String::new();
            for path in &look_at {
                let Some(entry) = now.get_mut(path) else {
                    continue;
                };
                let untouched = base.get(path) == Some(&*entry);
                let (mode, content) = entry;
                if is_regular(mode) {
                    // git has to be able to read the rules themselves.
                    let large = tracked.contains(path) && !is_rules(path);
                    if let Content::Object(id) = content {
                        let info = known.get(id);
                        let pointer = info.and_then(|i| i.pointer.clone());
                        let size = info.map_or(0, |i| i.size);
                        // What this commit is not about stays as it is, even
                        // if its content is missing, unless a rule for it
                        // came or went.
                        let settled = match pointer {
                            Some(_) => large || !had_rule.contains(path),
                            None => !large,
                        };
                        if untouched && settled {
                            continue;
                        }
                        self.normalise(path, id, size, pointer, large)?;
                    } else {
                        let new = self.object_for(path, content, large)?;
                        *content = Content::Object(new);
                    }
                }
                if let (Content::Object(id), false) = (content, untouched && !is_regular(mode)) {
                    spec.push_str(&format!("{mode} {id}\t{path}\0"));
                }
            }
            update_index(git, &spec)?;
            git.text(&["write-tree"])
        })
    }

    /// Which of these paths the rules in the index keep with Git LFS.
    fn tracked(&self, git: &Git, paths: &[String]) -> Result<BTreeSet<String>> {
        if !self.settings.lfs.enabled || paths.is_empty() {
            return Ok(BTreeSet::new());
        }
        let list = paths.join("\0") + "\0";
        let raw = git.run_in(
            &["check-attr", "--cached", "-z", "--stdin", "filter"],
            list.as_bytes(),
        )?;
        // The path, the attribute, and its value.
        let mut fields = split_nul(&raw).into_iter();
        let mut out = BTreeSet::new();
        while let (Some(path), Some(_), Some(value)) = (fields.next(), fields.next(), fields.next())
        {
            if value == "lfs" {
                out.insert(path);
            }
        }
        Ok(out)
    }

    /// An object that is here already, stored the way its path asks for.
    fn normalise(
        &self,
        path: &str,
        id: &mut String,
        size: u64,
        pointer: Option<Pointer>,
        large: bool,
    ) -> Result<()> {
        if !self.settings.lfs.enabled {
            return Ok(());
        }
        match pointer {
            Some(p) => {
                if !self.lfs.has(&p)? {
                    return Err(conflict(format!(
                        "the content of the large file `{path}` is not on this server"
                    )));
                }
                if !large {
                    *id = self.object_for(path, &Content::Large(p), false)?;
                }
            }
            None if large && size > 0 => {
                self.check_size(path, size)?;
                let mut to = self.lfs.upload_any()?;
                self.git
                    .run_to(&["cat-file", "blob", id], |chunk| to.write(chunk))?;
                *id = self.pointer_blob(&to.finish()?)?;
            }
            None => {}
        }
        Ok(())
    }

    fn check_size(&self, path: &str, size: u64) -> Result<()> {
        if self.settings.lfs.too_large(size) {
            let max = self.settings.lfs.max_file_size_mb;
            return Err(invalid(format!("`{path}` is larger than {max} MB")));
        }
        Ok(())
    }

    fn pointer_blob(&self, pointer: &Pointer) -> Result<String> {
        self.git.write_blob(pointer.to_string().as_bytes())
    }

    fn object_for(&self, path: &str, content: &Content, large: bool) -> Result<String> {
        match content {
            Content::Object(id) => Ok(id.clone()),
            Content::Bytes(b) => {
                let short = (b.len() as u64) < MAX_POINTER_BYTES;
                // As the filter of git-lfs does, leave nothing and what is a
                // pointer already alone.
                if !large || b.is_empty() || (short && Pointer::parse(b).is_some()) {
                    return self.git.write_blob(b);
                }
                self.check_size(path, b.len() as u64)?;
                let mut to = self.lfs.upload_any()?;
                to.write(b)?;
                self.pointer_blob(&to.finish()?)
            }
            Content::Large(p) => {
                if !self.settings.lfs.enabled {
                    return Err(conflict("Git LFS is turned off for this repository"));
                }
                match self.lfs.reuse(&p.oid, p.size)? {
                    Some(size) if size == p.size => {}
                    Some(size) => {
                        let m = format!("the upload for `{path}` has {size} bytes, not {}", p.size);
                        return Err(invalid(m));
                    }
                    None => {
                        let m = format!("the upload for `{path}`; send it again");
                        return Err(GitGitError::NotFound(m));
                    }
                }
                if large && p.size > 0 {
                    return self.pointer_blob(p);
                }
                if p.size > MAX_PLAIN_BYTES {
                    return Err(invalid(format!(
                        "`{path}` is larger than {} MB and not tracked by Git LFS; add a pattern for it to `lfs_track`",
                        MAX_PLAIN_BYTES >> 20
                    )));
                }
                let from = File::open(self.lfs.path(&p.oid)?)?;
                let id = self
                    .git
                    .run_from_file(&["hash-object", "-w", "--stdin"], from)?;
                Ok(String::from_utf8_lossy(&id).trim().to_string())
            }
        }
    }
}

fn update_index(git: &Git, spec: &str) -> Result<()> {
    if spec.is_empty() {
        return Ok(());
    }
    let out = git.output(&["update-index", "-z", "--index-info"], spec.as_bytes())?;
    if out.status == 0 {
        return Ok(());
    }
    // The names are the only thing in it that came from the caller.
    tracing::warn!(stderr = %out.stderr.trim(), "git refused the files of a commit");
    Err(invalid("git does not accept one of these paths"))
}
