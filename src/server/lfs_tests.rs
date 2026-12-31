//! Large files end to end: the real `git lfs` against a real socket, and
//! the REST API the console uses.

use super::project_tests::{git_in, Server, BOTH, REPO};
use super::*;
use axum::body::{to_bytes, Body};
use axum::http::Request;
use base64::Engine;
use serde_json::{json, Value};
use std::path::Path;
use tower::ServiceExt;

/// CI has to run these; a computer without git-lfs may not be able to.
pub(super) fn lfs_is_missing() -> bool {
    let (ok, out) = git_in(Path::new("."), &["lfs", "version"]);
    assert!(ok || std::env::var_os("CI").is_none(), "git-lfs: {out}");
    if !ok {
        eprintln!("skipped: git-lfs is not installed");
    }
    !ok
}

pub(super) fn url(s: &Server, user: &str) -> String {
    let (token, port) = (s.token(user), s.port);
    format!("http://{user}:{token}@127.0.0.1:{port}/repos/{REPO}.git")
}

/// Run git beside the server's own threads.
async fn git(dir: &Path, args: &[&str]) -> (bool, String) {
    let dir = dir.to_path_buf();
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    tokio::task::spawn_blocking(move || {
        git_in(&dir, &args.iter().map(String::as_str).collect::<Vec<_>>())
    })
    .await
    .unwrap()
}

pub(super) async fn git_ok(dir: &Path, args: &[&str]) -> String {
    let (ok, out) = git(dir, args).await;
    assert!(ok, "git {args:?}: {out}");
    out
}

/// A clone in which `*.mp4` and `*.glb` are large files.
async fn checkout(s: &Server, user: &str) -> std::path::PathBuf {
    let dir = s.root.join(format!("co-{user}"));
    let at = dir.to_str().unwrap().to_string();
    git_ok(&s.root, &["clone", "-q", &url(s, user), &at]).await;
    git_ok(&dir, &["lfs", "install", "--local"]).await;
    git_ok(&dir, &["lfs", "track", "*.mp4", "*.glb"]).await;
    dir
}

async fn commit(dir: &Path, files: &[(&str, &[u8])], message: &str) {
    for (path, content) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // A locked file is made writable by git-lfs, one that is not stays
        // read-only.
        std::fs::write(path, content).unwrap();
    }
    git_ok(dir, &["add", "-A"]).await;
    git_ok(dir, &["commit", "-q", "-m", message]).await;
}

pub(super) fn film(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed) ^ (i >> 8) as u8)
        .collect()
}

/// Any request on the router, as `user`.
pub(super) async fn raw(
    s: &Server,
    user: Option<&str>,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "git.example");
    if let Some(user) = user {
        let basic =
            base64::engine::general_purpose::STANDARD.encode(format!("{user}:{}", s.token(user)));
        req = req.header("authorization", format!("Basic {basic}"));
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let resp = build_router(s.state.clone())
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let (status, headers) = (resp.status().as_u16(), resp.headers().clone());
    let body = to_bytes(resp.into_body(), 64 << 20).await.unwrap();
    (status, headers, body.to_vec())
}

pub(super) fn parsed(raw: &[u8]) -> Value {
    serde_json::from_slice(raw).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(raw)))
}

#[tokio::test(flavor = "multi_thread")]
async fn git_lfs_pushes_and_clones_every_version_of_a_film() {
    if !lfs_is_missing() {
        tokio::join!(film_versions(BOTH[0]), film_versions(BOTH[1]));
    }
}

