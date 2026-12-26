//! The command line for C0: `gitgit user | token | team | access | audit`.
//!
//! It edits the same store the server reads, so a change made here applies
//! to a running server's next request. Whoever can run it can already read
//! and write the repositories directory, so it acts as an administrator.

use std::collections::BTreeSet;

use clap::Subcommand;

use super::{
    now_unix_ms, IdentityStore, Principal, Role, Scope, SubjectKind, UserKind, Visibility,
};
use crate::config::Config;
use crate::error::{GitGitError, Result};

/// The actor in the audit log for changes made on the command line.
const ACTOR: &str = "(cli)";

#[derive(Debug, Subcommand)]
pub enum UserCommand {
    /// Create a user.
    Add {
        name: String,
        /// A machine rather than a person.
        #[arg(long)]
        service: bool,
        /// May administer the whole server.
        #[arg(long)]
        admin: bool,
    },
    /// List users.
    List,
    /// Stop a user from signing in, and keep their memberships.
    Disable { name: String },
    /// Let a disabled user sign in again.
    Enable { name: String },
    /// Delete a user with their tokens, memberships and roles.
    Remove { name: String },
}

#[derive(Debug, Subcommand)]
pub enum TokenCommand {
    /// Create an access token and print it. It is never shown again.
    Create {
        user: String,
        /// A label, unique per user.
        name: String,
        /// Comma-separated: read_repository, write_repository, read_api, api.
        #[arg(long, value_delimiter = ',', required = true, value_parser = parse_scope)]
        scopes: Vec<Scope>,
        /// Days until it stops working. Without it the token does not expire.
        #[arg(long)]
        expires_in_days: Option<u16>,
    },
    /// List a user's tokens.
    List { user: String },
    /// Revoke one token, by id or by name.
    Revoke { user: String, token: String },
}

#[derive(Debug, Subcommand)]
pub enum TeamCommand {
    /// Create a team.
    Add { team: String },
    /// List teams and their members.
    List,
    /// Delete a team and every role granted to it.
    Remove { team: String },
    /// Put a user in a team.
    AddMember { team: String, user: String },
    /// Take a user out of a team.
    RemoveMember { team: String, user: String },
}

#[derive(Debug, Subcommand)]
pub enum AccessCommand {
    /// Show a repository's visibility and members.
    Show { repo: String },
    /// Set who can read it without being a member: private, internal, public.
    Visibility {
        repo: String,
        #[arg(value_parser = parse_visibility)]
        visibility: Visibility,
    },
    /// Grant a role: guest, reporter, developer, maintainer, owner.
    Grant {
        repo: String,
        /// The user, or the team with `--team`.
        subject: String,
        #[arg(value_parser = parse_role)]
        role: Role,
        #[arg(long)]
        team: bool,
    },
    /// Take a role away.
    Revoke {
        repo: String,
        subject: String,
        #[arg(long)]
        team: bool,
    },
}

fn parse_scope(raw: &str) -> std::result::Result<Scope, String> {
    Scope::parse(raw).ok_or_else(|| expected(Scope::ALL.map(Scope::as_str)))
}

fn parse_role(raw: &str) -> std::result::Result<Role, String> {
    Role::parse(raw).ok_or_else(|| expected(Role::ALL.map(Role::as_str)))
}

fn parse_visibility(raw: &str) -> std::result::Result<Visibility, String> {
    Visibility::parse(raw).ok_or_else(|| expected(["private", "internal", "public"]))
}

fn expected<const N: usize>(values: [&str; N]) -> String {
    format!("expected one of: {}", values.join(", "))
}

/// Every command returns the text to print, so a test can read it.
type Output = Result<String>;

fn lines(rows: Vec<String>, empty: &str) -> String {
    if rows.is_empty() {
        empty.to_string()
    } else {
        rows.join("\n")
    }
}

