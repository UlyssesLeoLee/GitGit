//! The command line for C1: `gitgit protect`.
//!
//! Like the identity commands, it edits the store the server reads and
//! acts as an administrator.

use clap::Subcommand;

use super::rules::{Allowed, ProtectedBranch, ProtectedTag};
use super::ProjectStore;
use crate::config::Config;
use crate::error::{GitGitError, Result};
use crate::identity::{IdentityStore, Role};

const ACTOR: &str = "(cli)";

#[derive(Debug, Subcommand)]
pub enum ProtectCommand {
    /// Show a repository's protected branches and tags.
    List { repo: String },
    /// Protect a branch, or every branch a pattern matches (`release/*`).
    Branch {
        repo: String,
        pattern: String,
        /// Who may push: developer, maintainer, owner or none. Users and
        /// teams that were named for the rule stay.
        #[arg(long, default_value = "maintainer", value_parser = parse_level)]
        push: Level,
        /// Who may merge a merge request into it.
        #[arg(long, default_value = "maintainer", value_parser = parse_level)]
        merge: Level,
        #[arg(long)]
        allow_force_push: bool,
        /// Changes need the approval of the owners in CODEOWNERS.
        #[arg(long)]
        code_owners: bool,
    },
    /// Protect a tag, or every tag a pattern matches.
    Tag {
        repo: String,
        pattern: String,
        /// Who may create it: developer, maintainer, owner or none.
        #[arg(long, default_value = "maintainer", value_parser = parse_level)]
        create: Level,
    },
    /// Remove the rule with exactly this pattern.
    Remove {
        repo: String,
        pattern: String,
        /// A tag rule, not a branch rule.
        #[arg(long)]
        tag: bool,
    },
}

/// A role, or no one.
#[derive(Debug, Clone, Copy)]
pub struct Level(Option<Role>);

fn parse_level(raw: &str) -> std::result::Result<Level, String> {
    if raw == "none" {
        return Ok(Level(None));
    }
    Role::parse(raw)
        .filter(|r| *r >= Role::Developer)
        .map(|r| Level(Some(r)))
        .ok_or_else(|| "expected one of: developer, maintainer, owner, none".to_string())
}

fn show(allowed: &Allowed) -> String {
    let mut out = vec![allowed.role.map_or("none", Role::as_str).to_string()];
    out.extend(allowed.users.iter().map(|u| format!("user:{u}")));
    out.extend(allowed.teams.iter().map(|t| format!("team:{t}")));
    out.join("+")
}

pub fn run_protect(
    store: &ProjectStore,
    identity: &IdentityStore,
    config: &Config,
    command: ProtectCommand,
) -> Result<String> {
    let repo = match &command {
        ProtectCommand::List { repo }
        | ProtectCommand::Branch { repo, .. }
        | ProtectCommand::Tag { repo, .. }
        | ProtectCommand::Remove { repo, .. } => {
            repo.strip_suffix(".git").unwrap_or(repo).to_string()
        }
    };
    if !config.repo_path(&repo)?.join("HEAD").is_file() {
        return Err(GitGitError::NotFound(format!("repository `{repo}`")));
    }
    let edit = |what: String, f: &mut dyn FnMut(&mut super::rules::Settings) -> Result<()>| {
        store.update_settings(identity, ACTOR, &repo, None, &what, f)
    };
    match command {
        ProtectCommand::List { .. } => {
            let s = store.settings(&repo)?;
            let mut out: Vec<String> = Vec::new();
            for b in &s.protected_branches {
                out.push(format!(
                    "branch {}\tpush={} merge={} force_push={} code_owners={}",
                    b.pattern,
                    show(&b.push),
                    show(&b.merge),
                    b.allow_force_push,
                    b.code_owner_approval
                ));
            }
            for t in &s.protected_tags {
                out.push(format!("tag {}\tcreate={}", t.pattern, show(&t.create)));
            }
            if out.is_empty() {
                out.push("(nothing is protected)".to_string());
            }
            Ok(out.join("\n"))
        }
        ProtectCommand::Branch {
            pattern,
            push,
            merge,
            allow_force_push,
            code_owners,
            ..
        } => {
            edit(format!("protect branch {pattern}"), &mut |s| {
                let rules = &mut s.protected_branches;
                let old = rules.iter().position(|r| r.pattern == pattern);
                let mut rule = old.map(|i| rules.remove(i)).unwrap_or(ProtectedBranch {
                    pattern: pattern.clone(),
                    push: Allowed::default(),
                    merge: Allowed::default(),
                    allow_force_push: false,
                    code_owner_approval: false,
                });
                rule.push.role = push.0;
                rule.merge.role = merge.0;
                rule.allow_force_push = allow_force_push;
                rule.code_owner_approval = code_owners;
                rules.push(rule);
                Ok(())
            })?;
            Ok(format!("protected branch {pattern}"))
        }
        ProtectCommand::Tag {
            pattern, create, ..
        } => {
            edit(format!("protect tag {pattern}"), &mut |s| {
                let rules = &mut s.protected_tags;
                let old = rules.iter().position(|r| r.pattern == pattern);
                let mut rule = old.map(|i| rules.remove(i)).unwrap_or(ProtectedTag {
                    pattern: pattern.clone(),
                    create: Allowed::default(),
                });
                rule.create.role = create.0;
                rules.push(rule);
                Ok(())
            })?;
            Ok(format!("protected tag {pattern}"))
        }
        ProtectCommand::Remove { pattern, tag, .. } => {
            edit(format!("unprotect {pattern}"), &mut |s| {
                let before = s.protected_branches.len() + s.protected_tags.len();
                if tag {
                    s.protected_tags.retain(|r| r.pattern != pattern);
                } else {
                    s.protected_branches.retain(|r| r.pattern != pattern);
                }
                if s.protected_branches.len() + s.protected_tags.len() == before {
                    return Err(GitGitError::NotFound(format!("a rule for `{pattern}`")));
                }
                Ok(())
            })?;
            Ok(format!("removed the rule for {pattern}"))
        }
    }
}
