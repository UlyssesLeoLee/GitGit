//! What an identity is: users, tokens, teams, roles and visibility.
//!
//! Pure data and pure decisions. Nothing here touches the disk or the
//! network, so every rule in ADR-0031 §2 can be tested as a function.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// What a member may do in one repository. **Ordered**: a higher role
/// includes everything a lower one may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Knows the repository exists; may not read its code.
    Guest,
    /// May read the code.
    Reporter,
    /// May push.
    Developer,
    /// May manage members.
    Maintainer,
    /// May change the visibility.
    Owner,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Guest,
        Role::Reporter,
        Role::Developer,
        Role::Maintainer,
        Role::Owner,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Guest => "guest",
            Role::Reporter => "reporter",
            Role::Developer => "developer",
            Role::Maintainer => "maintainer",
            Role::Owner => "owner",
        }
    }

    pub fn parse(raw: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.as_str() == raw)
    }
}

/// Who may read a repository without being a member. Never grants a write.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    /// Members only. Also what an **unregistered** repository is.
    #[default]
    Private,
    /// Every signed-in user.
    Internal,
    /// Everyone, signed in or not.
    Public,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Visibility::Private => "private",
            Visibility::Internal => "internal",
            Visibility::Public => "public",
        }
    }

    pub fn parse(raw: &str) -> Option<Visibility> {
        [
            Visibility::Private,
            Visibility::Internal,
            Visibility::Public,
        ]
        .into_iter()
        .find(|v| v.as_str() == raw)
    }
}

/// What a token may be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Fetch over Git.
    ReadRepository,
    /// Fetch and push over Git.
    WriteRepository,
    /// Read the REST API.
    ReadApi,
    /// Read and write the REST API.
    Api,
}

impl Scope {
    pub const ALL: [Scope; 4] = [
        Scope::ReadRepository,
        Scope::WriteRepository,
        Scope::ReadApi,
        Scope::Api,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Scope::ReadRepository => "read_repository",
            Scope::WriteRepository => "write_repository",
            Scope::ReadApi => "read_api",
            Scope::Api => "api",
        }
    }

    pub fn parse(raw: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|s| s.as_str() == raw)
    }

    /// Whether holding `self` is enough where `needed` is asked for.
    pub fn covers(self, needed: Scope) -> bool {
        self == needed
            || matches!(
                (self, needed),
                (Scope::WriteRepository, Scope::ReadRepository) | (Scope::Api, Scope::ReadApi)
            )
    }
}

/// A person or a machine. Both authenticate the same way; the
/// distinction exists so an audit can tell them apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserKind {
    #[default]
    Human,
    Service,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    #[serde(default)]
    pub kind: UserKind,
    #[serde(default)]
    pub admin: bool,
    /// A disabled user keeps their memberships but cannot authenticate.
    #[serde(default)]
    pub disabled: bool,
    pub created_at_unix_ms: i64,
}

/// One access token. The secret is **not** here: only its digest is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub id: String,
    pub user: String,
    pub name: String,
    pub scopes: BTreeSet<Scope>,
    pub sha256: String,
    pub created_at_unix_ms: i64,
    #[serde(default)]
    pub expires_at_unix_ms: Option<i64>,
}

/// Who a role is granted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubjectKind {
    User,
    Team,
}

impl SubjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SubjectKind::User => "user",
            SubjectKind::Team => "team",
        }
    }
}

/// The access settings of one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoAccess {
    #[serde(default)]
    pub visibility: Visibility,
    #[serde(default)]
    pub users: BTreeMap<String, Role>,
    #[serde(default)]
    pub teams: BTreeMap<String, Role>,
}

/// The whole identity document, as it is stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Directory {
    /// Lets a later format be told apart from this one.
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub users: BTreeMap<String, User>,
    #[serde(default)]
    pub tokens: Vec<Token>,
    /// Team name to its members.
    #[serde(default)]
    pub teams: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    pub repos: BTreeMap<String, RepoAccess>,
}

