//! Running `git` inside a bare repository.
//!
//! Everything here is synchronous: callers that serve HTTP run it on the
//! blocking pool.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{GitGitError, Result};

/// The id git uses for "no object" in a push.
pub const ZERO_ID: &str = "0000000000000000000000000000000000000000";

pub fn is_oid(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// One repository, plus the environment its commands run with.
#[derive(Debug, Clone)]
pub struct Git {
    dir: PathBuf,
    env: Vec<(&'static str, OsString)>,
}

pub struct Output {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Who a commit made by the server is attributed to.
#[derive(Debug, Clone)]
pub struct Ident {
    pub name: String,
    pub email: String,
    /// `@<unix seconds> <zone>`; `None` means now.
    pub date: Option<String>,
}

impl Ident {
    /// Accounts have no address yet (C0), so this one is made up from the
    /// name, on a domain reserved for names that never resolve.
    pub fn of_user(name: &str) -> Self {
        Self {
            name: name.to_string(),
            email: format!("{name}@users.gitgit.invalid"),
            date: None,
        }
    }
}

impl Git {
    pub fn open(dir: &Path) -> Result<Self> {
        Ok(Self {
            // The commands run with another working directory.
            dir: std::path::absolute(dir)?,
            env: Vec::new(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The same repository with new objects going to `objects`, and the
    /// repository's own still readable.
    pub fn quarantined(&self, objects: &Path) -> Result<Self> {
        let mut out = self.clone();
        out.env.push((
            "GIT_OBJECT_DIRECTORY",
            std::path::absolute(objects)?.into_os_string(),
        ));
        out.env.push((
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            self.dir.join("objects").into_os_string(),
        ));
        Ok(out)
    }

    pub fn with_env(&self, key: &'static str, value: impl Into<OsString>) -> Self {
        let mut out = self.clone();
        out.env.push((key, value.into()));
        out
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new("git");
        cmd.args(args).current_dir(&self.dir);
        // Whatever the server was started from must not redirect these.
        for key in [
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_NAMESPACE",
        ] {
            cmd.env_remove(key);
        }
        cmd.env("GIT_DIR", &self.dir)
            // A replaced object would be checked as one thing and served
            // as another.
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C");
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd
    }

    fn failed(args: &[&str], out: &Output) -> GitGitError {
        GitGitError::GitExit {
            cmd: args.first().copied().unwrap_or_default().to_string(),
            status: out.status,
            stderr: out.stderr.trim().to_string(),
        }
    }

    /// Run and return whatever the exit status was.
    pub fn output(&self, args: &[&str], stdin: &[u8]) -> Result<Output> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::piped());
        self.finish(cmd, args, stdin)
    }

    /// Run with a file as standard input, from its current position.
    pub fn run_from_file(&self, args: &[&str], stdin: std::fs::File) -> Result<Vec<u8>> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::from(stdin));
        let out = self.finish(cmd, args, &[])?;
        if out.status != 0 {
            return Err(Self::failed(args, &out));
        }
        Ok(out.stdout)
    }

    fn finish(&self, mut cmd: Command, args: &[&str], stdin: &[u8]) -> Result<Output> {
        let mut child = cmd.spawn().map_err(|source| GitGitError::GitSubprocess {
            cmd: format!("git {}", args.first().copied().unwrap_or_default()),
            source,
        })?;
        let pipe = child.stdin.take();
        // Written from another thread: a child that fills its output
        // before reading all of its input would otherwise block both.
        let out = std::thread::scope(|s| {
            if let Some(mut pipe) = pipe {
                s.spawn(move || {
                    // A child that stops reading early is not an error;
                    // its exit status says what happened.
                    let _ = pipe.write_all(stdin);
                });
            }
            child.wait_with_output()
        })?;
        Ok(Output {
            status: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    pub fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.run_in(args, &[])
    }

    pub fn run_in(&self, args: &[&str], stdin: &[u8]) -> Result<Vec<u8>> {
        let out = self.output(args, stdin)?;
        if out.status != 0 {
            return Err(Self::failed(args, &out));
        }
        Ok(out.stdout)
    }

    /// The trimmed text of a command that prints one value.
    pub fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.run(args)?).trim().to_string())
    }

    /// At most `cap` bytes of a command's output, and whether that was all.
    pub fn run_capped(&self, args: &[&str], cap: u64) -> Result<(Vec<u8>, bool)> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::null()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(|source| GitGitError::GitSubprocess {
            cmd: format!("git {}", args.first().copied().unwrap_or_default()),
            source,
        })?;
        let mut buf = Vec::new();
        if let Some(out) = child.stdout.take() {
            out.take(cap + 1).read_to_end(&mut buf)?;
        }
        if buf.len() as u64 > cap {
            let _ = child.kill();
            let _ = child.wait();
            buf.truncate(cap as usize);
            return Ok((buf, false));
        }
        let status = child.wait()?;
        if !status.success() {
            return Err(GitGitError::GitExit {
                cmd: args.first().copied().unwrap_or_default().to_string(),
                status: status.code().unwrap_or(-1),
                stderr: String::new(),
            });
        }
        Ok((buf, true))
    }

    /// Hand a command's output to `sink` piece by piece.
    pub fn run_to(&self, args: &[&str], mut sink: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::null()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(|source| GitGitError::GitSubprocess {
            cmd: format!("git {}", args.first().copied().unwrap_or_default()),
            source,
        })?;
        let mut copied = Ok(());
        if let Some(mut out) = child.stdout.take() {
            let mut chunk = vec![0u8; 64 * 1024];
            copied = loop {
                match out.read(&mut chunk) {
                    Ok(0) => break Ok(()),
                    Ok(n) => {
                        if let Err(e) = sink(&chunk[..n]) {
                            break Err(e);
                        }
                    }
                    Err(e) => break Err(e.into()),
                }
            };
        }
        // Its output is closed by now, so this does not wait for long.
        let status = child.wait()?;
        copied?;
        if !status.success() {
            return Err(GitGitError::GitExit {
                cmd: args.first().copied().unwrap_or_default().to_string(),
                status: status.code().unwrap_or(-1),
                stderr: String::new(),
            });
        }
        Ok(())
    }

    /// The commit a branch points at.
    pub fn branch(&self, branch: &str) -> Result<Option<String>> {
        crate::git::refs::Refs::open(&self.dir).resolve(&format!("refs/heads/{branch}"))
    }

    /// The branch `HEAD` names, whether or not it has a commit yet.
    pub fn default_branch(&self) -> Result<Option<String>> {
        use crate::git::refs::{Refs, Target};
        Ok(match Refs::open(&self.dir).read_head()? {
            Target::Symbolic(name) => name.strip_prefix("refs/heads/").map(str::to_string),
            _ => None,
        })
    }

    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool> {
        let args = ["merge-base", "--is-ancestor", ancestor, descendant];
        let out = self.output(&args, &[])?;
        match out.status {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(Self::failed(&args, &out)),
        }
    }

    pub fn merge_base(&self, a: &str, b: &str) -> Result<Option<String>> {
        let args = ["merge-base", a, b];
        let out = self.output(&args, &[])?;
        match out.status {
            0 => Ok(Some(
                String::from_utf8_lossy(&out.stdout).trim().to_string(),
            )),
            1 => Ok(None),
            _ => Err(Self::failed(&args, &out)),
        }
    }

    pub fn count(&self, range: &str) -> Result<u64> {
        let text = self.text(&["rev-list", "--count", range])?;
        text.parse()
            .map_err(|_| GitGitError::Http(format!("rev-list --count printed {text:?}")))
    }

    /// Paths that differ between two trees. Renames are two paths.
    pub fn changed_paths(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let raw = self.run(&[
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            from,
            to,
        ])?;
        Ok(split_nul(&raw))
    }

    /// A blob by `<commit>:<path>`, or `None` if it is not there.
    pub fn file_at(&self, commit: &str, path: &str) -> Result<Option<Vec<u8>>> {
        let out = self.output(&["cat-file", "blob", &format!("{commit}:{path}")], &[])?;
        Ok((out.status == 0).then_some(out.stdout))
    }

    pub fn write_blob(&self, content: &[u8]) -> Result<String> {
        let out = self.run_in(&["hash-object", "-w", "--stdin"], content)?;
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    /// Do something with a new index that is removed afterwards.
    pub fn with_index<T>(&self, f: impl FnOnce(&Git) -> Result<T>) -> Result<T> {
        let index = self
            .dir
            .join(format!("gitgit-index-{}", uuid::Uuid::new_v4().simple()));
        let git = self.with_env("GIT_INDEX_FILE", index.clone().into_os_string());
        let result = f(&git);
        let _ = std::fs::remove_file(&index);
        result
    }

    /// `tree` with some files replaced by blobs.
    pub fn tree_with(&self, tree: &str, files: &[(String, String, String)]) -> Result<String> {
        self.with_index(|git| {
            git.run(&["read-tree", tree])?;
            let mut spec = Vec::new();
            for (mode, blob, path) in files {
                spec.extend_from_slice(format!("{mode} {blob}\t{path}\0").as_bytes());
            }
            git.run_in(&["update-index", "-z", "--index-info"], &spec)?;
            git.text(&["write-tree"])
        })
    }

    pub fn commit_tree(
        &self,
        tree: &str,
        parents: &[&str],
        message: &str,
        author: &Ident,
        committer: &Ident,
    ) -> Result<String> {
        let mut git = self
            .with_env("GIT_AUTHOR_NAME", &author.name)
            .with_env("GIT_AUTHOR_EMAIL", &author.email)
            .with_env("GIT_COMMITTER_NAME", &committer.name)
            .with_env("GIT_COMMITTER_EMAIL", &committer.email);
        if let Some(date) = &author.date {
            git = git.with_env("GIT_AUTHOR_DATE", date);
        }
        let mut args = vec!["commit-tree", tree];
        for p in parents {
            args.push("-p");
            args.push(p);
        }
        args.extend(["-F", "-"]);
        let mut message = message.replace("\r\n", "\n");
        if !message.ends_with('\n') {
            message.push('\n');
        }
        let out = git.run_in(&args, message.as_bytes())?;
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    /// Move a reference, only if it is still where the caller saw it.
    /// `None` for `old` means it must not exist; for `new`, delete it.
    pub fn update_ref(&self, name: &str, new: Option<&str>, old: Option<&str>) -> Result<()> {
        let old = old.unwrap_or(ZERO_ID);
        let args = match new {
            Some(new) => vec!["update-ref", name, new, old],
            None => vec!["update-ref", "-d", name, old],
        };
        let out = self.output(&args, &[])?;
        if out.status == 0 {
            return Ok(());
        }
        tracing::warn!(reference = name, stderr = %out.stderr.trim(), "a reference was not updated");
        Err(GitGitError::Conflict(format!(
            "`{name}` moved in the meantime; reload and try again"
        )))
    }
}

/// The non-empty fields of NUL-separated output.
pub fn split_nul(raw: &[u8]) -> Vec<String> {
    raw.split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}
