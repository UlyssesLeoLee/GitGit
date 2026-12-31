//! What a repository enforces: protected branches and tags, push rules and
//! merge request settings (ADR-0032).

use std::collections::BTreeSet;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::error::{GitGitError, Result};
use crate::identity::{Directory, Principal, Role};

/// Reference names are file names, and on these systems `MAIN` and `main`
/// are the same file: a rule that told them apart could be walked around.
pub const FOLDS_CASE: bool = cfg!(any(windows, target_os = "macos"));

pub fn fold(name: &str) -> String {
    if FOLDS_CASE {
        name.to_lowercase()
    } else {
        name.to_string()
    }
}

/// `*` matches any run of characters, `/` included. Nothing else is special.
pub fn wildcard(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let (mut pi, mut ti) = (0, 0);
    let mut retry: Option<(usize, usize)> = None;
    while ti < t.len() {
        if p.get(pi) == Some(&b'*') {
            retry = Some((pi + 1, ti));
            pi += 1;
        } else if p.get(pi) == Some(&t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some((after, from)) = retry {
            pi = after;
            ti = from + 1;
            retry = Some((after, from + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|b| *b == b'*')
}

/// Who may do something: a role and above, and named users and teams.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allowed {
    /// `null` is "no one", administrators included.
    pub role: Option<Role>,
    #[serde(default)]
    pub users: BTreeSet<String>,
    #[serde(default)]
    pub teams: BTreeSet<String>,
}

impl Allowed {
    pub fn role(role: Role) -> Self {
        Self {
            role: Some(role),
            ..Self::default()
        }
    }

    /// Named people still need the developer role, like everyone who writes.
    pub fn permits(&self, directory: &Directory, who: &Principal, repo: &str) -> bool {
        let Some(role) = directory.effective_role(who, repo) else {
            return false;
        };
        if role < Role::Developer {
            return false;
        }
        let in_team = |team: &String| {
            directory
                .teams
                .get(team)
                .is_some_and(|m| m.contains(who.name()))
        };
        self.role.is_some_and(|needed| role >= needed)
            || self.users.contains(who.name())
            || self.teams.iter().any(in_team)
    }

    fn validate(&self, directory: &Directory) -> Result<()> {
        if self.role.is_some_and(|r| r < Role::Developer) {
            return Err(invalid("a rule needs the developer role or higher"));
        }
        known(directory, &self.users, &self.teams)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtectedBranch {
    pub pattern: String,
    /// Push directly. Includes merging.
    pub push: Allowed,
    pub merge: Allowed,
    #[serde(default)]
    pub allow_force_push: bool,
    #[serde(default)]
    pub code_owner_approval: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtectedTag {
    pub pattern: String,
    pub create: Allowed,
}

/// Checks on what a push contains. An empty pattern checks nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PushRules {
    pub commit_message: String,
    pub commit_message_forbidden: String,
    pub branch_name: String,
    pub author_email: String,
    pub file_name_forbidden: String,
    /// 0 is no limit.
    pub max_file_size_mb: u32,
    pub deny_delete_tag: bool,
    pub prevent_secrets: bool,
    pub require_dco: bool,
}

impl PushRules {
    /// Whether any rule needs to see the pushed commits.
    pub fn read_commits(&self) -> bool {
        !self.commit_message.is_empty()
            || !self.commit_message_forbidden.is_empty()
            || !self.author_email.is_empty()
            || self.require_dco
    }

    pub fn read_files(&self) -> bool {
        !self.file_name_forbidden.is_empty() || self.prevent_secrets
    }

    /// The rules on a commit message. Also applied to the messages of
    /// commits the server makes.
    pub fn check_message(&self, message: &str) -> Result<()> {
        if let Some(re) = pattern(&self.commit_message, true)? {
            if !re.is_match(message) {
                return Err(refused(format!(
                    "the commit message does not match `{}`",
                    self.commit_message
                )));
            }
        }
        if let Some(re) = pattern(&self.commit_message_forbidden, true)? {
            if re.is_match(message) {
                return Err(refused(format!(
                    "the commit message matches the forbidden `{}`",
                    self.commit_message_forbidden
                )));
            }
        }
        Ok(())
    }
}

/// `None` for an empty pattern.
pub fn pattern(raw: &str, multi_line: bool) -> Result<Option<Regex>> {
    if raw.is_empty() {
        return Ok(None);
    }
    RegexBuilder::new(raw)
        .multi_line(multi_line)
        .build()
        .map(Some)
        .map_err(|e| invalid(&format!("the pattern {raw:?}: {e}")))
}

/// Names that usually hold credentials, from GitLab's documented list.
pub fn looks_secret(path: &str) -> bool {
    const KEYS: [&str; 7] = [
        "rsa",
        "dsa",
        "ed25519",
        "ecdsa",
        "ecdsa_sk",
        "ed25519_sk",
        "mldsa44_ed25519",
    ];
    let name = path.rsplit('/').next().unwrap_or(path);
    let key = KEYS.iter().any(|k| {
        name.strip_suffix(k).is_some_and(|head| {
            matches!(head, "id_" | ".id_")
                || (matches!(head, "personal_" | "server_") && path.contains('/'))
        })
    });
    key || path == "aws/credentials"
        || path.ends_with("/aws/credentials")
        || path.ends_with(".aws/credentials")
        || [".pem", ".key", ".history", "_history"]
            .iter()
            .any(|s| name.ends_with(s))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    /// Always a merge commit.
    #[default]
    Merge,
    /// A merge commit, and only when the source is up to date.
    SemiLinear,
    /// Never a merge commit.
    FastForward,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SquashOption {
    Never,
    /// Off unless the author turns it on.
    #[default]
    Allow,
    /// On unless the author turns it off.
    Encourage,
    Require,
}

impl SquashOption {
    pub fn resolve(self, asked: Option<bool>) -> bool {
        match self {
            SquashOption::Never => false,
            SquashOption::Require => true,
            SquashOption::Allow => asked.unwrap_or(false),
            SquashOption::Encourage => asked.unwrap_or(true),
        }
    }
}

/// So many approvals, from these people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRule {
    pub name: String,
    /// 0 shows the rule without blocking on it.
    pub required: u32,
    /// With no user and no team, anyone who may approve counts.
    #[serde(default)]
    pub users: BTreeSet<String>,
    #[serde(default)]
    pub teams: BTreeSet<String>,
    /// Target branch pattern. Empty is every branch.
    #[serde(default)]
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MergeSettings {
    pub method: MergeMethod,
    pub squash: SquashOption,
    /// What a new merge request starts with.
    pub remove_source_branch: bool,
    pub require_resolved_threads: bool,
    pub approval_rules: Vec<ApprovalRule>,
    pub prevent_author_approval: bool,
    pub prevent_committer_approval: bool,
    pub reset_approvals_on_push: bool,
}

impl Default for MergeSettings {
    fn default() -> Self {
        Self {
            method: MergeMethod::default(),
            squash: SquashOption::default(),
            remove_source_branch: true,
            require_resolved_threads: false,
            approval_rules: Vec::new(),
            prevent_author_approval: true,
            prevent_committer_approval: false,
            reset_approvals_on_push: true,
        }
    }
}

/// Git LFS for one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LfsSettings {
    /// Off: no large files are taken or served, and pointers are pushed
    /// like any other file.
    pub enabled: bool,
    /// The largest single file, 0 for no limit.
    pub max_file_size_mb: u64,
}

impl Default for LfsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_file_size_mb: 0,
        }
    }
}

impl LfsSettings {
    pub fn too_large(&self, size: u64) -> bool {
        self.max_file_size_mb > 0 && size > self.max_file_size_mb.saturating_mul(1024 * 1024)
    }
}

/// Everything a repository enforces. Absent on disk means no rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Counts changes, so two editors cannot overwrite each other.
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub protected_branches: Vec<ProtectedBranch>,
    #[serde(default)]
    pub protected_tags: Vec<ProtectedTag>,
    #[serde(default)]
    pub push_rules: PushRules,
    #[serde(default)]
    pub merge_requests: MergeSettings,
    #[serde(default)]
    pub lfs: LfsSettings,
}

/// The rules that match one branch, combined.
#[derive(Debug, Clone, Default)]
pub struct BranchRule<'a> {
    rules: Vec<&'a ProtectedBranch>,
}

