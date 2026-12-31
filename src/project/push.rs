//! May these references move? The one place that decides it, for a push
//! over either protocol implementation and for commits made on the web.

use std::collections::HashSet;
use std::io::Read;

use crate::error::{GitGitError, Result};
use crate::identity::{Directory, Principal, Role};
use crate::lfs::{inspect, FileLock, LfsStore};

use super::codeowners::CodeOwners;
use super::git::{is_oid, split_nul, Git, ZERO_ID};
use super::rules::{self, refused, Settings, FOLDS_CASE};

/// Written by the server only.
pub const MR_REFS: &str = "refs/merge-requests/";

/// A command list longer than this is not a push anybody makes.
const MAX_COMMAND_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefUpdate {
    pub name: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

impl RefUpdate {
    /// `refs/heads/x:<old>..<new>`, for the audit log. A reference name
    /// cannot contain a colon or a space, so this splits again.
    pub fn describe(&self) -> String {
        let id = |o: &Option<String>| o.clone().unwrap_or_else(|| ZERO_ID.to_string());
        format!("{}:{}..{}", self.name, id(&self.old), id(&self.new))
    }
}

/// The front of a push request.
#[derive(Debug)]
pub struct Commands {
    pub updates: Vec<RefUpdate>,
    pub sideband: bool,
    /// Where the pack starts in the request.
    pub pack_at: u64,
}

/// Read the command list of a push.
///
/// Stricter than both implementations that read it afterwards. They do not
/// agree on odd spacing, so anything they could read differently from this
/// is refused here instead of being checked as one thing and done as
/// another.
pub fn read_commands(body: &mut impl Read) -> Result<Commands> {
    let bad = |m: &str| GitGitError::InvalidRequest(format!("push: {m}"));
    let mut out = Commands {
        updates: Vec::new(),
        sideband: false,
        pack_at: 0,
    };
    loop {
        let mut head = [0u8; 4];
        body.read_exact(&mut head)
            .map_err(|_| bad("the command list does not end"))?;
        out.pack_at += 4;
        let len = std::str::from_utf8(&head)
            .ok()
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u64::from_str_radix(h, 16).ok())
            .ok_or_else(|| bad("a line has no length"))?;
        if len == 0 {
            return Ok(out);
        }
        if len <= 4 {
            return Err(bad("an unexpected packet"));
        }
        let mut line = vec![0u8; (len - 4) as usize];
        body.read_exact(&mut line)
            .map_err(|_| bad("a line is cut short"))?;
        out.pack_at += len - 4;
        if out.pack_at > MAX_COMMAND_BYTES {
            return Err(bad("too many commands"));
        }
        let line = String::from_utf8(line).map_err(|_| bad("a name is not UTF-8"))?;
        let (command, capabilities) = match line.split_once('\0') {
            Some((c, caps)) => (c, Some(caps)),
            None => (line.strip_suffix('\n').unwrap_or(&line), None),
        };
        if command.starts_with("shallow ") {
            continue;
        }
        if let Some(caps) = capabilities.filter(|_| out.updates.is_empty()) {
            out.sideband = caps.split_whitespace().any(|c| c == "side-band-64k");
        }
        let parts: Vec<&str> = command.splitn(3, ' ').collect();
        let [old, new, name] = parts[..] else {
            return Err(bad("a command is not `<old> <new> <name>`"));
        };
        if !is_oid(old) || !is_oid(new) {
            return Err(bad("a command has no object id"));
        }
        check_ref_name(name)?;
        let id = |s: &str| (s != ZERO_ID).then(|| s.to_string());
        out.updates.push(RefUpdate {
            name: name.to_string(),
            old: id(old),
            new: id(new),
        });
    }
}

/// `git check-ref-format`, plus two rules against a second spelling of a
/// reference, which would pass by the rules for the first: no part may end
/// with a dot, because Windows drops it, and `refs/HEADS/main` is refused,
/// because Windows and macOS open the file of `refs/heads/main` for it.
///
/// The namespaces this server uses are not references either: a file
/// `refs/merge-requests` would leave no room for the references below it.
pub fn check_ref_name(name: &str) -> Result<()> {
    let ok = name.starts_with("refs/")
        && name.len() <= 1024
        && !name.contains("..")
        && !name.contains("@{")
        && !name
            .chars()
            .any(|c| c.is_control() || " ~^:?*[\\\"<>|".contains(c))
        && name
            .split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.') && !p.ends_with('.'))
        && !name.split('/').any(|p| p.to_lowercase().ends_with(".lock"))
        && !["refs/heads", "refs/tags", "refs/merge-requests"].contains(&name)
        && name
            .split('/')
            .nth(1)
            .is_some_and(|p| p.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase()));
    if ok {
        return Ok(());
    }
    Err(GitGitError::InvalidRequest(format!(
        "{name:?} is not a reference name this server accepts"
    )))
}