async fn film_versions(mode: ProtocolMode) {
    let s = Server::start(mode).await;
    let dir = checkout(&s, "max").await;
    let versions = [film(1, 3_000_000), film(2, 3_500_000)];
    for (i, v) in versions.iter().enumerate() {
        commit(&dir, &[("片/intro cut.mp4", v)], &format!("cut {i}")).await;
    }
    let out = git_ok(&dir, &["push", "-q", "origin", "main"]).await;

    // git itself holds two short pointers.
    let path = s.state.config.repo_path(REPO).unwrap();
    let repo = crate::project::git::Git::open(&path).unwrap();
    let pointer = repo.file_at("main", "片/intro cut.mp4").unwrap().unwrap();
    assert!(pointer.len() < 200, "{out}");
    let store = s.state.projects.store.lfs(REPO).unwrap();
    assert_eq!(store.usage().unwrap().objects, 2);

    // Somebody else gets the content, now and as it was.
    let other = s.root.join("other");
    let at = other.to_str().unwrap();
    let args = ["-c", "filter.lfs.smudge=git-lfs smudge -- %f"];
    let more = ["-c", "filter.lfs.required=true", "clone", "-q"];
    let from = url(&s, "rep");
    git_ok(&s.root, &[&args[..], &more[..], &[&from, at]].concat()).await;
    let file = other.join("片/intro cut.mp4");
    assert!(std::fs::read(&file).unwrap() == versions[1]);
    git_ok(&other, &["lfs", "install", "--local"]).await;
    git_ok(&other, &["checkout", "-q", "HEAD~1"]).await;
    assert!(std::fs::read(&file).unwrap() == versions[0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pointer_without_its_content_is_refused() {
    if !lfs_is_missing() {
        tokio::join!(missing_content(BOTH[0]), missing_content(BOTH[1]));
    }
}

async fn missing_content(mode: ProtocolMode) {
    let s = Server::start(mode).await;
    let dir = checkout(&s, "dev").await;
    git_ok(&dir, &["checkout", "-q", "-b", "feature"]).await;
    commit(&dir, &[("a.glb", b"glTF model")], "model").await;
    // What somebody gets who has no git-lfs, or skipped its hook.
    let push = ["push", "origin", "feature"];
    let (ok, out) = git(&dir, &[&push[..], &["--no-verify"]].concat()).await;
    assert!(!ok && out.contains("`a.glb` was not uploaded"), "{out}");
    git_ok(&dir, &push).await;

    // Turned off, a pointer is a file like any other.
    s.set("lfs", json!({ "enabled": false })).await;
    commit(&dir, &[("b.glb", b"another model")], "second").await;
    git_ok(&dir, &[&push[..], &["--no-verify"]].concat()).await;
    let (_, out) = git(&dir, &["lfs", "push", "--all", "origin"]).await;
    assert!(out.contains("turned off"), "{out}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_file_is_changed_by_nobody_else() {
    if !lfs_is_missing() {
        tokio::join!(locked_file(BOTH[0]), locked_file(BOTH[1]));
    }
}

async fn locked_file(mode: ProtocolMode) {
    let s = Server::start(mode).await;
    let max = checkout(&s, "max").await;
    commit(&max, &[("ship.glb", b"one"), ("b.txt", b"b")], "ship").await;
    git_ok(&max, &["push", "-q", "origin", "main"]).await;
    let dev = checkout(&s, "dev").await;
    git_ok(&dev, &["checkout", "-q", "-b", "wip"]).await;
    commit(&dev, &[("ship.glb", b"two")], "mine").await;
    git_ok(&dev, &["push", "-q", "origin", "wip"]).await;
    let (mr, _) = s.open_mr("dev", "wip").await;
    let start = ["push", "-q", "origin", "origin/main:refs/heads/rel"];
    git_ok(&dev, &start).await;

    git_ok(&max, &["lfs", "lock", "ship.glb"]).await;
    let listed = git_ok(&dev, &["lfs", "locks"]).await;
    assert!(
        listed.contains("ship.glb") && listed.contains("max"),
        "{listed}"
    );
    let (ok, out) = git(&dev, &["lfs", "lock", "ship.glb"]).await;
    assert!(!ok && out.contains("already locked by max"), "{out}");

    // Not by a push, whether or not git-lfs looked first …
    commit(&dev, &[("ship.glb", b"three")], "again").await;
    git_ok(&dev, &["lfs", "push", "--all", "origin"]).await;
    let push = ["push", "--no-verify", "origin", "wip"];
    let (ok, out) = git(&dev, &push).await;
    assert!(
        !ok && out.contains("`ship.glb` is locked by `max`"),
        "{out}"
    );
    // … nor by moving a branch to a commit that is here already …
    let to_wip = ["push", "--no-verify", "origin", "origin/wip:rel"];
    let (ok, out) = git(&dev, &to_wip).await;
    assert!(
        !ok && out.contains("`ship.glb` is locked by `max`"),
        "{out}"
    );
    // … and not by a merge of what was pushed before.
    let view = s.ok("dev", "GET", &mr, Value::Null).await;
    let mut checks = view["checks"].as_array().unwrap().iter();
    let check = checks.find(|c| c["name"] == "not_locked").unwrap();
    assert_eq!(check["ok"], false, "{view}");
    assert_eq!(
        s.ok("max", "GET", &mr, Value::Null).await["mergeable"],
        true
    );
    // Other files are free.
    git_ok(&dev, &["checkout", "-q", "-b", "free", "origin/main"]).await;
    commit(&dev, &[("b.txt", b"c")], "b").await;
    git_ok(&dev, &["push", "-q", "--no-verify", "origin", "free"]).await;

    // So is catching up with what the owner did.
    commit(&max, &[("ship.glb", b"four")], "the owner's").await;
    git_ok(&max, &["push", "-q", "origin", "main"]).await;
    git_ok(&dev, &["fetch", "-q", "origin"]).await;
    let catch_up = ["push", "-q", "--no-verify", "origin", "origin/main:rel"];
    git_ok(&dev, &catch_up).await;

    // Only the owner, or a maintainer who says so, takes it away.
    let (ok, _) = git(&dev, &["lfs", "unlock", "--force", "ship.glb"]).await;
    assert!(!ok);
    git_ok(&max, &["lfs", "unlock", "ship.glb"]).await;
    let lock = s
        .ok("dev", "POST", "/locks", json!({ "path": "ship.glb" }))
        .await;
    let at = format!("/locks/{}", lock["id"].as_str().unwrap());
    assert_eq!(s.api("max", "DELETE", &at, Value::Null).await.0, 403);
    let forced = format!("{at}?force=true");
    assert_eq!(s.api("dev2", "DELETE", &forced, Value::Null).await.0, 403);
    assert_eq!(s.api("max", "DELETE", &forced, Value::Null).await.0, 204);
    assert_eq!(s.api("max", "DELETE", &forced, Value::Null).await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lock_waits_for_the_pushes_that_were_checked_before_it() {
    let s = Server::start(ProtocolMode::Git).await;
    // git asks this hook after the push was checked and before it updates
    // the branch.
    let hooks = s.state.config.repo_path(REPO).unwrap().join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("update");
    let wait = "#!/bin/sh\n: > asked\ni=0\nwhile [ ! -e go ] && [ $i -lt 60 ]; do sleep 1; i=$((i+1)); done\n";
    std::fs::write(&hook, wait).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let bare = hooks.parent().unwrap().to_path_buf();

    s.commit("two", &[("a.txt", "two")]);
    let to = url(&s, "max");
    let push = ["push", "-q", &to, "main"];
    let body = json!({ "path": "a.txt" });
    let lock = async {
        while !bare.join("asked").exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let lock = s.api("dev", "POST", "/locks", body);
        tokio::pin!(lock);
        let short = std::time::Duration::from_millis(500);
        let early = tokio::time::timeout(short, &mut lock).await;
        assert!(early.is_err(), "locked during a push");
        std::fs::write(bare.join("go"), "").unwrap();
        lock.await
    };
    let limit = std::time::Duration::from_secs(120);
    let both = async { tokio::join!(git(&s.work, &push), lock) };
    let ((ok, out), (status, _)) = tokio::time::timeout(limit, both).await.unwrap();
    assert!(ok, "{out}");
    assert_eq!(status, 200);

    // The next push is checked against it.
    s.commit("three", &[("a.txt", "three")]);
    let (ok, out) = git(&s.work, &push).await;
    assert!(!ok && out.contains("`a.txt` is locked by `dev`"), "{out}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_is_a_version_only_where_it_resolved_something() {
    let s = Server::start(ProtocolMode::Git).await;
    let write = |text: &str| std::fs::write(s.work.join("a.txt"), text).unwrap();
    s.git(&["checkout", "-q", "-b", "side"]);
    s.commit("side", &[("a.txt", "side")]);
    s.git(&["checkout", "-q", "main"]);
    s.commit("ours", &[("a.txt", "ours")]);
    git(&s.work, &["merge", "-q", "side"]).await;
    write("both");
    s.git(&["commit", "-q", "-a", "-m", "resolved"]);
    // Merges that only took what one side had.
    for i in 0..4 {
        s.git(&["checkout", "-q", "-b", &format!("b{i}")]);
        s.commit("elsewhere", &[(&format!("b{i}.txt"), "b")]);
        s.git(&["checkout", "-q", "main"]);
        s.git(&["merge", "-q", "--no-ff", "-m", "merged", &format!("b{i}")]);
    }
    s.push_ok("max", "main").await;

    let mut seen = Vec::new();
    for skip in 0..4 {
        let at = format!("/versions?path=a.txt&limit=1&skip={skip}");
        let page = s.ok("rep", "GET", &at, Value::Null).await;
        assert_eq!(page["more"], skip < 3, "{page}");
        let v = &page["versions"][0];
        let subject = v["subject"].as_str().unwrap().to_string();
        seen.push((subject, v["blob"]["size"].as_u64().unwrap()));
    }
    assert_eq!(seen[0], ("resolved".to_string(), 4));
    assert_eq!(seen[3].0, "base");
    seen[1..3].sort();
    assert_eq!((seen[1].0.as_str(), seen[2].0.as_str()), ("ours", "side"));

    for skip in ["10001", "18446744073709551615"] {
        let at = format!("/versions?path=a.txt&skip={skip}");
        assert_eq!(s.api("rep", "GET", &at, Value::Null).await.0, 400);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_large_file_addresses_ask_who_is_there() {
    let s = Server::start(ProtocolMode::Git).await;
    let base = format!("/repos/{REPO}.git/info/lfs");
    let oid = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let object = format!("{base}/objects/{oid}");
    let ask = |op: &str| {
        let body = json!({ "operation": op, "objects": [{ "oid": oid, "size": 5 }] });
        body.to_string().into_bytes()
    };
    let batch = format!("{base}/objects/batch");

    for (user, path, want) in [
        (None, batch.as_str(), 401),
        (Some("rep"), batch.as_str(), 403),
        (Some("dev"), "/repos/other.git/info/lfs/objects/batch", 404),
    ] {
        let (status, headers, _) = raw(&s, user, "POST", path, &[], ask("upload")).await;
        assert_eq!(status, want, "{user:?} {path}");
        assert_eq!(headers.contains_key("lfs-authenticate"), want == 401);
    }
    let put = |user, body: &str| raw(&s, user, "PUT", &object, &[], body.as_bytes().to_vec());
    assert_eq!(put(None, "hello").await.0, 401);
    assert_eq!(put(Some("rep"), "hello").await.0, 403);
    assert_eq!(put(Some("dev"), "hullo").await.0, 422);
    let get = |range: &'static str| {
        let (s, object) = (&s, &object);
        async move {
            let range = [("range", range)];
            raw(s, Some("rep"), "GET", object, &range, vec![]).await
        }
    };
    assert_eq!(get("bytes=0-").await.0, 404);

    // The addresses are the ones the client can reach, not the server's own.
    let tls = [("x-forwarded-proto", "https")];
    let (_, _, plan) = raw(&s, Some("dev"), "POST", &batch, &tls, ask("upload")).await;
    let href = &parsed(&plan)["objects"][0]["actions"]["upload"]["href"];
    assert_eq!(href, &format!("https://git.example{object}"));
    assert_eq!(put(Some("dev"), "hello").await.0, 200);
    let (_, _, plan) = raw(&s, Some("dev"), "POST", &batch, &[], ask("upload")).await;
    assert!(parsed(&plan)["objects"][0].get("actions").is_none());

    let (status, headers, body) = get("bytes=1-3").await;
    assert_eq!((status, body.as_slice()), (206, &b"ell"[..]));
    assert_eq!(headers["content-range"], "bytes 1-3/5");
    assert_eq!(get("bytes=5-").await.0, 416);
    assert_eq!(raw(&s, None, "GET", &object, &[], vec![]).await.0, 401);

    s.set("lfs", json!({ "enabled": true, "max_file_size_mb": 1 }))
        .await;
    let big = vec![0u8; (1 << 20) + 1];
    let zeros = format!("{base}/objects/{}", "0".repeat(64));
    let sent = raw(&s, Some("dev"), "PUT", &zeros, &[], big).await;
    assert_eq!(sent.0, 413);
    let tmp = s
        .root
        .join(format!("repos/.gitgit/projects/{REPO}/lfs/tmp"));
    assert_eq!(std::fs::read_dir(tmp).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_their_versions_can_be_browsed_and_played() {
    let s = Server::start(ProtocolMode::Git).await;
    let store = s.state.projects.store.lfs(REPO).unwrap();
    let keep = |content: &[u8]| {
        use sha2::Digest;
        let oid = hex::encode(sha2::Sha256::digest(content));
        let mut up = store.upload(&oid).unwrap();
        up.write(content).unwrap();
        up.finish().unwrap();
        let len = content.len();
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {len}\n")
    };
    let (one, two) = (film(1, 200_000), film(2, 300_000));
    s.commit(
        "cut one",
        &[("art/old.mp4", &keep(&one)), ("art/x.html", "<b>hi</b>")],
    );
    s.git(&["mv", "art/old.mp4", "art/new.mp4"]);
    s.commit("renamed", &[]);
    s.commit(
        "cut two",
        &[("art/new.mp4", &keep(&two)), ("n.bin", "a\0b")],
    );
    s.push_ok("max", "main").await;

    let top = s.ok("rep", "GET", "/tree", Value::Null).await;
    let names = top["entries"].as_array().unwrap().iter();
    let names: Vec<_> = names.map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["art", "a.txt", "n.bin"]);
    let art = s
        .ok("rep", "GET", "/tree?ref=main&path=art", Value::Null)
        .await;
    let film = &art["entries"][0];
    assert_eq!(
        (&film["name"], &film["blob"]["size"]),
        (&json!("new.mp4"), &json!(300_000))
    );
    assert_eq!(film["blob"]["lfs"]["stored"], true);

    let text = s
        .ok("rep", "GET", "/file?path=art/x.html", Value::Null)
        .await;
    assert_eq!(text["text"], "<b>hi</b>");
    let binary = s.ok("rep", "GET", "/file?path=n.bin", Value::Null).await;
    assert_eq!(
        (&binary["text"], &binary["blob"]["lfs"]),
        (&Value::Null, &Value::Null)
    );
    for (bad, want) in [
        ("/file?path=../x", 400),
        ("/file?path=art", 404),
        ("/file?path=gone", 404),
        ("/tree?ref=--help", 404),
        ("/tree?ref=main:art", 404),
        ("/tree?path=a.txt", 404),
        ("/versions?path=", 400),
    ] {
        assert_eq!(s.api("rep", "GET", bad, Value::Null).await.0, want, "{bad}");
    }

    let history = s
        .ok("rep", "GET", "/versions?path=art/new.mp4", Value::Null)
        .await;
    let seen = history["versions"].as_array().unwrap().iter();
    let seen: Vec<_> = seen
        .map(|v| {
            (
                v["subject"].as_str().unwrap(),
                v["path"].as_str().unwrap(),
                v["blob"]["size"].as_u64(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("cut two", "art/new.mp4", Some(300_000)),
            ("renamed", "art/new.mp4", Some(200_000)),
            ("cut one", "art/old.mp4", Some(200_000)),
        ]
    );
    let older = "/versions?path=art/new.mp4&skip=1&limit=1";
    let page = s.ok("rep", "GET", older, Value::Null).await;
    assert_eq!(
        (&page["versions"][0]["subject"], &page["more"]),
        (&json!("renamed"), &json!(true))
    );

    // A player gets an address that needs no password, for this commit only.
    let ticket = s.ok("rep", "GET", "/media?ref=main", Value::Null).await;
    let at = |path: &str| format!("/api{}{path}", ticket["base"].as_str().unwrap());
    let range = [("range", "bytes=250000-250009")];
    let (status, headers, body) = raw(&s, None, "GET", &at("art/new.mp4"), &range, vec![]).await;
    assert_eq!((status, body.as_slice()), (206, &two[250_000..250_010]));
    assert_eq!(headers["content-type"], "video/mp4");
    let (_, _, body) = raw(
        &s,
        None,
        "GET",
        &at("a.txt"),
        &[("range", "bytes=4-6")],
        vec![],
    )
    .await;
    assert_eq!(body, b"two");
    // A page somebody pushed does not run beside the console.
    let (_, headers, _) = raw(&s, None, "GET", &at("art/x.html"), &[], vec![]).await;
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert!(headers["content-disposition"]
        .to_str()
        .unwrap()
        .starts_with("attachment"));
    assert!(headers["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("sandbox"));

    assert_eq!(raw(&s, None, "GET", &at("gone"), &[], vec![]).await.0, 404);
    let made_up = "/api/media/0123/a.txt";
    assert_eq!(raw(&s, None, "GET", made_up, &[], vec![]).await.0, 404);
    // It ends with the access of whoever asked for it.
    let root = crate::identity::Principal::Root {
        name: "admin".into(),
    };
    let user = crate::identity::SubjectKind::User;
    s.state
        .identity
        .set_member(&root, REPO, user, "rep", None)
        .unwrap();
    assert_eq!(raw(&s, None, "GET", &at("a.txt"), &[], vec![]).await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_request_shows_which_content_changed_and_unused_content_can_go() {
    let s = Server::start(ProtocolMode::Git).await;
    s.branch("bin", "main", &[("n.bin", "a\0b")]);
    s.push_ok("dev", "bin").await;
    let (mr, _) = s.open_mr("dev", "bin").await;
    let diff = s.ok("rep", "GET", &format!("{mr}/diff"), Value::Null).await;
    assert_eq!(diff[0]["binary"], true);
    assert_eq!(
        (&diff[0]["old_blob"], &diff[0]["new_blob"]["size"]),
        (&Value::Null, &json!(3))
    );

    use sha2::Digest;
    let store = s.state.projects.store.lfs(REPO).unwrap();
    let mut pointers = Vec::new();
    for content in ["used", "unused"] {
        let oid = hex::encode(sha2::Sha256::digest(content));
        let mut up = store.upload(&oid).unwrap();
        up.write(content.as_bytes()).unwrap();
        up.finish().unwrap();
        let len = content.len();
        pointers.push(format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {len}\n"
        ));
    }
    s.branch("large", "main", &[("m.glb", &pointers[0])]);
    s.push_ok("dev", "large").await;
    let repo = s.state.config.repo_path(REPO).unwrap();
    let repo = crate::project::git::Git::open(&repo).unwrap();
    let day = std::time::Duration::from_secs(86_400);
    let zero = std::time::Duration::ZERO;
    assert_eq!(store.prune(&repo, day, true).unwrap().objects, 0);
    assert_eq!(store.prune(&repo, zero, false).unwrap().objects, 1);
    // An object that is about to be reused is not removed.
    let reusing = store.removals().unwrap();
    reusing.lock_shared().unwrap();
    let (of, at) = (store.clone(), repo.clone());
    let pruned = std::thread::spawn(move || of.prune(&at, zero, true));
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let unused = hex::encode(sha2::Sha256::digest("unused"));
    // A wrong size is refused, and does not make the object count as new.
    let changed = || {
        let at = store.path(&unused).unwrap();
        std::fs::metadata(at).unwrap().modified().unwrap()
    };
    let before = changed();
    assert_eq!(store.reuse(&unused, 7).unwrap(), Some(6));
    assert_eq!(changed(), before);
    assert_eq!(store.reuse(&unused, 6).unwrap(), Some(6));
    assert!(changed() > before);
    drop(reusing);
    assert_eq!(pruned.join().unwrap().unwrap().objects, 0);
    // A push that was checked keeps its content until it is through.
    let push = s.state.projects.store.pushing(REPO).unwrap();
    let config = s.state.config.clone();
    let prune = crate::lfs::command::LfsCommand::Prune {
        repo: REPO.to_string(),
        older_than_hours: 0,
        delete: true,
    };
    let pruned = std::thread::spawn(move || crate::lfs::command::run(&config, prune));
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(!pruned.is_finished(), "pruned during a push");
    drop(push);
    let said = pruned.join().unwrap().unwrap();
    assert_eq!(said, "1 files, 6 bytes deleted");
    let left = s.ok("rep", "GET", "/lfs", Value::Null).await;
    assert_eq!((&left["objects"], &left["bytes"]), (&json!(1), &json!(4)));
}