impl BranchRule<'_> {
    pub fn is_protected(&self) -> bool {
        !self.rules.is_empty()
    }

    // The most permissive rule wins, for each of these three.

    pub fn may_push(&self, d: &Directory, who: &Principal, repo: &str) -> bool {
        if self.rules.is_empty() {
            return Allowed::role(Role::Developer).permits(d, who, repo);
        }
        self.rules.iter().any(|r| r.push.permits(d, who, repo))
    }

    pub fn may_merge(&self, d: &Directory, who: &Principal, repo: &str) -> bool {
        self.may_push(d, who, repo) || self.rules.iter().any(|r| r.merge.permits(d, who, repo))
    }

    pub fn may_force_push(&self) -> bool {
        self.rules.is_empty() || self.rules.iter().any(|r| r.allow_force_push)
    }

    /// One rule asking for it is enough.
    pub fn needs_code_owner(&self) -> bool {
        self.rules.iter().any(|r| r.code_owner_approval)
    }

    /// One rule for `pattern` that decides as these do together. `None` if
    /// there are none.
    pub fn combined(&self, pattern: &str) -> Option<ProtectedBranch> {
        let union = |pick: fn(&ProtectedBranch) -> &Allowed| Allowed {
            role: self.rules.iter().filter_map(|r| pick(r).role).min(),
            users: self
                .rules
                .iter()
                .flat_map(|r| pick(r).users.clone())
                .collect(),
            teams: self
                .rules
                .iter()
                .flat_map(|r| pick(r).teams.clone())
                .collect(),
        };
        self.is_protected().then(|| ProtectedBranch {
            pattern: pattern.to_string(),
            push: union(|r| &r.push),
            merge: union(|r| &r.merge),
            allow_force_push: self.may_force_push(),
            code_owner_approval: self.needs_code_owner(),
        })
    }
}