pub fn run_user(store: &IdentityStore, reserved: &str, command: UserCommand) -> Output {
    match command {
        UserCommand::Add {
            name,
            service,
            admin,
        } => {
            let kind = if service {
                UserKind::Service
            } else {
                UserKind::Human
            };
            store.add_user(ACTOR, reserved, &name, kind, admin)?;
            Ok(format!("added user {name}"))
        }
        UserCommand::List => {
            let rows = store.load()?.users.into_iter().map(|(name, u)| {
                let mut row = name;
                for (on, label) in [
                    (u.kind == UserKind::Service, "service"),
                    (u.admin, "admin"),
                    (u.disabled, "disabled"),
                ] {
                    if on {
                        row.push(' ');
                        row.push_str(label);
                    }
                }
                row
            });
            Ok(lines(rows.collect(), "(no users)"))
        }
        UserCommand::Disable { name } => {
            store.update_user(ACTOR, &name, None, Some(true))?;
            Ok(format!("disabled user {name}"))
        }
        UserCommand::Enable { name } => {
            store.update_user(ACTOR, &name, None, Some(false))?;
            Ok(format!("enabled user {name}"))
        }
        UserCommand::Remove { name } => {
            store.remove_user(ACTOR, &name)?;
            Ok(format!("removed user {name}"))
        }
    }
}

pub fn run_token(store: &IdentityStore, command: TokenCommand) -> Output {
    match command {
        TokenCommand::Create {
            user,
            name,
            scopes,
            expires_in_days,
        } => {
            let expires =
                expires_in_days.map(|days| now_unix_ms() + i64::from(days) * 24 * 60 * 60 * 1000);
            let scopes: BTreeSet<Scope> = scopes.into_iter().collect();
            // Only the secret, so that a script can capture it.
            Ok(store
                .issue_token(ACTOR, &user, &name, scopes, expires)?
                .secret)
        }
        TokenCommand::List { user } => {
            let directory = store.load()?;
            if !directory.users.contains_key(&user) {
                return Err(GitGitError::IdentityNotFound(format!("user `{user}`")));
            }
            let rows = directory.tokens.iter().filter(|t| t.user == user).map(|t| {
                let scopes: Vec<_> = t.scopes.iter().map(|s| s.as_str()).collect();
                let expired = t.expires_at_unix_ms.is_some_and(|at| at <= now_unix_ms());
                format!(
                    "{} {} {}{}",
                    t.id,
                    t.name,
                    scopes.join(","),
                    if expired { " expired" } else { "" }
                )
            });
            Ok(lines(rows.collect(), "(no tokens)"))
        }
        TokenCommand::Revoke { user, token } => {
            store.revoke_token(ACTOR, &user, &token)?;
            Ok(format!("revoked token {token} of {user}"))
        }
    }
}

pub fn run_team(store: &IdentityStore, command: TeamCommand) -> Output {
    match command {
        TeamCommand::Add { team } => {
            store.add_team(ACTOR, &team)?;
            Ok(format!("added team {team}"))
        }
        TeamCommand::List => {
            let rows = store.load()?.teams.into_iter().map(|(team, members)| {
                let members: Vec<_> = members.into_iter().collect();
                format!("{team}: {}", members.join(", "))
            });
            Ok(lines(rows.collect(), "(no teams)"))
        }
        TeamCommand::Remove { team } => {
            store.remove_team(ACTOR, &team)?;
            Ok(format!("removed team {team}"))
        }
        TeamCommand::AddMember { team, user } => {
            store.set_team_member(ACTOR, &team, &user, true)?;
            Ok(format!("added {user} to {team}"))
        }
        TeamCommand::RemoveMember { team, user } => {
            store.set_team_member(ACTOR, &team, &user, false)?;
            Ok(format!("removed {user} from {team}"))
        }
    }
}

