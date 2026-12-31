//! C1 and C2 end to end: real repositories, a real `git push` over a real
//! socket on both receive-packs, and the REST API as a client sees it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::Request;
use base64::Engine;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::http::{build_router, AppState, ProtocolMode};
use crate::config::Config;
use crate::identity::{Role, Scope, SubjectKind, UserKind};
use crate::project::git::Git;

const ROOT_PASSWORD: &str = "test-password";
pub(super) const REPO: &str = "demo";

pub(super) struct Server {
    pub(super) state: AppState,
    pub(super) root: PathBuf,
    pub(super) port: u16,
    pub(super) work: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub(super) fn git_in(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=tester@example.com",
            "-c",
            "core.autocrlf=false",
            "-c",
            "credential.helper=",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(dir)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

impl Server {
    /// A registered repository with one commit on `main`, and `ann` (owner
    /// of nothing), `dev`, `dev2` (developers) and `max` (maintainer).
    pub(super) async fn start(mode: ProtocolMode) -> Self {
        let root = std::env::temp_dir().join(format!(
            "gitgit-test-project-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let repos = root.join("repos");
        let work = root.join("work");
        std::fs::create_dir_all(&repos).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let config = Config::new("127.0.0.1:0", repos, root.join("vault"));
        crate::repo::create_bare_repo(&config, REPO).await.unwrap();
        let vault = Arc::new(super::vault::FileVault::new(&config.vault_file_root));
        let state = AppState::new(config, vault).with_receive_pack(mode);
        state.admin.rotate_password(ROOT_PASSWORD);
        state.identity.register_repo("t", REPO, None).unwrap();
        state.projects.store.register(REPO, Some("main")).unwrap();
        for (name, role) in [
            ("dev", Role::Developer),
            ("dev2", Role::Developer),
            ("max", Role::Maintainer),
            ("rep", Role::Reporter),
        ] {
            let id = &state.identity;
            id.add_user("t", "admin", name, UserKind::Human, false)
                .unwrap();
            let root = crate::identity::Principal::Root {
                name: "admin".into(),
            };
            id.set_member(&root, REPO, SubjectKind::User, name, Some(role))
                .unwrap();
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = build_router(state.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let server = Self {
            state,
            root,
            port,
            work,
        };
        git_in(&server.work, &["init", "-q", "-b", "main"]);
        server.commit("base", &[("a.txt", "one\ntwo\nthree\nfour\nfive\n")]);
        server.push_ok("admin", "main").await;
        server
    }

    pub(super) fn token(&self, user: &str) -> String {
        if user == "admin" {
            return ROOT_PASSWORD.to_string();
        }
        let name = uuid::Uuid::new_v4().simple().to_string();
        self.state
            .identity
            .issue_token(
                "t",
                user,
                &name,
                [Scope::Api, Scope::WriteRepository].into(),
                None,
            )
            .unwrap()
            .secret
    }

    pub(super) fn git(&self, args: &[&str]) -> String {
        let (ok, out) = git_in(&self.work, args);
        assert!(ok, "git {args:?}: {out}");
        out.trim().to_string()
    }

    pub(super) fn commit(&self, message: &str, files: &[(&str, &str)]) {
        for (path, content) in files {
            let path = self.work.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// Start `branch` at `from` with one commit.
    pub(super) fn branch(&self, branch: &str, from: &str, files: &[(&str, &str)]) {
        self.git(&["checkout", "-q", "-B", branch, from]);
        self.commit(branch, files);
    }

    async fn push(&self, user: &str, args: &[&str]) -> (bool, String) {
        let url = format!(
            "http://{user}:{}@127.0.0.1:{}/repos/{REPO}.git",
            self.token(user),
            self.port
        );
        let mut all: Vec<String> = vec!["push".into(), url];
        all.extend(args.iter().map(|a| a.to_string()));
        let work = self.work.clone();
        tokio::task::spawn_blocking(move || {
            git_in(&work, &all.iter().map(String::as_str).collect::<Vec<_>>())
        })
        .await
        .unwrap()
    }

    pub(super) async fn push_ok(&self, user: &str, spec: &str) {
        let (ok, out) = self.push(user, &[spec]).await;
        assert!(ok, "{user} {spec}: {out}");
    }

    /// The push fails and the client is told `why`.
    async fn push_refused(&self, user: &str, args: &[&str], why: &str) {
        let (ok, out) = self.push(user, args).await;
        assert!(!ok, "{user} {args:?} was accepted: {out}");
        assert!(out.contains(why), "{user} {args:?}: {out}");
    }

    pub(super) async fn api(
        &self,
        user: &str,
        method: &str,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("{user}:{}", self.token(user)));
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/repos/{REPO}{path}"))
            .header("authorization", format!("Basic {basic}"));
        let body = if body.is_null() {
            Body::empty()
        } else {
            req = req.header("content-type", "application/json");
            Body::from(body.to_string())
        };
        let resp = build_router(self.state.clone())
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = resp.status().as_u16();
        let bytes = to_bytes(resp.into_body(), 16 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned())),
        )
    }

    pub(super) async fn ok(&self, user: &str, method: &str, path: &str, body: Value) -> Value {
        let (status, out) = self.api(user, method, path, body).await;
        assert!(status < 300, "{user} {method} {path}: {status} {out}");
        out
    }

    /// Replace one settings section.
    pub(super) async fn set(&self, section: &str, value: Value) {
        let revision = self.ok("max", "GET", "/settings", Value::Null).await["revision"].clone();
        let body = json!({ "revision": revision, "value": value });
        self.ok("max", "PUT", &format!("/settings/{section}"), body)
            .await;
    }

    pub(super) async fn open_mr(&self, user: &str, source: &str) -> (String, Value) {
        let body = json!({ "title": source, "source_branch": source, "target_branch": "main" });
        let mr = self.ok(user, "POST", "/merge_requests", body).await;
        (format!("/merge_requests/{}", mr["iid"]), mr)
    }

    pub(super) fn server_sha(&self, branch: &str) -> Option<String> {
        let path = self.state.config.repo_path(REPO).unwrap();
        Git::open(&path).unwrap().branch(branch).unwrap()
    }

    pub(super) fn server_file(&self, commit: &str, path: &str) -> String {
        let repo = self.state.config.repo_path(REPO).unwrap();
        let raw = Git::open(&repo).unwrap().file_at(commit, path).unwrap();
        String::from_utf8(raw.unwrap()).unwrap()
    }
}

fn failing(mr: &Value) -> Vec<String> {
    mr["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["ok"] == false)
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect()
}

fn role(role: Option<&str>) -> Value {
    json!({ "role": role })
}

pub(super) const BOTH: [ProtocolMode; 2] = [ProtocolMode::Git, ProtocolMode::Ours];

/// The git address of a repository for `user`; created over the API, as
/// `admin`, if it is not there.
async fn new_repo(s: &Server, name: &str, user: &str) -> String {
    if !s.state.config.repo_path(name).unwrap().exists() {
        let basic =
            base64::engine::general_purpose::STANDARD.encode(format!("admin:{ROOT_PASSWORD}"));
        let req = Request::builder()
            .method("POST")
            .uri("/api/repos")
            .header("authorization", format!("Basic {basic}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({ "name": name }).to_string()))
            .unwrap();
        let resp = build_router(s.state.clone()).oneshot(req).await.unwrap();
        assert_eq!(resp.status().as_u16(), 201);
        let root = crate::identity::Principal::Root {
            name: "admin".into(),
        };
        for (who, role) in [("dev", Role::Developer), ("max", Role::Maintainer)] {
            let id = &s.state.identity;
            id.set_member(&root, name, SubjectKind::User, who, Some(role))
                .unwrap();
        }
    }
    format!(
        "http://{user}:{}@127.0.0.1:{}/repos/{name}.git",
        s.token(user),
        s.port
    )
}

async fn push_to(s: &Server, name: &str, user: &str, spec: &str) -> (bool, String) {
    let url = new_repo(s, name, user).await;
    let (work, spec) = (s.work.clone(), spec.to_string());
    tokio::task::spawn_blocking(move || git_in(&work, &["push", &url, &spec]))
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_branch_of_a_new_repository_is_protected_whatever_its_name() {
    for mode in BOTH {
        let s = Server::start(mode).await;
        for (name, branch) in [("usual", "main"), ("other", "trunk"), ("wide", "trunk")] {
            if name == "wide" {
                // The rule for the default branch need not name it.
                new_repo(&s, name, "admin").await;
                let (store, id) = (&s.state.projects.store, &s.state.identity);
                store
                    .update_settings(id, "admin", name, None, "t", |s| {
                        s.protected_branches[0].pattern = "ma*".into();
                        Ok(())
                    })
                    .unwrap();
            }
            // A developer's own branch does not become the default one.
            let (ok, out) = push_to(&s, name, "dev", "main:wip").await;
            assert!(ok, "{out}");
            let (ok, out) = push_to(&s, name, "max", &format!("main:{branch}")).await;
            assert!(ok, "{out}");
            let git = Git::open(&s.state.config.repo_path(name).unwrap()).unwrap();
            assert_eq!(git.default_branch().unwrap().as_deref(), Some(branch));

            s.commit(name, &[("n.txt", name)]);
            let (ok, out) = push_to(&s, name, "dev", &format!("main:{branch}")).await;
            assert!(!ok && out.contains("protected branch"), "{out}");
            let (ok, out) = push_to(&s, name, "dev", "main:wip").await;
            assert!(ok, "{out}");
            // Later branches change nothing.
            let (ok, out) = push_to(&s, name, "max", "main:later").await;
            assert!(ok, "{out}");
            assert_eq!(git.default_branch().unwrap().as_deref(), Some(branch));
            let settings = s.state.projects.store.settings(name).unwrap();
            assert!(!settings.branch("later").is_protected());
        }
    }
}

// ─── C1 ───────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_protected_branch_holds_against_real_pushes_on_both_receive_packs() {
    for mode in BOTH {
        let s = Server::start(mode).await;
        let before = s.server_sha("main").unwrap();
        s.commit("direct", &[("b.txt", "b\n")]);
        s.push_refused("dev", &["main"], "may not push to the protected branch")
            .await;
        // The whole push is refused, not only the protected part.
        s.push_refused("dev", &["main", "main:side"], "protected")
            .await;
        assert_eq!(s.server_sha("side"), None);
        assert_eq!(s.server_sha("main").as_ref(), Some(&before));
        // Nothing of it is left behind.
        let repo = Git::open(&s.state.config.repo_path(REPO).unwrap()).unwrap();
        let lost = s.git(&["rev-parse", "HEAD"]);
        assert_ne!(
            repo.output(&["cat-file", "-e", &lost], &[]).unwrap().status,
            0
        );
        let left = s.state.config.repos_dir.join(".gitgit").join("incoming");
        assert_eq!(std::fs::read_dir(left).unwrap().count(), 0);

        s.push_ok("dev", "main:side").await;
        s.push_ok("max", "main").await;
        s.git(&["commit", "-q", "--amend", "-m", "rewritten"]);
        s.push_refused("max", &["--force", "main"], "cannot be force-pushed")
            .await;
        s.push_refused("max", &[":main"], "default branch").await;
        s.push_ok("dev", "+main:side").await;
        s.push_ok("dev", ":side").await;
        s.push_refused(
            "admin",
            &["main:refs/merge-requests/1/head"],
            "managed by the server",
        )
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn another_spelling_of_a_protected_name_is_refused() {
    let s = Server::start(ProtocolMode::Git).await;
    let before = s.server_sha("main").unwrap();
    s.commit("x", &[("b.txt", "b\n")]);
    if crate::project::rules::FOLDS_CASE {
        s.push_refused("dev", &["HEAD:refs/heads/MAIN"], "gitgit:")
            .await;
        s.push_ok("dev", "HEAD:refs/heads/topic").await;
        s.push_refused("dev", &["HEAD:refs/heads/Topic"], "only by case")
            .await;
    }
    // Git itself would not send this one, so it is sent by hand.
    let head = s.git(&["rev-parse", "HEAD"]);
    for name in [
        "refs/heads/main.",
        "refs/heads/main x",
        "refs/heads/a.LOCK",
        "refs/HEADS/main",
        "refs/merge-requests",
        "refs/TAGS/v1",
    ] {
        let line = format!("{before} {head} {name}\0report-status");
        let body = format!("{:04x}{line}0000", line.len() + 4);
        let auth =
            base64::engine::general_purpose::STANDARD.encode(format!("admin:{ROOT_PASSWORD}"));
        let req = Request::builder()
            .method("POST")
            .uri(format!("/repos/{REPO}.git/git-receive-pack"))
            .header("authorization", format!("Basic {auth}"))
            .body(Body::from(body))
            .unwrap();
        let resp = build_router(s.state.clone()).oneshot(req).await.unwrap();
        assert_eq!(resp.status().as_u16(), 400, "{name}");
    }
    assert_eq!(s.server_sha("main"), Some(before));

    // A push over the size limit is refused whether it says its size or
    // not, and nothing of it stays on the disk.
    let mut config = (*s.state.config).clone();
    config.max_push_bytes = 1024;
    let mut state = s.state.clone();
    state.config = Arc::new(config);
    for announced in [true, false] {
        let auth =
            base64::engine::general_purpose::STANDARD.encode(format!("admin:{ROOT_PASSWORD}"));
        let mut req = Request::builder()
            .method("POST")
            .uri(format!("/repos/{REPO}.git/git-receive-pack"))
            .header("authorization", format!("Basic {auth}"));
        if announced {
            req = req.header("content-length", "1025");
        }
        let req = req.body(Body::from(vec![b'0'; 1025])).unwrap();
        let resp = build_router(state.clone()).oneshot(req).await.unwrap();
        assert_eq!(resp.status().as_u16(), 413, "announced: {announced}");
    }
    let incoming = s.state.projects.store.incoming().unwrap();
    let left = std::fs::read_dir(incoming.parent().unwrap())
        .unwrap()
        .count();
    assert_eq!(left, 1, "only the directory just made");
}

/// The checks believe the old id a client states, so both receive-packs
/// have to refuse a push that states a wrong one.
#[tokio::test(flavor = "multi_thread")]
async fn a_lie_about_the_old_commit_does_not_get_past_the_force_push_check() {
    // The pack with no objects.
    const EMPTY_PACK: &[u8] = b"PACK\0\0\0\x02\0\0\0\0\
        \x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e";
    for mode in BOTH {
        let s = Server::start(mode).await;
        s.git(&["checkout", "-q", "--orphan", "other"]);
        s.commit("other", &[("b", "b\n")]);
        s.push_ok("admin", "other").await;
        let other = s.git(&["rev-parse", "HEAD"]);
        let before = s.server_sha("main");
        for old in ["0".repeat(40), other.clone()] {
            let line = format!("{old} {other} refs/heads/main\0report-status");
            let mut body = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
            body.extend_from_slice(EMPTY_PACK);
            let auth =
                base64::engine::general_purpose::STANDARD.encode(format!("admin:{ROOT_PASSWORD}"));
            let req = Request::builder()
                .method("POST")
                .uri(format!("/repos/{REPO}.git/git-receive-pack"))
                .header("authorization", format!("Basic {auth}"))
                .body(Body::from(body))
                .unwrap();
            let resp = build_router(s.state.clone()).oneshot(req).await.unwrap();
            let _ = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
            assert_eq!(s.server_sha("main"), before, "{mode:?} {old}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn push_rules_look_at_every_new_commit() {
    let s = Server::start(ProtocolMode::Git).await;
    s.set(
        "push_rules",
        json!({ "commit_message": "^[A-Z]+-\\d+", "branch_name": "^(feat|fix)/",
                "file_name_forbidden": "\\.exe$", "prevent_secrets": true,
                "max_file_size_mb": 1, "deny_delete_tag": true,
                "author_email": "@example\\.com$" }),
    )
    .await;
    // The bad commit is under a good one.
    s.branch("w", "main", &[("b", "b\n")]);
    s.commit("AB-1 good", &[("c", "c\n")]);
    s.push_refused("dev", &["w:feat/x"], "commit message").await;
    s.git(&["checkout", "-q", "-B", "w", "main"]);
    s.commit("AB-2 good", &[("b", "b\n")]);
    s.push_refused("dev", &["w:other"], "branch name").await;
    s.push_ok("dev", "w:feat/x").await;

    for (file, content, why) in [
        ("bin/x.exe", "x".to_string(), "file name"),
        ("id_rsa", "x".to_string(), "credential"),
        ("big", "x".repeat(1024 * 1024 + 1), "larger than 1 MB"),
    ] {
        s.git(&["checkout", "-q", "-B", "w", "main"]);
        s.commit("AB-3 add", &[(file, &content)]);
        // Removing it again in a later commit does not hide it.
        std::fs::remove_file(s.work.join(file)).unwrap();
        s.git(&["commit", "-q", "-am", "AB-4 remove"]);
        s.push_refused("admin", &["w:feat/y"], why).await;
    }
    s.git(&["checkout", "-q", "-B", "w", "main"]);
    std::fs::write(s.work.join("z"), "z").unwrap();
    s.git(&["add", "z"]);
    s.git(&["commit", "-q", "-m", "AB-5", "--author=E <e@evil.test>"]);
    s.push_refused("dev", &["w:feat/z"], "e@evil.test").await;

    s.git(&["tag", "v1", "main"]);
    s.push_ok("dev", "v1").await;
    s.push_refused("dev", &[":v1"], "tags cannot be deleted")
        .await;
    s.set("push_rules", json!({ "require_dco": true })).await;
    s.git(&["checkout", "-q", "-B", "w", "main"]);
    s.commit("no sign-off", &[("d", "d\n")]);
    s.push_refused("dev", &["w:feat/dco"], "Signed-off-by")
        .await;
    s.git(&["commit", "-q", "--amend", "-s", "-m", "signed"]);
    s.push_ok("dev", "w:feat/dco").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn protected_tags_are_created_by_those_allowed_and_then_stay() {
    let s = Server::start(ProtocolMode::Ours).await;
    s.set(
        "protected_tags",
        json!([{ "pattern": "v*", "create": role(Some("maintainer")) }]),
    )
    .await;
    s.git(&["tag", "v1"]);
    s.git(&["tag", "x1"]);
    s.push_refused("dev", &["v1"], "protected tag").await;
    s.push_ok("dev", "x1").await;
    s.push_ok("max", "v1").await;
    s.push_refused("max", &[":v1"], "cannot be changed or deleted")
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn code_owners_gate_direct_pushes_and_merge_requests() {
    let s = Server::start(ProtocolMode::Git).await;
    s.commit("owners", &[("CODEOWNERS", "/api/ @dev2\n")]);
    s.push_ok("max", "main").await;
    s.set(
        "protected_branches",
        json!([{ "pattern": "main", "push": role(Some("developer")),
                 "merge": role(Some("developer")), "code_owner_approval": true }]),
    )
    .await;
    s.branch("t", "main", &[("api/x", "x\n")]);
    s.push_refused("dev", &["t:main"], "not an owner of `/api/`")
        .await;
    s.push_ok("dev", "t").await;
    let (mr, view) = s.open_mr("dev", "t").await;
    assert_eq!(failing(&view), ["approved"]);
    let sha = json!({ "head_sha": view["head_sha"] });
    // Somebody else's approval is not the owner's.
    let view = s
        .ok("max", "PUT", &format!("{mr}/approval"), sha.clone())
        .await;
    assert_eq!(failing(&view), ["approved"]);
    let view = s.ok("dev2", "PUT", &format!("{mr}/approval"), sha).await;
    assert_eq!(view["mergeable"], true);
    // Elsewhere nobody is asked.
    s.branch("u", "main", &[("web/x", "x\n")]);
    s.push_ok("dev", "u:main").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_need_a_maintainer_and_the_current_revision() {
    let s = Server::start(ProtocolMode::Git).await;
    let body = json!({ "revision": 0, "value": [] });
    let path = "/settings/protected_branches";
    assert_eq!(s.api("dev", "PUT", path, body.clone()).await.0, 403);
    s.ok("max", "PUT", path, body.clone()).await;
    assert_eq!(s.api("max", "PUT", path, body).await.0, 409);
    let bad = json!({ "revision": 1, "value": { "commit_message": "(" } });
    assert_eq!(
        s.api("max", "PUT", "/settings/push_rules", bad).await.0,
        400
    );
    // Damaged settings refuse a push instead of dropping the rules.
    let file = s
        .state
        .config
        .repos_dir
        .join(".gitgit/projects/demo/settings.json");
    std::fs::write(file, "{").unwrap();
    s.commit("x", &[("b", "b\n")]);
    let (ok, out) = s.push("admin", &["main"]).await;
    assert!(!ok, "{out}");
}

// ─── C2 ───────────────────────────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_request_goes_from_open_to_merged() {
    let s = Server::start(ProtocolMode::Git).await;
    s.branch(
        "feat",
        "main",
        &[("a.txt", "one\ntwo\nTHREE\nfour\nfive\n")],
    );
    s.push_ok("dev", "feat").await;
    let body = json!({ "title": "Draft: feat", "source_branch": "feat", "target_branch": "main" });
    assert_eq!(
        s.api("rep", "POST", "/merge_requests", body.clone())
            .await
            .0,
        403
    );
    let view = s.ok("dev", "POST", "/merge_requests", body.clone()).await;
    assert_eq!(s.api("dev", "POST", "/merge_requests", body).await.0, 409);
    assert_eq!(
        (view["draft"].clone(), view["title"].clone()),
        (json!(true), json!("feat"))
    );
    let mr = "/merge_requests/1";
    let (status, _) = s
        .api("max", "POST", &format!("{mr}/merge"), json!({}))
        .await;
    assert_eq!(status, 409, "a draft does not merge");
    s.ok("dev", "PATCH", mr, json!({ "draft": false })).await;
    let (status, _) = s
        .api("dev", "POST", &format!("{mr}/merge"), json!({}))
        .await;
    assert_eq!(status, 403, "main takes merges from maintainers");
    let stale = json!({ "head_sha": "0".repeat(40) });
    assert_eq!(
        s.api("max", "POST", &format!("{mr}/merge"), stale).await.0,
        409
    );

    let diff = s.ok("rep", "GET", &format!("{mr}/diff"), Value::Null).await;
    assert_eq!(diff[0]["new_path"], "a.txt");
    assert_eq!(
        (&diff[0]["additions"], &diff[0]["deletions"]),
        (&json!(1), &json!(1))
    );
    let commits = s
        .ok("rep", "GET", &format!("{mr}/commits"), Value::Null)
        .await;
    assert_eq!(commits.as_array().unwrap().len(), 1);

    let old = s.server_sha("main").unwrap();
    let done = s.ok("max", "POST", &format!("{mr}/merge"), json!({})).await;
    assert_eq!(
        (&done["state"], &done["merged"]["by"]),
        (&json!("merged"), &json!("max"))
    );
    let new = s.server_sha("main").unwrap();
    let repo = Git::open(&s.state.config.repo_path(REPO).unwrap()).unwrap();
    let parents = repo.text(&["log", "-1", "--format=%P", &new]).unwrap();
    assert_eq!(
        parents,
        format!("{old} {}", done["head_sha"].as_str().unwrap())
    );
    assert!(s.server_file(&new, "a.txt").contains("THREE"));
    assert_eq!(s.server_sha("feat"), None, "the source branch is removed");
    // Its diff can still be read.
    let diff = s.ok("rep", "GET", &format!("{mr}/diff"), Value::Null).await;
    assert_eq!(diff.as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn approvals_follow_the_rules_and_the_code() {
    let s = Server::start(ProtocolMode::Git).await;
    s.set(
        "merge_requests",
        json!({ "approval_rules": [{ "name": "two", "required": 1 }],
                "prevent_committer_approval": true, "require_resolved_threads": true }),
    )
    .await;
    s.branch("feat", "main", &[("b", "1\n")]);
    s.push_ok("dev", "feat").await;
    let (mr, view) = s.open_mr("dev", "feat").await;
    let approve = format!("{mr}/approval");
    let sha = json!({ "head_sha": view["head_sha"] });
    assert_eq!(
        s.api("dev", "PUT", &approve, sha.clone()).await.0,
        403,
        "the author"
    );
    assert_eq!(s.api("rep", "PUT", &approve, sha.clone()).await.0, 403);
    let view = s.ok("dev2", "PUT", &approve, sha.clone()).await;
    assert_eq!(view["mergeable"], true);

    // The target moving on does not change what was approved.
    s.git(&["checkout", "-q", "main"]);
    s.commit("other", &[("c", "c\n")]);
    s.push_ok("max", "main").await;
    let view = s
        .ok("dev", "POST", &format!("{mr}/rebase"), json!({}))
        .await;
    assert_eq!(
        (&view["behind"], view["approvals"].as_array().unwrap().len()),
        (&json!(0), 1)
    );

    // New code does, and whoever pushed it may not approve it.
    s.branch("feat", "main", &[("b", "2\n")]);
    let (ok, out) = s.push("dev2", &["+feat"]).await;
    assert!(ok, "{out}");
    let view = s.ok("dev", "GET", &mr, Value::Null).await;
    assert_eq!(view["approvals"], json!([]));
    assert_eq!(
        s.api("max", "PUT", &approve, sha).await.0,
        409,
        "an old commit"
    );
    let sha = json!({ "head_sha": view["head_sha"] });
    assert_eq!(s.api("dev2", "PUT", &approve, sha.clone()).await.0, 403);

    let review = json!({ "verdict": "request_changes", "body": "no", "threads": [
        { "body": "why?", "position": { "path": "b", "side": "new", "line": 1,
          "head_sha": view["head_sha"] } } ] });
    let view = s.ok("max", "POST", &format!("{mr}/review"), review).await;
    assert_eq!(
        failing(&view),
        ["approved", "no_changes_requested", "threads_resolved"]
    );
    s.ok("max", "PUT", &approve, sha).await;
    let thread = view["threads"][0]["id"].clone();
    let view = s
        .ok(
            "dev",
            "PUT",
            &format!("{mr}/threads/{thread}"),
            json!({ "resolved": true }),
        )
        .await;
    assert_eq!(view["mergeable"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn comments_follow_their_line_and_suggestions_become_commits() {
    let s = Server::start(ProtocolMode::Git).await;
    s.branch(
        "feat",
        "main",
        &[("a.txt", "one\ntwo\nTHREE\nfour\nfive\n")],
    );
    s.push_ok("dev", "feat").await;
    let (mr, view) = s.open_mr("dev", "feat").await;
    let at = |line: u32, body: &str| {
        json!({ "body": body, "position": { "path": "a.txt", "side": "new", "line": line,
                "head_sha": view["head_sha"] } })
    };
    let threads = format!("{mr}/threads");
    assert_eq!(s.api("rep", "POST", &threads, at(99, "x")).await.0, 400);
    s.ok("rep", "POST", &threads, at(3, "```suggestion:-0+1\n3\n```"))
        .await;
    s.ok("rep", "POST", &threads, at(1, "gone soon")).await;

    s.commit("shift", &[("a.txt", "zero\nONE\ntwo\nTHREE\nfour\nfive\n")]);
    s.push_ok("dev", "feat").await;
    let view = s.ok("dev", "GET", &mr, Value::Null).await;
    assert_eq!(view["threads"][0]["position"]["line"], 4);
    assert_eq!(view["threads"][1]["position"]["outdated"], true);

    let t = &view["threads"][0];
    let pick = json!({ "suggestions": [{ "thread": t["id"], "note": t["notes"][0]["id"] }] });
    let apply = format!("{mr}/suggestions");
    assert_eq!(s.api("rep", "POST", &apply, pick.clone()).await.0, 403);
    let view = s.ok("dev2", "POST", &apply, pick.clone()).await;
    let head = view["head_sha"].as_str().unwrap();
    assert_eq!(s.server_file(head, "a.txt"), "zero\nONE\ntwo\n3\nfive\n");
    assert_eq!(view["threads"][0]["resolved_by"], "dev2");
    assert_eq!(
        s.api("dev2", "POST", &apply, pick).await.0,
        409,
        "only once"
    );
    // Comments belong to their authors.
    let t = &view["threads"][1];
    let note = format!("{threads}/{}/notes/{}", t["id"], t["notes"][0]["id"]);
    assert_eq!(
        s.api("dev", "PUT", &note, json!({ "body": "x" })).await.0,
        403
    );
    assert_eq!(s.api("dev", "DELETE", &note, Value::Null).await.0, 403);
    let view = s.ok("max", "DELETE", &note, Value::Null).await;
    assert_eq!(view["threads"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_is_resolved_in_the_browser() {
    let s = Server::start(ProtocolMode::Git).await;
    s.branch(
        "feat",
        "main",
        &[("a.txt", "one\ntwo\nFEAT\nfour\nfive\n"), ("n", "n\n")],
    );
    s.push_ok("dev", "feat").await;
    s.git(&["checkout", "-q", "main"]);
    s.commit(
        "m",
        &[("a.txt", "one\ntwo\nMAIN\nfour\nfive\n"), ("o", "o\n")],
    );
    s.push_ok("max", "main").await;
    let (mr, view) = s.open_mr("dev", "feat").await;
    assert_eq!(failing(&view), ["no_conflicts"]);
    assert_eq!(
        s.api("dev", "POST", &format!("{mr}/rebase"), json!({}))
            .await
            .0,
        409
    );
    let path = format!("{mr}/conflicts");
    let c = s.ok("dev", "GET", &path, Value::Null).await;
    assert_eq!(c["files"][0]["regions"][0]["ours"], "FEAT\n");
    assert_eq!(c["files"][0]["regions"][0]["theirs"], "MAIN\n");
    let answer = |files: Value| json!({ "head_sha": c["head_sha"], "target_sha": c["target_sha"], "files": files });
    assert_eq!(s.api("dev", "POST", &path, answer(json!([]))).await.0, 400);
    let marked = json!([{ "path": "a.txt", "content": c["files"][0]["merged"] }]);
    assert_eq!(s.api("dev", "POST", &path, answer(marked)).await.0, 400);
    let files = json!([{ "path": "a.txt", "regions": [{ "choice": "custom", "text": "BOTH\n" }] }]);
    let view = s.ok("dev", "POST", &path, answer(files)).await;
    assert_eq!(
        (&view["mergeable"], &view["behind"]),
        (&json!(true), &json!(0))
    );
    let head = view["head_sha"].as_str().unwrap();
    assert_eq!(s.server_file(head, "a.txt"), "one\ntwo\nBOTH\nfour\nfive\n");
    assert_eq!(s.server_file(head, "o"), "o\n");

    // Deleted on one side: said, not guessed.
    s.git(&["checkout", "-q", "main"]);
    s.git(&["checkout", "-q", "-B", "del"]);
    s.git(&["rm", "-q", "a.txt"]);
    s.git(&["commit", "-q", "-m", "del"]);
    s.push_ok("dev", "del").await;
    s.git(&["checkout", "-q", "main"]);
    s.commit("m2", &[("a.txt", "changed\n")]);
    s.push_ok("max", "main").await;
    let (mr, _) = s.open_mr("dev", "del").await;
    let c = s
        .ok("dev", "GET", &format!("{mr}/conflicts"), Value::Null)
        .await;
    assert!(c["files"][0]["reason"].is_string(), "{c}");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_merge_method_leaves_the_history_it_promises() {
    let s = Server::start(ProtocolMode::Git).await;
    let repo = Git::open(&s.state.config.repo_path(REPO).unwrap()).unwrap();
    for (i, (method, squash)) in [
        ("merge", "require"),
        ("fast_forward", "never"),
        ("fast_forward", "require"),
        ("semi_linear", "never"),
    ]
    .into_iter()
    .enumerate()
    {
        s.set(
            "merge_requests",
            json!({ "method": method, "squash": squash }),
        )
        .await;
        let old = s.server_sha("main").unwrap();
        s.git(&["fetch", "-q", &repo.dir().to_string_lossy(), "main"]);
        let branch = format!("b{i}");
        // Behind by one, so the linear methods have to ask for a rebase.
        s.branch(&branch, "FETCH_HEAD~0", &[(&format!("f{i}"), "1\n")]);
        s.commit("second", &[(&format!("g{i}"), "2\n")]);
        s.push_ok("dev", &branch).await;
        s.branch("up", "FETCH_HEAD", &[(&format!("u{i}"), "u\n")]);
        s.push_ok("max", "up:main").await;
        assert_ne!(s.server_sha("main").unwrap(), old);
        let (mr, view) = s.open_mr("dev", &branch).await;
        if method == "merge" {
            assert_eq!(view["mergeable"], true);
        } else {
            assert_eq!(failing(&view), ["up_to_date"]);
            s.ok("dev", "POST", &format!("{mr}/rebase"), json!({}))
                .await;
        }
        let from = s.server_sha("main").unwrap();
        s.ok("max", "POST", &format!("{mr}/merge"), json!({})).await;
        let to = s.server_sha("main").unwrap();
        let count = |extra: &str| {
            let range = format!("{from}..{to}");
            repo.text(&["rev-list", "--count", extra, &range]).unwrap()
        };
        let want = match (method, squash) {
            ("merge", _) => ("2", "1"),
            ("fast_forward", "never") => ("2", "0"),
            ("fast_forward", _) => ("1", "0"),
            _ => ("3", "1"),
        };
        assert_eq!(
            (count("--all-match").as_str(), count("--merges").as_str()),
            want,
            "{method} {squash}"
        );
        assert_eq!(s.server_file(&to, &format!("g{i}")), "2\n");
        assert_eq!(s.server_file(&to, &format!("u{i}")), "u\n");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn commits_that_arrive_by_push_close_the_request_as_merged() {
    let s = Server::start(ProtocolMode::Git).await;
    s.push_ok("dev", "main:empty").await;
    let (empty, view) = s.open_mr("dev", "empty").await;
    assert_eq!(failing(&view), ["has_commits"]);
    s.branch("feat", "main", &[("b", "b\n")]);
    s.push_ok("dev", "feat").await;
    let (mr, _) = s.open_mr("dev", "feat").await;
    s.push_ok("max", "feat:main").await;
    let view = s.ok("dev", "GET", &mr, Value::Null).await;
    assert_eq!(
        (&view["state"], &view["merged"]["by"]),
        (&json!("merged"), &Value::Null)
    );
    let view = s.ok("dev", "GET", &empty, Value::Null).await;
    assert_eq!(view["state"], "opened", "it never had anything to merge");

    // Closing and reopening, and a branch that is gone.
    s.ok("dev", "PATCH", &empty, json!({ "state": "closed" }))
        .await;
    s.push_ok("dev", ":empty").await;
    let (status, _) = s
        .api("dev", "PATCH", &empty, json!({ "state": "opened" }))
        .await;
    assert_eq!(status, 404);
    let list = s
        .ok("rep", "GET", "/merge_requests?state=closed", Value::Null)
        .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}
