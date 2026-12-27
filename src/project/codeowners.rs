//! `CODEOWNERS`: which people own which paths.
//!
//! The file is read from the branch a change goes **to**, so a merge
//! request cannot appoint its own reviewers.

use std::collections::BTreeSet;

use crate::error::Result;
use crate::identity::{Directory, Role};

use super::git::Git;

/// Where the file may be, in the order they are tried.
const LOCATIONS: [&str; 3] = ["CODEOWNERS", "docs/CODEOWNERS", ".gitlab/CODEOWNERS"];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    /// A user or a team.
    Name(String),
    Role(Role),
}

#[derive(Debug, Clone)]
struct Entry {
    pattern: String,
    /// `!pattern`: nobody owns this in this section.
    exclude: bool,
    owners: Vec<Owner>,
}

#[derive(Debug, Clone)]
struct Section {
    name: String,
    optional: bool,
    required: u32,
    default: Vec<Owner>,
    entries: Vec<Entry>,
}

/// One pattern that a change touches, and who may approve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owned {
    pub section: String,
    pub pattern: String,
    pub optional: bool,
    pub required: u32,
    /// Users with the developer role or higher. May be empty.
    pub users: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CodeOwners {
    sections: Vec<Section>,
}

impl CodeOwners {
    pub fn load(git: &Git, commit: &str) -> Result<Self> {
        for path in LOCATIONS {
            if let Some(raw) = git.file_at(commit, path)? {
                return Ok(Self::parse(&String::from_utf8_lossy(&raw)));
            }
        }
        Ok(Self::default())
    }

    pub fn parse(text: &str) -> Self {
        let mut sections = vec![Section {
            name: String::new(),
            optional: false,
            required: 1,
            default: Vec::new(),
            entries: Vec::new(),
        }];
        let mut current = 0;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(header) = section_header(line) {
                let same = |s: &Section| s.name.eq_ignore_ascii_case(&header.name);
                match sections.iter().position(same) {
                    // Sections with the same name are one section, and
                    // required if either is.
                    Some(at) => {
                        let s = &mut sections[at];
                        s.optional &= header.optional;
                        s.required = s.required.max(header.required);
                        if s.default.is_empty() {
                            s.default = header.default;
                        }
                        current = at;
                    }
                    None => {
                        sections.push(header);
                        current = sections.len() - 1;
                    }
                }
                continue;
            }
            let mut words = split_words(line).into_iter();
            let Some(pattern) = words.next() else {
                continue;
            };
            let (exclude, pattern) = match pattern.strip_prefix('!') {
                Some(rest) => (true, rest.to_string()),
                None => (false, pattern),
            };
            sections[current].entries.push(Entry {
                pattern,
                exclude,
                owners: owners(words),
            });
        }
        Self { sections }
    }

    /// The entries that own `paths`: per section and path, the last match.
    /// A path that an exclusion matches has no owner in that section, and a
    /// later entry does not bring it back, as in GitLab.
    pub fn owning(&self, paths: &[String], directory: &Directory, repo: &str) -> Vec<Owned> {
        let mut out: Vec<Owned> = Vec::new();
        for section in &self.sections {
            for path in paths {
                let hits = section
                    .entries
                    .iter()
                    .filter(|e| path_matches(&e.pattern, path));
                let mut last = None;
                let mut excluded = false;
                for entry in hits {
                    excluded |= entry.exclude;
                    last = Some(entry);
                }
                let Some(entry) = last.filter(|_| !excluded) else {
                    continue;
                };
                let known = |o: &Owned| o.section == section.name && o.pattern == entry.pattern;
                if out.iter().any(known) {
                    continue;
                }
                let names = if entry.owners.is_empty() {
                    &section.default
                } else {
                    &entry.owners
                };
                if names.is_empty() {
                    continue;
                }
                out.push(Owned {
                    section: section.name.clone(),
                    pattern: entry.pattern.clone(),
                    optional: section.optional,
                    required: section.required,
                    users: resolve(names, directory, repo),
                });
            }
        }
        out
    }
}

/// The people behind the names, without those who could not approve.
fn resolve(names: &[Owner], d: &Directory, repo: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let access = d.repos.get(repo);
    let team_role = |team: &str| access.and_then(|a| a.teams.get(team).copied());
    for owner in names {
        match owner {
            Owner::Name(name) => {
                if d.member_role(repo, name) >= Some(Role::Developer) {
                    out.insert(name.clone());
                }
                if team_role(name) >= Some(Role::Developer) {
                    out.extend(d.teams.get(name).into_iter().flatten().cloned());
                }
            }
            // Only direct members, and only exactly this role.
            Owner::Role(role) => {
                let direct = access.into_iter().flat_map(|a| &a.users);
                out.extend(direct.filter(|(_, r)| *r == role).map(|(n, _)| n.clone()));
            }
        }
    }
    out.retain(|name| d.users.get(name).is_some_and(|u| !u.disabled));
    out
}