pub fn check_branch_name(name: &str) -> Result<()> {
    if name.starts_with('-') {
        return Err(GitGitError::InvalidRequest(format!(
            "{name:?} is not a branch name"
        )));
    }
    check_ref_name(&format!("refs/heads/{name}"))
}

/// Everything a decision depends on.
pub struct Gate<'a> {
    pub git: &'a Git,
    pub settings: &'a Settings,
    pub directory: &'a Directory,
    pub who: &'a Principal,
    pub repo: &'a str,
    pub lfs: &'a LfsStore,
}

impl Gate<'_> {
    /// The checks that need no objects: names and permissions.
    pub fn check_names(&self, updates: &[RefUpdate]) -> Result<()> {
        let default = self.git.default_branch()?;
        let existing = if FOLDS_CASE && updates.iter().any(|u| u.old.is_none()) {
            crate::git::refs::Refs::open(self.git.dir()).all_refs()?
        } else {
            Vec::new()
        };
        for u in updates {
            check_ref_name(&u.name)?;
            if u.name.to_lowercase().starts_with(MR_REFS) {
                return Err(refused(format!("`{}` is managed by the server", u.name)));
            }
            if u.old.is_none() && u.new.is_some() {
                let twin = existing
                    .iter()
                    .find(|(n, _)| *n != u.name && rules::fold(n) == rules::fold(&u.name));
                if let Some((twin, _)) = twin {
                    return Err(refused(format!(
                        "`{}` differs from `{twin}` only by case, and this server stores both in the same file",
                        u.name
                    )));
                }
            }
            if let Some(branch) = u.name.strip_prefix("refs/heads/") {
                self.check_branch(u, branch, default.as_deref())?;
            } else if let Some(tag) = u.name.strip_prefix("refs/tags/") {
                self.check_tag(u, tag)?;
            }
        }
        Ok(())
    }

    fn check_branch(&self, u: &RefUpdate, branch: &str, default: Option<&str>) -> Result<()> {
        let rule = self.settings.branch(branch);
        if u.new.is_none() {
            if default.is_some_and(|d| rules::fold(d) == rules::fold(branch)) {
                return Err(refused(format!(
                    "`{branch}` is the default branch and cannot be deleted"
                )));
            }
            if rule.is_protected() {
                return Err(refused(format!(
                    "`{branch}` is protected and cannot be deleted by a push"
                )));
            }
        }
        if !rule.may_push(self.directory, self.who, self.repo) {
            return Err(refused(format!(
                "`{}` may not push to the protected branch `{branch}`; open a merge request",
                self.who.name()
            )));
        }
        if u.old.is_none() && u.new.is_some() && default != Some(branch) {
            if is_oid(&branch.to_lowercase()) {
                return Err(refused(format!("`{branch}` looks like a commit id")));
            }
            let wanted = &self.settings.push_rules.branch_name;
            if rules::pattern(wanted, false)?.is_some_and(|re| !re.is_match(branch)) {
                return Err(refused(format!(
                    "the branch name `{branch}` does not match `{wanted}`"
                )));
            }
        }
        Ok(())
    }

    fn check_tag(&self, u: &RefUpdate, tag: &str) -> Result<()> {
        if u.new.is_none() && self.settings.push_rules.deny_delete_tag {
            return Err(refused("tags cannot be deleted by a push".to_string()));
        }
        let matching = self.settings.tag(tag);
        if matching.is_empty() {
            return Ok(());
        }
        if u.old.is_some() {
            return Err(refused(format!(
                "the tag `{tag}` is protected and cannot be changed or deleted by a push"
            )));
        }
        let allowed = matching
            .iter()
            .any(|r| r.create.permits(self.directory, self.who, self.repo));
        if !allowed {
            return Err(refused(format!(
                "`{}` may not create the protected tag `{tag}`",
                self.who.name()
            )));
        }
        Ok(())
    }

    /// The branch that becomes the default one with this push: `HEAD` names
    /// a branch that was never pushed, and a maintainer pushes another.
    /// Not for a developer's push, which would then lock them out of a
    /// branch of their own.
    pub fn first_default(&self, updates: &[RefUpdate]) -> Result<Option<String>> {
        let pushed: Vec<&str> = updates
            .iter()
            .filter(|u| u.new.is_some())
            .filter_map(|u| u.name.strip_prefix("refs/heads/"))
            .collect();
        let Some(first) = pushed.first() else {
            return Ok(None);
        };
        let role = self.directory.effective_role(self.who, self.repo);
        if !role.is_some_and(|r| r >= Role::Maintainer) {
            return Ok(None);
        }
        if let Some(default) = self.git.default_branch()? {
            if pushed.contains(&default.as_str()) || self.git.branch(&default)?.is_some() {
                return Ok(None);
            }
        }
        let usual = ["main", "master"].into_iter().find(|b| pushed.contains(b));
        Ok(Some(usual.unwrap_or(first).to_string()))
    }

    /// Whether [`Self::check_contents`] would look at anything.
    pub fn needs_objects(&self, updates: &[RefUpdate]) -> bool {
        let rules = &self.settings.push_rules;
        let any_rule = rules.read_commits()
            || rules.read_files()
            || rules.max_file_size_mb > 0
            // A pointer to nothing and a change to a locked file can be in
            // any commit.
            || self.settings.lfs.enabled;
        updates.iter().filter(|u| u.new.is_some()).any(|u| {
            let Some(branch) = u.name.strip_prefix("refs/heads/") else {
                return any_rule;
            };
            let rule = self.settings.branch(branch);
            any_rule || rule.needs_code_owner() || (u.old.is_some() && !rule.may_force_push())
        })
    }

    /// The checks that read the new commits, through a [`Git`] that can
    /// see them.
    pub fn check_contents(&self, git: &Git, updates: &[RefUpdate]) -> Result<()> {
        for u in updates {
            let (Some(new), Some(branch)) = (&u.new, u.name.strip_prefix("refs/heads/")) else {
                continue;
            };
            let rule = self.settings.branch(branch);
            if let Some(old) = &u.old {
                if !rule.may_force_push() && !git.is_ancestor(old, new)? {
                    return Err(refused(format!(
                        "`{branch}` is protected and cannot be force-pushed"
                    )));
                }
            }
            if rule.needs_code_owner() {
                self.check_owned_paths(git, u, new, branch)?;
            }
        }
        let new: Vec<&str> = updates.iter().filter_map(|u| u.new.as_deref()).collect();
        if new.is_empty() {
            return Ok(());
        }
        self.check_commits(git, &new)?;
        self.check_files(git, &new)?;
        if self.settings.lfs.enabled {
            let locks = self.locks_of_others()?;
            if !locks.is_empty() {
                self.check_locks(&locks, &new_paths(git, &new, false)?)?;
                self.check_locks(&locks, &self.moved_paths(git, updates)?)?;
            }
            self.check_pointers(git, &new)?;
        }
        Ok(())
    }

    /// Paths that differ where a branch goes, in commits that may be here
    /// already. Not what it only takes over from the default branch:
    /// everybody may catch up with a change its lock's owner made there.
    fn moved_paths(&self, git: &Git, updates: &[RefUpdate]) -> Result<Vec<String>> {
        let default = self.git.default_branch()?;
        let default_at = match &default {
            Some(name) => self.git.branch(name)?,
            None => None,
        };
        let mut out = Vec::new();
        for u in updates {
            let (Some(old), Some(new), Some(branch)) =
                (&u.old, &u.new, u.name.strip_prefix("refs/heads/"))
            else {
                continue;
            };
            let mut paths = git.changed_paths(old, new)?;
            if let Some(at) = default_at
                .as_ref()
                .filter(|_| default.as_deref() != Some(branch))
            {
                if let Some(base) = git.merge_base(at, new)? {
                    let own: HashSet<String> = git.changed_paths(&base, new)?.into_iter().collect();
                    paths.retain(|p| own.contains(p));
                }
            }
            out.extend(paths);
        }
        Ok(out)
    }

    fn locks_of_others(&self) -> Result<Vec<FileLock>> {
        let mut locks = self.lfs.locks()?;
        locks.retain(|l| l.owner != self.who.name());
        Ok(locks)
    }

    /// Whether `paths` may be changed: nobody else has locked one.
    pub fn check_unlocked(&self, paths: &[String]) -> Result<()> {
        if !self.settings.lfs.enabled {
            return Ok(());
        }
        self.check_locks(&self.locks_of_others()?, paths)
    }

    fn check_locks(&self, locks: &[FileLock], paths: &[String]) -> Result<()> {
        match locks.iter().find(|l| paths.contains(&l.path)) {
            Some(l) => Err(refused(format!("`{}` is locked by `{}`", l.path, l.owner))),
            None => Ok(()),
        }
    }

    /// Every new pointer names content that is here. Without this, a push
    /// that forgot the content looks fine until somebody else needs it.
    fn check_pointers(&self, git: &Git, new: &[&str]) -> Result<()> {
        let mut args = vec!["rev-list", "--objects"];
        args.extend(new);
        args.extend(["--not", "--all"]);
        let raw = git.run(&args)?;
        let text = String::from_utf8_lossy(&raw);
        let objects: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once(' ')).collect();
        let ids: Vec<&str> = objects.iter().map(|(id, _)| *id).collect();
        let found = inspect(git, &ids)?;
        for (id, path) in objects {
            let Some(pointer) = found.get(id).and_then(|i| i.pointer.as_ref()) else {
                continue;
            };
            if !self.lfs.has(pointer)? {
                return Err(refused(format!(
                    "the content of the large file `{path}` was not uploaded; run `git lfs push --all <remote>` and push again"
                )));
            }
        }
        Ok(())
    }

    /// A direct push may only touch paths the pusher owns.
    fn check_owned_paths(&self, git: &Git, u: &RefUpdate, new: &str, branch: &str) -> Result<()> {
        let (owners_at, paths) = match &u.old {
            Some(old) => (Some(old.clone()), git.changed_paths(old, new)?),
            None => {
                let at = match self.git.default_branch()? {
                    Some(default) => self.git.branch(&default)?,
                    None => None,
                };
                (at, new_paths(git, &[new], false)?)
            }
        };
        let Some(at) = owners_at else {
            return Ok(());
        };
        let owned = CodeOwners::load(git, &at)?.owning(&paths, self.directory, self.repo);
        if let Some(o) = owned.iter().find(|o| !o.users.contains(self.who.name())) {
            return Err(refused(format!(
                "`{branch}` needs code owner approval, and `{}` is not an owner of `{}`; open a merge request",
                self.who.name(),
                o.pattern
            )));
        }
        Ok(())
    }

    fn check_commits(&self, git: &Git, new: &[&str]) -> Result<()> {
        let rules = &self.settings.push_rules;
        if !rules.read_commits() {
            return Ok(());
        }
        let email = rules::pattern(&rules.author_email, false)?;
        let mut args = vec![
            "log",
            "-z",
            "--no-show-signature",
            "--format=%H%x1f%ae%x1f%ce%x1f%B",
        ];
        args.extend(new);
        args.extend(["--not", "--all"]);
        for record in split_nul(&git.run(&args)?) {
            let fields: Vec<&str> = record.trim_start_matches('\n').splitn(4, '\x1f').collect();
            let [id, author, committer, message] = fields[..] else {
                return Err(GitGitError::Http(
                    "git log printed an unknown format".into(),
                ));
            };
            let short = id.get(..10).unwrap_or(id);
            let at = |e: GitGitError| match e {
                GitGitError::Forbidden(m) => refused(format!("commit {short}: {m}")),
                other => other,
            };
            rules.check_message(message).map_err(at)?;
            if let Some(re) = &email {
                if let Some(bad) = [author, committer].iter().find(|e| !re.is_match(e)) {
                    return Err(refused(format!(
                        "commit {short}: the address `{bad}` does not match `{}`",
                        rules.author_email
                    )));
                }
            }
            let signed_off = |l: &str| {
                l.strip_prefix("Signed-off-by: ")
                    .is_some_and(|r| r.contains('<') && r.trim_end().ends_with('>'))
            };
            if rules.require_dco && !message.lines().any(signed_off) {
                return Err(refused(format!(
                    "commit {short}: no `Signed-off-by` line (use `git commit -s`)"
                )));
            }
        }
        Ok(())
    }

    fn check_files(&self, git: &Git, new: &[&str]) -> Result<()> {
        let rules = &self.settings.push_rules;
        if rules.read_files() {
            let forbidden = rules::pattern(&rules.file_name_forbidden, false)?;
            for path in new_paths(git, new, true)? {
                if forbidden.as_ref().is_some_and(|re| re.is_match(&path)) {
                    return Err(refused(format!(
                        "the file name `{path}` matches the forbidden `{}`",
                        rules.file_name_forbidden
                    )));
                }
                if rules.prevent_secrets && rules::looks_secret(&path) {
                    return Err(refused(format!(
                        "`{path}` looks like a credential, and this repository refuses those"
                    )));
                }
            }
        }
        if rules.max_file_size_mb > 0 {
            let limit = u64::from(rules.max_file_size_mb) * 1024 * 1024;
            let mut args = vec!["rev-list", "--objects"];
            args.extend(new);
            args.extend(["--not", "--all"]);
            let objects = git.run(&args)?;
            let sizes = git.run_in(
                &[
                    "cat-file",
                    "--batch-check=%(objecttype) %(objectsize) %(rest)",
                ],
                &objects,
            )?;
            for line in String::from_utf8_lossy(&sizes).lines() {
                let mut parts = line.splitn(3, ' ');
                let (Some("blob"), Some(size)) = (parts.next(), parts.next()) else {
                    continue;
                };
                if size.parse::<u64>().is_ok_and(|s| s > limit) {
                    return Err(refused(format!(
                        "`{}` is larger than {} MB",
                        parts.next().unwrap_or_default(),
                        rules.max_file_size_mb
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Paths the not yet stored commits touch, or only the ones they add.
fn new_paths(git: &Git, new: &[&str], added_only: bool) -> Result<Vec<String>> {
    let mut args = vec!["rev-list"];
    args.extend(new);
    args.extend(["--not", "--all"]);
    let commits = git.run(&args)?;
    let mut args = vec![
        "diff-tree",
        "--stdin",
        "-r",
        "-z",
        "--root",
        // A merge is compared with all of its parents at once, so what it
        // brings in from either side is not counted again.
        "-c",
        "--no-commit-id",
        "--name-only",
        "--no-renames",
    ];
    if added_only {
        args.push("--diff-filter=A");
    }
    let mut paths = split_nul(&git.run_in(&args, &commits)?);
    paths.sort();
    paths.dedup();
    Ok(paths)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn read(body: &str) -> Result<Commands> {
        read_commands(&mut body.as_bytes())
    }

    fn line(text: &str) -> String {
        format!("{:04x}{text}", text.len() + 4)
    }

    #[test]
    fn a_command_list_is_read_up_to_the_pack() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let list = line(&format!(
            "{ZERO_ID} {a} refs/heads/x\0 report-status side-band-64k agent=git/2.41"
        )) + &line(&format!("{b} {ZERO_ID} refs/tags/v1\n"))
            + "0000";
        let got = read(&format!("{list}PACK…")).unwrap();
        assert_eq!(got.pack_at, list.len() as u64);
        assert!(got.sideband);
        assert_eq!(
            got.updates,
            [
                RefUpdate {
                    name: "refs/heads/x".into(),
                    old: None,
                    new: Some(a),
                },
                RefUpdate {
                    name: "refs/tags/v1".into(),
                    old: Some(b),
                    new: None,
                },
            ]
        );
        assert!(read("0000").unwrap().updates.is_empty());
    }

    #[test]
    fn a_list_that_could_be_read_in_two_ways_is_refused() {
        let id = "a".repeat(40);
        for bad in [
            String::new(),
            "00".into(),
            "+010".into(),
            "0001".into(),
            "00ffshort".into(),
            line(&format!("{ZERO_ID} {id} refs/heads/x")),
            line(&format!("{ZERO_ID}  {id} refs/heads/x")) + "0000",
            line(&format!("{ZERO_ID} {id} refs/heads/x ")) + "0000",
            line(&format!("{ZERO_ID} {id} refs/heads/x\ny")) + "0000",
            line(&format!("{ZERO_ID} abc refs/heads/x")) + "0000",
            line(&format!("{ZERO_ID} {id} HEAD")) + "0000",
        ] {
            assert!(
                matches!(read(&bad), Err(GitGitError::InvalidRequest(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn names_that_windows_or_git_would_read_as_another_are_refused() {
        for good in [
            "refs/heads/main",
            "refs/heads/feat/a.b",
            "refs/heads/中文",
            "refs/stash",
        ] {
            assert!(check_ref_name(good).is_ok(), "{good}");
        }
        for bad in [
            "main",
            "refs/heads/",
            "refs/heads",
            "refs/merge-requests",
            "refs/HEADS/main",
            "refs/Tags/v1",
            "refs/head\u{17f}/main",
            "refs/heads//a",
            "refs/heads/main.",
            "refs/heads/main ",
            "refs/heads/.a",
            "refs/heads/a..b",
            "refs/heads/a.lock/b",
            "refs/heads/A.LOCK",
            "refs/heads/a:b",
            "refs/heads/a@{1}",
            "refs/heads/a\\b",
        ] {
            assert!(check_ref_name(bad).is_err(), "{bad}");
        }
        assert!(check_branch_name("-x").is_err());
    }
}