/// Who is making a request, once the credential has been checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    /// No credential was sent. A **bad** credential is never this.
    Anonymous,
    /// The bootstrap administrator from the server's configuration.
    Root { name: String },
    /// A user in the directory, acting through one token.
    User {
        name: String,
        admin: bool,
        scopes: BTreeSet<Scope>,
    },
}

impl Principal {
    /// The name an audit line carries.
    pub fn name(&self) -> &str {
        match self {
            Principal::Anonymous => "(anonymous)",
            Principal::Root { name } | Principal::User { name, .. } => name,
        }
    }

    pub fn is_admin(&self) -> bool {
        match self {
            Principal::Anonymous => false,
            Principal::Root { .. } => true,
            Principal::User { admin, .. } => *admin,
        }
    }

    /// Whether the credential itself may be used for `needed`. The
    /// anonymous caller has no token to limit, so visibility decides.
    pub fn has_scope(&self, needed: Scope) -> bool {
        match self {
            Principal::Anonymous | Principal::Root { .. } => true,
            Principal::User { scopes, .. } => scopes.iter().any(|s| s.covers(needed)),
        }
    }
}

/// The answer to "may they?". Each maps to one HTTP status (ADR-0031 §2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Nobody is signed in and signing in could help.
    Authenticate,
    /// The caller must not learn that the repository exists.
    Hidden,
    /// The caller can see it but may not do this.
    Forbidden,
}

impl Directory {
    /// The highest role `user` holds in `repo`, directly or by team.
    pub fn member_role(&self, repo: &str, user: &str) -> Option<Role> {
        let access = self.repos.get(repo)?;
        let direct = access.users.get(user).copied();
        let by_team = access
            .teams
            .iter()
            .filter(|(team, _)| self.teams.get(*team).is_some_and(|m| m.contains(user)))
            .map(|(_, role)| *role)
            .max();
        direct.max(by_team)
    }

    pub fn visibility(&self, repo: &str) -> Visibility {
        self.repos
            .get(repo)
            .map(|a| a.visibility)
            .unwrap_or_default()
    }

    /// The role `who` acts with in `repo`, visibility included.
    pub fn effective_role(&self, who: &Principal, repo: &str) -> Option<Role> {
        if who.is_admin() {
            return Some(Role::Owner);
        }
        let open_to_them = match self.visibility(repo) {
            Visibility::Public => true,
            Visibility::Internal => !matches!(who, Principal::Anonymous),
            Visibility::Private => false,
        };
        let by_visibility = open_to_them.then_some(Role::Reporter);
        let by_membership = match who {
            Principal::User { name, .. } => self.member_role(repo, name),
            _ => None,
        };
        by_visibility.max(by_membership)
    }

    /// The one place that decides access to a repository.
    pub fn decide(&self, who: &Principal, repo: &str, needed: Role, scope: Scope) -> Decision {
        let role = self.effective_role(who, repo);
        if role.is_some_and(|r| r >= needed) && who.has_scope(scope) {
            return Decision::Allow;
        }
        match (who, role) {
            (Principal::Anonymous, _) => Decision::Authenticate,
            (_, None) => Decision::Hidden,
            (_, Some(_)) => Decision::Forbidden,
        }
    }