fn section_header(line: &str) -> Option<Section> {
    let (optional, rest) = match line.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let (name, mut rest) = rest.strip_prefix('[')?.split_once(']')?;
    if name.trim().is_empty() {
        return None;
    }
    let mut required = 1;
    if let Some((n, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        required = n.trim().parse().unwrap_or(1).max(1);
        rest = after;
    }
    Some(Section {
        name: name.trim().to_string(),
        optional,
        required,
        default: owners(split_words(rest).into_iter()),
        entries: Vec::new(),
    })
}

fn owners(words: impl Iterator<Item = String>) -> Vec<Owner> {
    let mut out = Vec::new();
    for word in words {
        if let Some(role) = word.strip_prefix("@@") {
            let role = role.strip_suffix('s').unwrap_or(role);
            out.extend(
                Role::parse(role)
                    .filter(|r| *r >= Role::Developer)
                    .map(Owner::Role),
            );
        } else if let Some(name) = word.strip_prefix('@') {
            out.push(Owner::Name(name.to_string()));
        }
    }
    out
}

/// Split on whitespace; a backslash keeps the next character.
fn split_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => word.extend(chars.next()),
            c if c.is_whitespace() => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// A pattern with a leading `/` starts at the root, any other at any depth.
/// A trailing `/` is everything below.
fn path_matches(pattern: &str, path: &str) -> bool {
    let mut full = match pattern.strip_prefix('/') {
        Some(rest) => rest.to_string(),
        None => format!("**/{pattern}"),
    };
    if full.ends_with('/') {
        full.push_str("**/*");
    }
    let pattern: Vec<&str> = full.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    segments(&pattern, &path)
}

fn segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) if !rest.is_empty() => {
            (0..=path.len()).any(|skip| segments(rest, &path[skip..]))
        }
        Some((first, rest)) => path.split_first().is_some_and(|(name, below)| {
            super::rules::wildcard(first, name) && segments(rest, below)
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::identity::{RepoAccess, User, UserKind};

    fn directory() -> Directory {
        let mut d = Directory::default();
        let mut access = RepoAccess::default();
        for (name, role) in [
            ("ann", Role::Developer),
            ("bob", Role::Maintainer),
            ("rep", Role::Reporter),
            ("tia", Role::Guest),
        ] {
            d.users.insert(
                name.into(),
                User {
                    kind: UserKind::Human,
                    admin: false,
                    disabled: false,
                    created_at_unix_ms: 0,
                },
            );
            access.users.insert(name.into(), role);
        }
        d.teams.insert("docs".into(), ["tia".to_string()].into());
        access.teams.insert("docs".into(), Role::Developer);
        d.repos.insert("r".into(), access);
        d
    }

    fn owned(text: &str, path: &str) -> Vec<(String, Vec<String>)> {
        CodeOwners::parse(text)
            .owning(&[path.to_string()], &directory(), "r")
            .into_iter()
            .map(|o| (o.section, o.users.into_iter().collect()))
            .collect()
    }

    fn one(section: &str, users: &[&str]) -> (String, Vec<String>) {
        (
            section.into(),
            users.iter().map(|u| u.to_string()).collect(),
        )
    }

    #[test]
    fn patterns_match_like_the_documented_examples() {
        for (p, yes) in [
            ("*", "a/b/c"),
            ("*.rb", "lib/x.rb"),
            ("README.md", "a/README.md"),
            ("internal/README.md", "x/internal/README.md"),
            ("/docs/", "docs/a/b.txt"),
            ("/docs/*", "docs/index.md"),
            ("/docs/**/*.md", "docs/a/b/c.md"),
            ("/docs/**/*.md", "docs/c.md"),
            ("docs/", "a/docs/x"),
        ] {
            assert!(path_matches(p, yes), "{p} {yes}");
        }
        for (p, no) in [
            ("/README.md", "a/README.md"),
            ("/docs/*", "docs/a/b.txt"),
            ("/docs/", "docs"),
            ("*.rb", "x.rbx"),
        ] {
            assert!(!path_matches(p, no), "{p} {no}");
        }
    }

    #[test]
    fn the_last_match_wins_within_a_section_and_every_section_counts() {
        let text = "* @bob\n[README Owners]\nREADME.md @ann\ninternal/README.md @bob\n[other]\nREADME.md @ann";
        assert_eq!(
            owned(text, "README.md"),
            [
                one("", &["bob"]),
                one("README Owners", &["ann"]),
                one("other", &["ann"])
            ]
        );
        assert_eq!(
            owned(text, "internal/README.md")[1],
            one("README Owners", &["bob"])
        );
    }

    #[test]
    fn section_defaults_options_and_counts_are_read() {
        let text = "^[Docs][2] @docs\ndocs/\ndocs/x @ann\n[docs]\n/top @bob";
        let owners = CodeOwners::parse(text);
        let got = owners.owning(&["docs/y".into()], &directory(), "r");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].required, 2);
        assert!(!got[0].optional, "a required duplicate makes it required");
        assert_eq!(got[0].users, ["tia".to_string()].into());
    }

    #[test]
    fn people_who_could_not_approve_are_not_owners() {
        assert_eq!(owned("* @rep @nobody x@example.com", "f"), [one("", &[])]);
        assert_eq!(owned("* @@maintainers", "f"), [one("", &["bob"])]);
        assert_eq!(owned("* @@guest", "f"), []);
    }

    #[test]
    fn exclusions_and_escapes_work() {
        assert_eq!(owned("* @bob\n!gen/", "gen/x"), []);
        assert_eq!(owned("a\\ b @bob", "a b"), [one("", &["bob"])]);
        assert_eq!(owned("\\#x @bob", "#x"), [one("", &["bob"])]);
    }
}