pub fn run_access(store: &IdentityStore, config: &Config, command: AccessCommand) -> Output {
    let (AccessCommand::Show { repo }
    | AccessCommand::Visibility { repo, .. }
    | AccessCommand::Grant { repo, .. }
    | AccessCommand::Revoke { repo, .. }) = &command;
    let repo = repo.strip_suffix(".git").unwrap_or(repo).to_string();
    // A typo must not leave settings waiting for a repository that does
    // not exist yet.
    if !config.repo_path(&repo)?.join("HEAD").is_file() {
        return Err(GitGitError::IdentityNotFound(format!(
            "repository `{repo}`"
        )));
    }
    let who = Principal::Root { name: ACTOR.into() };
    let kind = |team| {
        if team {
            SubjectKind::Team
        } else {
            SubjectKind::User
        }
    };
    match command {
        AccessCommand::Show { .. } => {
            let access = store.load()?.repos.remove(&repo).unwrap_or_default();
            let mut rows = vec![format!("visibility: {}", access.visibility.as_str())];
            for (kind, members) in [("user", access.users), ("team", access.teams)] {
                for (name, role) in members {
                    rows.push(format!("{kind} {name}: {}", role.as_str()));
                }
            }
            Ok(rows.join("\n"))
        }
        AccessCommand::Visibility { visibility, .. } => {
            store.set_visibility(ACTOR, &repo, visibility)?;
            Ok(format!("{repo} is now {}", visibility.as_str()))
        }
        AccessCommand::Grant {
            subject,
            role,
            team,
            ..
        } => {
            store.set_member(&who, &repo, kind(team), &subject, Some(role))?;
            Ok(format!("{subject} is now {} in {repo}", role.as_str()))
        }
        AccessCommand::Revoke { subject, team, .. } => {
            store.set_member(&who, &repo, kind(team), &subject, None)?;
            Ok(format!("{subject} has no role in {repo}"))
        }
    }
}

pub fn run_audit(store: &IdentityStore, limit: usize) -> Output {
    let rows = store.audit_entries(limit)?.into_iter().map(|e| {
        format!(
            "{} {} {} {} {}",
            e.at_unix_ms, e.actor, e.action, e.target, e.detail
        )
        .trim_end()
        .to_string()
    });
    Ok(lines(rows.collect(), "(no audit entries)"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command};
    use clap::Parser;

    /// Parse a real command line and run it.
    fn run(config: &Config, args: &[&str]) -> Output {
        let store = IdentityStore::for_repos_dir(&config.repos_dir);
        let argv = ["gitgit"].iter().chain(args);
        match Cli::try_parse_from(argv).unwrap().command {
            Command::User(c) => run_user(&store, "admin", c),
            Command::Token(c) => run_token(&store, c),
            Command::Team(c) => run_team(&store, c),
            Command::Access(c) => run_access(&store, config, c),
            Command::Audit { limit } => run_audit(&store, limit),
            other => panic!("not an identity command: {other:?}"),
        }
    }

    #[test]
    fn the_command_line_sets_up_a_user_who_can_push() {
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-idcli-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(dir.join("demo.git")).unwrap();
        std::fs::write(dir.join("demo.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let config = Config::new("127.0.0.1:0", dir.clone(), dir.join("vault"));

        run(&config, &["user", "add", "alice"]).unwrap();
        run(&config, &["team", "add", "core"]).unwrap();
        run(&config, &["team", "add-member", "core", "alice"]).unwrap();
        run(
            &config,
            &["access", "grant", "demo", "core", "developer", "--team"],
        )
        .unwrap();
        let secret = run(
            &config,
            &[
                "token",
                "create",
                "alice",
                "laptop",
                "--scopes",
                "write_repository,read_api",
            ],
        )
        .unwrap();

        let directory = IdentityStore::for_repos_dir(&dir).load().unwrap();
        let who = directory
            .authenticate(Some("alice"), &secret, now_unix_ms())
            .unwrap();
        assert_eq!(
            directory.decide(&who, "demo", Role::Developer, Scope::WriteRepository),
            super::super::Decision::Allow
        );
        assert_eq!(
            run(&config, &["access", "show", "demo.git"]).unwrap(),
            "visibility: private\nteam core: developer"
        );
        assert!(!run(&config, &["token", "list", "alice"])
            .unwrap()
            .contains(&secret));
        assert!(!run(&config, &["audit"]).unwrap().contains(&secret));

        // A misspelt repository is an error, not a setting for later.
        assert!(run(&config, &["access", "visibility", "dmeo", "public"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_role_or_scope_is_refused_and_the_valid_ones_are_named() {
        for (args, valid) in [
            (vec!["access", "grant", "demo", "a", "god"], "maintainer"),
            (
                vec!["token", "create", "a", "t", "--scopes", "all"],
                "read_api",
            ),
        ] {
            let argv = ["gitgit"].into_iter().chain(args);
            let err = Cli::try_parse_from(argv).unwrap_err().to_string();
            assert!(err.contains(valid), "{err}");
        }
    }
}
