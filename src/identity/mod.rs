//! C0 — identity and permissions (ADR-0031).
//!
//! [`model`] holds the data and the decisions; this file holds the store:
//! one JSON document and one append-only audit log under
//! `<repos_dir>/.gitgit/`, next to the repositories they govern.
//!
//! The document is read on **every** request on purpose. The command line
//! and the server are separate processes, and a token revoked by one has
//! to stop working in the other at once, not when a cache expires.

use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::validate_repo_name;
use crate::error::{GitGitError, Result};

pub mod command;
pub mod model;

pub use model::{
    Decision, Directory, Principal, RepoAccess, Role, Scope, SubjectKind, Token, User, UserKind,
    Visibility,
};

/// The format this build reads and writes.
const FORMAT_VERSION: u32 = 1;

/// What every token starts with, so a leaked one is recognisable.
const TOKEN_PREFIX: &str = "ggp_";

/// The longest user, team or token name.
const MAX_NAME_LEN: usize = 64;

/// The hex SHA-256 of a token secret.
///
/// A fast digest is enough because the secret is 244 random bits, which
/// nobody can guess. It would **not** be enough for a chosen password.
pub(crate) fn digest(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}

pub fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Names appear in URLs, in `user:token` credentials and in log lines, so
/// the alphabet is small and lowercase: `Alice` and `alice` must not be
/// two people.
fn validate_name(what: &str, name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
        && name.as_bytes()[0].is_ascii_alphanumeric();
    if ok {
        return Ok(());
    }
    Err(GitGitError::IdentityInvalid(format!(
        "{what} name {name:?}: use 1-{MAX_NAME_LEN} of a-z 0-9 - _ . and start with a letter or digit"
    )))
}

fn missing(what: &str, name: &str) -> GitGitError {
    GitGitError::IdentityNotFound(format!("{what} `{name}`"))
}

fn exists(what: &str, name: &str) -> GitGitError {
    GitGitError::IdentityConflict(format!("{what} `{name}` already exists"))
}

/// One line of the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub at_unix_ms: i64,
    pub actor: String,
    pub action: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// A token as it is handed out: the only time the secret is visible.
///
/// No `Debug`, so the secret cannot reach a log through `{:?}`.
pub struct IssuedToken {
    pub token: Token,
    pub secret: String,
}

/// The identity document and its audit log on disk.
#[derive(Debug, Clone)]
pub struct IdentityStore {
    root: PathBuf,
}

impl IdentityStore {
    /// The store that governs the repositories in `repos_dir`.
    pub fn for_repos_dir(repos_dir: &Path) -> Self {
        Self {
            root: repos_dir.join(".gitgit"),
        }
    }

    fn document(&self) -> PathBuf {
        self.root.join("identity.json")
    }

    fn audit_log(&self) -> PathBuf {
        self.root.join("audit.jsonl")
    }