impl Settings {
    /// What a **new** repository starts with.
    pub fn for_new_repo(default_branch: &str) -> Self {
        Self {
            protected_branches: vec![ProtectedBranch {
                pattern: default_branch.to_string(),
                push: Allowed::role(Role::Maintainer),
                merge: Allowed::role(Role::Maintainer),
                allow_force_push: false,
                code_owner_approval: false,
            }],
            ..Self::default()
        }
    }

    pub fn branch(&self, name: &str) -> BranchRule<'_> {
        let name = fold(name);
        BranchRule {
            rules: self
                .protected_branches
                .iter()
                .filter(|r| wildcard(&fold(&r.pattern), &name))
                .collect(),
        }
    }

    pub fn tag(&self, name: &str) -> Vec<&ProtectedTag> {
        let name = fold(name);
        self.protected_tags
            .iter()
            .filter(|r| wildcard(&fold(&r.pattern), &name))
            .collect()
    }

    pub fn validate(&self, directory: &Directory) -> Result<()> {
        let mut seen = BTreeSet::new();
        for rule in &self.protected_branches {
            check_pattern(&rule.pattern, "branch", &mut seen)?;
            rule.push.validate(directory)?;
            rule.merge.validate(directory)?;
        }
        seen.clear();
        for rule in &self.protected_tags {
            check_pattern(&rule.pattern, "tag", &mut seen)?;
            rule.create.validate(directory)?;
        }
        let p = &self.push_rules;
        for raw in [&p.commit_message, &p.commit_message_forbidden] {
            pattern(raw, true)?;
        }
        for raw in [&p.branch_name, &p.author_email, &p.file_name_forbidden] {
            pattern(raw, false)?;
        }
        seen.clear();
        for rule in &self.merge_requests.approval_rules {
            if rule.name.trim().is_empty() || rule.name.len() > 128 {
                return Err(invalid("an approval rule needs a name of 1-128 bytes"));
            }
            if !seen.insert(rule.name.clone()) {
                return Err(invalid(&format!(
                    "two approval rules named {:?}",
                    rule.name
                )));
            }
            if rule.required > 100 {
                return Err(invalid(
                    "an approval rule can ask for at most 100 approvals",
                ));
            }
            known(directory, &rule.users, &rule.teams)?;
        }
        Ok(())
    }
}