    /// The user a token secret belongs to, if it is usable at `now`.
    pub fn authenticate(&self, user: Option<&str>, secret: &str, now: i64) -> Option<Principal> {
        let digest = super::digest(secret);
        let token = self.tokens.iter().find(|t| t.sha256 == digest)?;
        if user.is_some_and(|u| u != token.user) {
            return None;
        }
        if token.expires_at_unix_ms.is_some_and(|at| at <= now) {
            return None;
        }
        let account = self.users.get(&token.user)?;
        if account.disabled {
            return None;
        }
        Some(Principal::User {
            name: token.user.clone(),
            admin: account.admin,
            scopes: token.scopes.clone(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn user(name: &str, scopes: &[Scope]) -> Principal {
        Principal::User {
            name: name.into(),
            admin: false,
            scopes: scopes.iter().copied().collect(),
        }
    }

    fn directory(visibility: Visibility) -> Directory {
        let mut d = Directory::default();
        let mut access = RepoAccess {
            visibility,
            ..Default::default()
        };
        access.users.insert("guest".into(), Role::Guest);
        access.users.insert("dev".into(), Role::Developer);
        access.users.insert("both".into(), Role::Reporter);
        access.teams.insert("core".into(), Role::Maintainer);
        d.repos.insert("demo".into(), access);
        d.teams.insert("core".into(), ["both".to_string()].into());
        d
    }

    #[test]
    fn roles_are_ordered_from_guest_to_owner() {
        let mut sorted = Role::ALL;
        sorted.sort();
        assert_eq!(sorted, Role::ALL);
        assert!(Role::Owner > Role::Maintainer && Role::Reporter > Role::Guest);
    }

    #[test]
    fn an_unregistered_repository_is_private() {
        let d = Directory::default();
        let read = |who: &Principal| d.decide(who, "ghost", Role::Reporter, Scope::ReadRepository);
        assert_eq!(read(&Principal::Anonymous), Decision::Authenticate);
        assert_eq!(read(&user("dev", &Scope::ALL)), Decision::Hidden);
    }

    #[test]
    fn visibility_opens_reads_and_never_writes() {
        let stranger = user("stranger", &Scope::ALL);
        for (visibility, anonymous, signed_in) in [
            (
                Visibility::Private,
                Decision::Authenticate,
                Decision::Hidden,
            ),
            (
                Visibility::Internal,
                Decision::Authenticate,
                Decision::Allow,
            ),
            (Visibility::Public, Decision::Allow, Decision::Allow),
        ] {
            let d = directory(visibility);
            let read =
                |who: &Principal| d.decide(who, "demo", Role::Reporter, Scope::ReadRepository);
            let write =
                |who: &Principal| d.decide(who, "demo", Role::Developer, Scope::WriteRepository);
            assert_eq!(read(&Principal::Anonymous), anonymous, "{visibility:?}");
            assert_eq!(read(&stranger), signed_in, "{visibility:?}");
            assert_eq!(write(&Principal::Anonymous), Decision::Authenticate);
            assert_ne!(write(&stranger), Decision::Allow, "{visibility:?}");
        }
    }

    #[test]
    fn a_guest_sees_the_repository_but_not_the_code() {
        let d = directory(Visibility::Private);
        let guest = user("guest", &Scope::ALL);
        assert_eq!(
            d.decide(&guest, "demo", Role::Guest, Scope::ReadApi),
            Decision::Allow
        );
        assert_eq!(
            d.decide(&guest, "demo", Role::Reporter, Scope::ReadRepository),
            Decision::Forbidden
        );
    }

    #[test]
    fn the_highest_of_direct_and_team_roles_wins() {
        let d = directory(Visibility::Private);
        assert_eq!(d.member_role("demo", "both"), Some(Role::Maintainer));
        assert_eq!(d.member_role("demo", "dev"), Some(Role::Developer));
        assert_eq!(d.member_role("demo", "stranger"), None);
    }

    #[test]
    fn a_token_scope_limits_what_the_role_would_allow() {
        let d = directory(Visibility::Private);
        let reader = user("dev", &[Scope::ReadRepository]);
        assert_eq!(
            d.decide(&reader, "demo", Role::Reporter, Scope::ReadRepository),
            Decision::Allow
        );
        assert_eq!(
            d.decide(&reader, "demo", Role::Developer, Scope::WriteRepository),
            Decision::Forbidden
        );
        // Write covers read, but a Git scope never covers the API.
        let writer = user("dev", &[Scope::WriteRepository]);
        assert!(writer.has_scope(Scope::ReadRepository));
        assert!(!writer.has_scope(Scope::ReadApi));
        assert!(!user("dev", &[Scope::ReadApi]).has_scope(Scope::Api));
    }
}