    /// The lock file. The operating system releases the lock when the
    /// handle closes, so a crash cannot leave it held.
    fn lock_file(&self) -> Result<File> {
        std::fs::create_dir_all(&self.root)?;
        Ok(OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join("identity.lock"))?)
    }

    /// Read the directory.
    ///
    /// A **missing** file is an empty directory: nothing was set up yet.
    /// An **unreadable** one is an error, never an empty directory.
    pub fn load(&self) -> Result<Directory> {
        if !self.document().try_exists()? {
            return Ok(Directory::default());
        }
        let lock = self.lock_file()?;
        lock.lock_shared()?;
        self.read_document()
    }

    fn read_document(&self) -> Result<Directory> {
        let path = self.document();
        let raw = match std::fs::read(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Directory::default()),
            Err(e) => return Err(e.into()),
        };
        let directory: Directory = serde_json::from_slice(&raw).map_err(|e| {
            GitGitError::Identity(format!("{} is not readable: {e}", path.display()))
        })?;
        if directory.version > FORMAT_VERSION {
            return Err(GitGitError::Identity(format!(
                "{} has format {}, and this build understands up to {FORMAT_VERSION}",
                path.display(),
                directory.version
            )));
        }
        Ok(directory)
    }

    /// Change the directory under an exclusive lock.
    ///
    /// The audit line is written **before** the change is committed: an
    /// extra line for a change that then failed is recoverable, a change
    /// nobody recorded is not.
    fn change<T>(
        &self,
        actor: &str,
        action: &str,
        target: &str,
        detail: String,
        edit: impl FnOnce(&mut Directory) -> Result<T>,
    ) -> Result<T> {
        let lock = self.lock_file()?;
        lock.lock()?;
        let mut directory = self.read_document()?;
        let out = edit(&mut directory)?;
        directory.version = FORMAT_VERSION;
        let body = serde_json::to_vec_pretty(&directory)
            .map_err(|e| GitGitError::Identity(format!("serialize: {e}")))?;

        self.append_audit(actor, action, target, detail)?;

        let tmp = self.root.join("identity.json.tmp");
        let mut file = File::create(&tmp)?;
        file.write_all(&body)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, self.document())?;
        Ok(out)
    }

    fn append_audit(&self, actor: &str, action: &str, target: &str, detail: String) -> Result<()> {
        let entry = AuditEntry {
            at_unix_ms: now_unix_ms(),
            actor: actor.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            detail,
        };
        let mut line = serde_json::to_vec(&entry)
            .map_err(|e| GitGitError::Identity(format!("serialize audit entry: {e}")))?;
        line.push(b'\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.audit_log())?;
        file.write_all(&line)?;
        file.sync_data()?;
        Ok(())
    }

    /// Record something that did not change the directory, such as a push.
    pub fn audit(&self, actor: &str, action: &str, target: &str, detail: &str) -> Result<()> {
        let lock = self.lock_file()?;
        lock.lock()?;
        self.append_audit(actor, action, target, detail.to_string())
    }

    /// The newest `limit` audit entries, newest first.
    pub fn audit_entries(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        let path = self.audit_log();
        if !path.try_exists()? {
            return Ok(Vec::new());
        }
        let lock = self.lock_file()?;
        lock.lock_shared()?;
        let raw = std::fs::read_to_string(&path)?;
        raw.lines()
            .rev()
            .filter(|l| !l.trim().is_empty())
            .take(limit)
            .map(|l| {
                serde_json::from_str(l)
                    .map_err(|e| GitGitError::Identity(format!("{}: {e}", path.display())))
            })
            .collect()
    }

    // ─── Users ────────────────────────────────────────────────────────

    /// `reserved` is the bootstrap administrator's name.
    pub fn add_user(
        &self,
        actor: &str,
        reserved: &str,
        name: &str,
        kind: UserKind,
        admin: bool,
    ) -> Result<()> {
        validate_name("user", name)?;
        if name.eq_ignore_ascii_case(reserved) {
            return Err(GitGitError::IdentityConflict(format!(
                "`{name}` is the bootstrap administrator's name"
            )));
        }
        let detail = format!("kind={kind:?} admin={admin}").to_lowercase();
        self.change(actor, "user.add", name, detail, |d| {
            if d.users.contains_key(name) {
                return Err(exists("user", name));
            }
            d.users.insert(
                name.to_string(),
                User {
                    kind,
                    admin,
                    disabled: false,
                    created_at_unix_ms: now_unix_ms(),
                },
            );
            Ok(())
        })
    }

    /// Change the flags that are `Some`.
    pub fn update_user(
        &self,
        actor: &str,
        name: &str,
        admin: Option<bool>,
        disabled: Option<bool>,
    ) -> Result<()> {
        let detail = [("admin", admin), ("disabled", disabled)]
            .iter()
            .filter_map(|(k, v)| v.map(|v| format!("{k}={v}")))
            .collect::<Vec<_>>()
            .join(" ");
        self.change(actor, "user.update", name, detail, |d| {
            let user = d.users.get_mut(name).ok_or_else(|| missing("user", name))?;
            user.admin = admin.unwrap_or(user.admin);
            user.disabled = disabled.unwrap_or(user.disabled);
            Ok(())
        })
    }

    /// Remove a user and **everything that names them**, so that a later
    /// user with the same name inherits nothing.
    pub fn remove_user(&self, actor: &str, name: &str) -> Result<()> {
        self.change(actor, "user.remove", name, String::new(), |d| {
            d.users.remove(name).ok_or_else(|| missing("user", name))?;
            d.tokens.retain(|t| t.user != name);
            for members in d.teams.values_mut() {
                members.remove(name);
            }
            for access in d.repos.values_mut() {
                access.users.remove(name);
            }
            Ok(())
        })
    }

    // ─── Tokens ───────────────────────────────────────────────────────

    pub fn issue_token(
        &self,
        actor: &str,
        user: &str,
        name: &str,
        scopes: BTreeSet<Scope>,
        expires_at_unix_ms: Option<i64>,
    ) -> Result<IssuedToken> {
        validate_name("token", name)?;
        if scopes.is_empty() {
            return Err(GitGitError::IdentityInvalid(
                "a token needs at least one scope".to_string(),
            ));
        }
        let now = now_unix_ms();
        if expires_at_unix_ms.is_some_and(|at| at <= now) {
            return Err(GitGitError::IdentityInvalid(
                "the expiry is already in the past".to_string(),
            ));
        }
        let secret = format!(
            "{TOKEN_PREFIX}{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let token = Token {
            id: uuid::Uuid::new_v4().simple().to_string(),
            user: user.to_string(),
            name: name.to_string(),
            scopes,
            sha256: digest(&secret),
            created_at_unix_ms: now,
            expires_at_unix_ms,
        };
        let detail = format!(
            "id={} name={name} scopes={}",
            token.id,
            token
                .scopes
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(",")
        );
        let stored = token.clone();
        self.change(actor, "token.issue", user, detail, |d| {
            if !d.users.contains_key(user) {
                return Err(missing("user", user));
            }
            if d.tokens.iter().any(|t| t.user == user && t.name == name) {
                return Err(exists("token", name));
            }
            d.tokens.push(stored);
            Ok(())
        })?;
        Ok(IssuedToken { token, secret })
    }

    /// Revoke one token of `user`, by id or by name.
    pub fn revoke_token(&self, actor: &str, user: &str, id_or_name: &str) -> Result<()> {
        let detail = format!("token={id_or_name}");
        self.change(actor, "token.revoke", user, detail, |d| {
            let before = d.tokens.len();
            d.tokens
                .retain(|t| t.user != user || (t.id != id_or_name && t.name != id_or_name));
            if d.tokens.len() == before {
                return Err(missing("token", id_or_name));
            }
            Ok(())
        })
    }

    // ─── Teams ────────────────────────────────────────────────────────

    pub fn add_team(&self, actor: &str, team: &str) -> Result<()> {
        validate_name("team", team)?;
        self.change(actor, "team.add", team, String::new(), |d| {
            if d.teams.contains_key(team) {
                return Err(exists("team", team));
            }
            d.teams.insert(team.to_string(), BTreeSet::new());
            Ok(())
        })
    }

    /// Remove a team and every role granted to it.
    pub fn remove_team(&self, actor: &str, team: &str) -> Result<()> {
        self.change(actor, "team.remove", team, String::new(), |d| {
            d.teams.remove(team).ok_or_else(|| missing("team", team))?;
            for access in d.repos.values_mut() {
                access.teams.remove(team);
            }
            Ok(())
        })
    }

    pub fn set_team_member(
        &self,
        actor: &str,
        team: &str,
        user: &str,
        present: bool,
    ) -> Result<()> {
        let action = if present {
            "team.member.add"
        } else {
            "team.member.remove"
        };
        self.change(actor, action, team, format!("user={user}"), |d| {
            if present && !d.users.contains_key(user) {
                return Err(missing("user", user));
            }
            let members = d.teams.get_mut(team).ok_or_else(|| missing("team", team))?;
            if present {
                members.insert(user.to_string());
            } else if !members.remove(user) {
                return Err(missing("team member", user));
            }
            Ok(())
        })
    }

    // ─── Repositories ─────────────────────────────────────────────────

    /// Start a **new** repository with a clean record.
    ///
    /// Replaces whatever an earlier repository of the same name left
    /// behind, so its old members do not get into the new one.
    pub fn register_repo(&self, actor: &str, repo: &str, owner: Option<&str>) -> Result<()> {
        validate_repo_name(repo)?;
        let detail = owner.map(|o| format!("owner={o}")).unwrap_or_default();
        self.change(actor, "repo.create", repo, detail, |d| {
            let mut access = RepoAccess::default();
            if let Some(owner) = owner {
                if !d.users.contains_key(owner) {
                    return Err(missing("user", owner));
                }
                access.users.insert(owner.to_string(), Role::Owner);
            }
            d.repos.insert(repo.to_string(), access);
            Ok(())
        })
    }

    pub fn set_visibility(&self, actor: &str, repo: &str, visibility: Visibility) -> Result<()> {
        validate_repo_name(repo)?;
        let detail = visibility.as_str().to_string();
        self.change(actor, "repo.visibility", repo, detail, |d| {
            d.repos.entry(repo.to_string()).or_default().visibility = visibility;
            Ok(())
        })
    }

    /// Grant (`Some`) or remove (`None`) a role.
    ///
    /// The ceiling is checked **inside** the lock, against the document
    /// being changed: the caller's own role may have been lowered between
    /// their request arriving and this running.
    pub fn set_member(
        &self,
        who: &Principal,
        repo: &str,
        kind: SubjectKind,
        subject: &str,
        role: Option<Role>,
    ) -> Result<()> {
        validate_repo_name(repo)?;
        let detail = format!(
            "{}={subject} role={}",
            kind.as_str(),
            role.map_or("none", Role::as_str)
        );
        self.change(who.name(), "repo.member", repo, detail, |d| {
            let ceiling = d.effective_role(who, repo);
            if !ceiling.is_some_and(|c| c >= Role::Maintainer) {
                return Err(GitGitError::Forbidden(
                    "managing members needs the maintainer role".to_string(),
                ));
            }
            let known = match kind {
                SubjectKind::User => d.users.contains_key(subject),
                SubjectKind::Team => d.teams.contains_key(subject),
            };
            if role.is_some() && !known {
                return Err(missing(kind.as_str(), subject));
            }
            let access = d.repos.entry(repo.to_string()).or_default();
            let members = match kind {
                SubjectKind::User => &mut access.users,
                SubjectKind::Team => &mut access.teams,
            };
            let current = members.get(subject).copied();
            if role.max(current) > ceiling {
                return Err(GitGitError::Forbidden(
                    "a role above your own cannot be granted, changed or removed".to_string(),
                ));
            }
            match role {
                Some(role) => {
                    members.insert(subject.to_string(), role);
                }
                None => {
                    members
                        .remove(subject)
                        .ok_or_else(|| missing("member", subject))?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const ROOT: &str = "admin";

    fn store(label: &str) -> IdentityStore {
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-identity-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        IdentityStore::for_repos_dir(&dir)
    }

    fn with_users(label: &str, names: &[&str]) -> IdentityStore {
        let s = store(label);
        for n in names {
            s.add_user(ROOT, ROOT, n, UserKind::Human, false).unwrap();
        }
        s
    }

    fn root() -> Principal {
        Principal::Root { name: ROOT.into() }
    }

    fn acting(name: &str) -> Principal {
        Principal::User {
            name: name.into(),
            admin: false,
            scopes: Scope::ALL.into(),
        }
    }

    #[test]
    fn a_token_authenticates_until_it_is_revoked_and_the_other_one_still_does() {
        let s = with_users("revoke", &["alice"]);
        let issue = |name: &str| {
            s.issue_token(ROOT, "alice", name, [Scope::Api].into(), None)
                .unwrap()
        };
        let (a, b) = (issue("laptop"), issue("ci"));
        let auth = |secret: &str| {
            s.load()
                .unwrap()
                .authenticate(Some("alice"), secret, now_unix_ms())
        };
        assert!(auth(&a.secret).is_some() && auth(&b.secret).is_some());
        s.revoke_token(ROOT, "alice", &a.token.id).unwrap();
        assert!(auth(&a.secret).is_none());
        assert!(auth(&b.secret).is_some());
    }

    #[test]
    fn the_secret_is_never_written_to_disk() {
        let s = with_users("secret", &["alice"]);
        let t = s
            .issue_token(ROOT, "alice", "laptop", [Scope::Api].into(), None)
            .unwrap();
        for file in [s.document(), s.audit_log()] {
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(!text.contains(&t.secret), "leaked in {}", file.display());
        }
    }

    #[test]
    fn expiry_a_wrong_owner_and_a_disabled_user_each_stop_a_token() {
        let s = with_users("stop", &["alice", "bob"]);
        let later = now_unix_ms() + 60_000;
        let t = s
            .issue_token(ROOT, "alice", "t", [Scope::Api].into(), Some(later))
            .unwrap();
        let d = s.load().unwrap();
        assert!(d
            .authenticate(Some("alice"), &t.secret, later - 1)
            .is_some());
        assert!(d.authenticate(None, &t.secret, later - 1).is_some());
        assert!(d.authenticate(Some("alice"), &t.secret, later).is_none());
        assert!(d.authenticate(Some("bob"), &t.secret, later - 1).is_none());
        s.update_user(ROOT, "alice", None, Some(true)).unwrap();
        let d = s.load().unwrap();
        assert!(d
            .authenticate(Some("alice"), &t.secret, later - 1)
            .is_none());
    }

    #[test]
    fn a_recreated_user_inherits_nothing() {
        let s = with_users("recreate", &["alice"]);
        s.add_team(ROOT, "core").unwrap();
        s.set_team_member(ROOT, "core", "alice", true).unwrap();
        s.set_member(
            &root(),
            "demo",
            SubjectKind::User,
            "alice",
            Some(Role::Owner),
        )
        .unwrap();
        let t = s
            .issue_token(ROOT, "alice", "t", [Scope::Api].into(), None)
            .unwrap();
        s.remove_user(ROOT, "alice").unwrap();
        s.add_user(ROOT, ROOT, "alice", UserKind::Human, false)
            .unwrap();
        let d = s.load().unwrap();
        assert_eq!(d.member_role("demo", "alice"), None);
        assert!(d.teams["core"].is_empty());
        assert!(d.authenticate(Some("alice"), &t.secret, 0).is_none());
    }

    #[test]
    fn a_recreated_repository_does_not_let_the_old_members_in() {
        let s = with_users("rerepo", &["alice", "bob"]);
        s.register_repo(ROOT, "demo", Some("alice")).unwrap();
        s.set_visibility(ROOT, "demo", Visibility::Public).unwrap();
        s.register_repo(ROOT, "demo", Some("bob")).unwrap();
        let d = s.load().unwrap();
        assert_eq!(d.member_role("demo", "alice"), None);
        assert_eq!(d.member_role("demo", "bob"), Some(Role::Owner));
        assert_eq!(d.visibility("demo"), Visibility::Private);
    }

    #[test]
    fn a_maintainer_cannot_grant_change_or_remove_a_role_above_their_own() {
        let s = with_users("ceiling", &["own", "maint", "dev"]);
        s.register_repo(ROOT, "demo", Some("own")).unwrap();
        let set = |who: &str, subject: &str, role: Option<Role>| {
            s.set_member(&acting(who), "demo", SubjectKind::User, subject, role)
        };
        set("own", "maint", Some(Role::Maintainer)).unwrap();
        set("maint", "dev", Some(Role::Developer)).unwrap();

        for refused in [
            set("maint", "maint", Some(Role::Owner)),
            set("maint", "own", Some(Role::Guest)),
            set("maint", "own", None),
            set("dev", "dev", Some(Role::Developer)),
        ] {
            assert!(matches!(refused, Err(GitGitError::Forbidden(_))));
        }
        let d = s.load().unwrap();
        assert_eq!(d.member_role("demo", "own"), Some(Role::Owner));
        assert_eq!(d.member_role("demo", "maint"), Some(Role::Maintainer));
    }

    #[test]
    fn names_that_could_be_confused_are_refused() {
        let s = store("names");
        for bad in ["", "Alice", "a b", "a:b", "a/b", "-x", ".x", "管理员"] {
            assert!(
                s.add_user(ROOT, ROOT, bad, UserKind::Human, false).is_err(),
                "{bad:?}"
            );
        }
        // The bootstrap administrator's name, whatever its case.
        assert!(s
            .add_user(ROOT, "Admin", "admin", UserKind::Human, false)
            .is_err());
    }

    #[test]
    fn a_damaged_document_is_an_error_and_is_not_overwritten() {
        let s = with_users("damaged", &["alice"]);
        std::fs::write(s.document(), b"{ not json").unwrap();
        assert!(s.load().is_err());
        assert!(s
            .add_user(ROOT, ROOT, "bob", UserKind::Human, false)
            .is_err());
        assert_eq!(std::fs::read(s.document()).unwrap(), b"{ not json");

        std::fs::write(s.document(), br#"{"version": 99}"#).unwrap();
        assert!(s.load().is_err(), "a newer format must not be guessed at");
    }

    #[test]
    fn every_change_is_audited_and_a_refused_one_is_not() {
        let s = with_users("audit", &["alice"]);
        assert!(s
            .add_user(ROOT, ROOT, "alice", UserKind::Human, false)
            .is_err());
        s.audit("alice", "repo.push", "demo", "").unwrap();
        let entries = s.audit_entries(10).unwrap();
        let actions: Vec<_> = entries.iter().map(|e| e.action.as_str()).collect();
        assert_eq!(actions, ["repo.push", "user.add"]);
        assert_eq!(s.audit_entries(1).unwrap().len(), 1);
    }

    #[test]
    fn concurrent_changes_do_not_lose_each_other() {
        let s = store("concurrent");
        std::thread::scope(|scope| {
            for i in 0..8 {
                let s = s.clone();
                scope.spawn(move || {
                    s.add_user(ROOT, ROOT, &format!("u{i}"), UserKind::Human, false)
                        .unwrap();
                });
            }
        });
        assert_eq!(s.load().unwrap().users.len(), 8);
        assert_eq!(s.audit_entries(100).unwrap().len(), 8);
    }
}