fn check_pattern(pattern: &str, what: &str, seen: &mut BTreeSet<String>) -> Result<()> {
    if pattern.is_empty()
        || pattern.len() > 255
        || pattern.chars().any(|c| c.is_control() || c.is_whitespace())
        || pattern.starts_with("refs/")
    {
        return Err(invalid(&format!(
            "{pattern:?} is not a {what} name or pattern (write `main` or `release/*`)"
        )));
    }
    if !seen.insert(fold(pattern)) {
        return Err(invalid(&format!("two {what} rules for {pattern:?}")));
    }
    Ok(())
}

/// A misspelt name would silently protect nothing.
fn known(d: &Directory, users: &BTreeSet<String>, teams: &BTreeSet<String>) -> Result<()> {
    if let Some(user) = users.iter().find(|u| !d.users.contains_key(*u)) {
        return Err(GitGitError::NotFound(format!("user `{user}`")));
    }
    if let Some(team) = teams.iter().find(|t| !d.teams.contains_key(*t)) {
        return Err(GitGitError::NotFound(format!("team `{team}`")));
    }
    Ok(())
}

pub fn invalid(message: &str) -> GitGitError {
    GitGitError::InvalidRequest(message.to_string())
}

pub fn refused(message: String) -> GitGitError {
    GitGitError::Forbidden(message)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::identity::{RepoAccess, User, UserKind};

    fn directory(users: &[(&str, Role)]) -> Directory {
        let mut d = Directory::default();
        let mut access = RepoAccess::default();
        for (name, role) in users {
            d.users.insert(
                name.to_string(),
                User {
                    kind: UserKind::Human,
                    admin: false,
                    disabled: false,
                    created_at_unix_ms: 0,
                },
            );
            access.users.insert(name.to_string(), *role);
        }
        d.repos.insert("r".into(), access);
        d
    }

    fn user(name: &str) -> Principal {
        Principal::User {
            name: name.into(),
            admin: false,
            scopes: BTreeSet::new(),
        }
    }

    fn branch(pattern: &str, push: Option<Role>, merge: Option<Role>) -> ProtectedBranch {
        let allowed = |role| Allowed {
            role,
            ..Allowed::default()
        };
        ProtectedBranch {
            pattern: pattern.into(),
            push: allowed(push),
            merge: allowed(merge),
            allow_force_push: false,
            code_owner_approval: false,
        }
    }

    #[test]
    fn wildcards_match_the_documented_examples() {
        for (p, yes) in [
            ("*-stable", "production-stable"),
            ("production/*", "production/app/server"),
            ("*gitlab*", "master/gitlab/production"),
            ("*gitlab*", "gitlab"),
            ("a*b*c", "a-b-b-c"),
        ] {
            assert!(wildcard(p, yes), "{p} {yes}");
        }
        for (p, no) in [
            ("main", "main2"),
            ("main", "xmain"),
            ("*-stable", "stable"),
            ("a*b", "a-c"),
            ("", "x"),
        ] {
            assert!(!wildcard(p, no), "{p} {no}");
        }
    }

    #[test]
    fn the_documented_permission_table_holds_for_a_developer() {
        let d = directory(&[("dev", Role::Developer)]);
        let dev = user("dev");
        let (none, dm, m) = (None, Some(Role::Developer), Some(Role::Maintainer));
        for (merge, push, may_push, may_merge) in [
            (none, dm, true, true),
            (dm, none, false, true),
            (none, none, false, false),
            (m, none, false, false),
            (m, m, false, false),
            (dm, m, false, true),
        ] {
            let s = Settings {
                protected_branches: vec![branch("main", push, merge)],
                ..Settings::default()
            };
            let rule = s.branch("main");
            assert_eq!(rule.may_push(&d, &dev, "r"), may_push, "{merge:?} {push:?}");
            assert_eq!(
                rule.may_merge(&d, &dev, "r"),
                may_merge,
                "{merge:?} {push:?}"
            );
        }
    }

    #[test]
    fn no_one_stops_an_administrator_too() {
        let s = Settings {
            protected_branches: vec![branch("main", None, None)],
            ..Settings::default()
        };
        let root = Principal::Root {
            name: "root".into(),
        };
        assert!(!s
            .branch("main")
            .may_merge(&Directory::default(), &root, "r"));
        assert!(s
            .branch("other")
            .may_push(&Directory::default(), &root, "r"));
    }

    #[test]
    fn several_rules_combine_to_the_most_permissive_but_owners_stay_required() {
        let d = directory(&[("dev", Role::Developer)]);
        let mut strict = branch("release/1", None, None);
        strict.code_owner_approval = true;
        let mut open = branch("release/*", Some(Role::Developer), None);
        open.allow_force_push = true;
        let s = Settings {
            protected_branches: vec![strict, open],
            ..Settings::default()
        };
        let rule = s.branch("release/1");
        assert!(rule.may_push(&d, &user("dev"), "r"));
        assert!(rule.may_force_push());
        assert!(rule.needs_code_owner());
    }

    #[test]
    fn a_named_user_still_needs_the_developer_role() {
        let d = directory(&[("dev", Role::Developer), ("rep", Role::Reporter)]);
        let allowed = Allowed {
            role: Some(Role::Maintainer),
            users: ["dev".to_string(), "rep".to_string()].into(),
            teams: BTreeSet::new(),
        };
        assert!(allowed.permits(&d, &user("dev"), "r"));
        assert!(!allowed.permits(&d, &user("rep"), "r"));
        assert!(!allowed.permits(&d, &user("stranger"), "r"));
    }

    #[test]
    fn a_rule_cannot_be_walked_around_by_changing_the_case() {
        let s = Settings::for_new_repo("main");
        assert_eq!(s.branch("MAIN").is_protected(), FOLDS_CASE);
        assert!(s.branch("main").is_protected());
    }

    #[test]
    fn several_rules_combine_into_one_that_decides_the_same() {
        let mut s = Settings::for_new_repo("main");
        assert_eq!(s.branch("trunk").combined("trunk"), None);
        let mut wide = s.protected_branches[0].clone();
        wide.pattern = "ma*".into();
        wide.push.role = None;
        wide.push.users.insert("dev".into());
        wide.code_owner_approval = true;
        s.protected_branches.push(wide);
        let one = s.branch("main").combined("trunk").unwrap();
        assert_eq!(one.pattern, "trunk");
        assert_eq!(one.push.role, Some(Role::Maintainer));
        assert!(one.push.users.contains("dev"));
        assert!(one.code_owner_approval && !one.allow_force_push);
    }

    #[test]
    fn settings_that_cannot_work_are_refused() {
        let d = directory(&[("dev", Role::Developer)]);
        let ok = Settings::for_new_repo("main");
        ok.validate(&d).unwrap();
        let mut bad = ok.clone();
        bad.protected_branches[0].push.users.insert("typo".into());
        assert!(bad.validate(&d).is_err());
        let mut bad = ok.clone();
        bad.push_rules.commit_message = "(".into();
        assert!(bad.validate(&d).is_err());
        let mut bad = ok.clone();
        bad.protected_branches
            .push(ok.protected_branches[0].clone());
        assert!(bad.validate(&d).is_err());
        let mut bad = ok;
        bad.protected_branches[0].pattern = "refs/heads/main".into();
        assert!(bad.validate(&d).is_err());
    }

    #[test]
    fn secret_names_follow_the_documented_list() {
        for yes in [
            "id_rsa",
            "ssh/id_ed25519_sk",
            ".ssh/personal_rsa",
            "config/server_ecdsa",
            ".aws/credentials",
            "home/aws/credentials",
            "tls/site.pem",
            ".bash_history",
        ] {
            assert!(looks_secret(yes), "{yes}");
        }
        for no in ["id_rsa.pub", "src/key.rs", "credentials", "docs/history.md"] {
            assert!(!looks_secret(no), "{no}");
        }
    }
}
