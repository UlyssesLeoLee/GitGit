//! `gitgit lfs …` — what the large files of a repository take up.

use std::time::Duration;

use clap::Subcommand;

use crate::config::Config;
use crate::error::{GitGitError, Result};
use crate::project::git::Git;
use crate::project::ProjectStore;

/// `gitgit lfs …`.
#[derive(Debug, Clone, Subcommand)]
pub enum LfsCommand {
    /// How many large files a repository keeps, and their total size.
    Usage { repo: String },
    /// Find stored files that no commit refers to.
    Prune {
        repo: String,
        /// Leave files stored within this many hours: their push may still
        /// be on its way.
        #[arg(long, default_value_t = 24)]
        older_than_hours: u64,
        /// Delete them. Without this they are only counted.
        #[arg(long)]
        delete: bool,
    },
}

/// Run one and return the line to print.
pub fn run(config: &Config, command: LfsCommand) -> Result<String> {
    let open = |name: &str| {
        let path = config.repo_path(name)?;
        if !path.join("HEAD").is_file() {
            return Err(GitGitError::NotFound(format!("repository `{name}`")));
        }
        let repo = name.strip_suffix(".git").unwrap_or(name);
        let store = ProjectStore::for_repos_dir(&config.repos_dir);
        let lfs = store.lfs(repo)?;
        Ok((Git::open(&path)?, lfs, store, repo.to_string()))
    };
    Ok(match command {
        LfsCommand::Usage { repo } => {
            let used = open(&repo)?.1.usage()?;
            format!("{} files, {} bytes", used.objects, used.bytes)
        }
        LfsCommand::Prune {
            repo,
            older_than_hours,
            delete,
        } => {
            let (git, store, projects, name) = open(&repo)?;
            let _no_pushes = match delete {
                true => Some(projects.no_pushes(&name)?),
                false => None,
            };
            let age = Duration::from_secs(older_than_hours.saturating_mul(3600));
            let found = store.prune(&git, age, delete)?;
            let (did, hint) = if delete {
                ("deleted", "")
            } else {
                ("unused", " (pass --delete to remove them)")
            };
            format!("{} files, {} bytes {did}{hint}", found.objects, found.bytes)
        }
    })
}
