//! Writing files and restoring versions over the API (ADR-0035).

use super::lfs_tests::{film, git_ok, lfs_is_missing, parsed, raw, url};
use super::project_tests::{Server, REPO};
use super::ProtocolMode;
use crate::lfs::Pointer;
use crate::project::git::Git;
use serde_json::{json, Value};

async fn start() -> Server {
    Server::start(ProtocolMode::Git).await
}

async fn upload(s: &Server, content: &[u8]) -> Value {
    let at = format!("/api/repos/{REPO}/uploads");
    let (status, _, body) = raw(s, Some("dev"), "POST", &at, &[], content.to_vec()).await;
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
    parsed(&body)
}

fn repo(s: &Server) -> Git {
    Git::open(&s.state.config.repo_path(REPO).unwrap()).unwrap()
}

fn pointer(s: &Server, at: &str, path: &str) -> Option<Pointer> {
    Pointer::parse(&repo(s).file_at(at, path).unwrap()?)
}

fn changed(answer: &Value) -> Vec<String> {
    let list = answer["changes"].as_array().unwrap().iter();
    list.map(|c| {
        let (status, path) = (c["status"].as_str().unwrap(), c["path"].as_str().unwrap());
        format!("{status} {path}")
    })
    .collect()
}

fn text(path: &str, text: &str) -> Value {
    json!({ "action": "put", "path": path, "text": text })
}

/// A branch `work` that developers may write to.
async fn work(s: &Server) {
    let body = json!({
        "branch": "work", "start": "main", "message": "start",
        "actions": [text("notes.txt", "first\n")],
    });
    s.ok("dev", "POST", "/commits", body).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn media_is_committed_and_every_version_comes_back() {
    let s = start().await;
    work(&s).await;
    let (film_1, film_2, model) = (film(1, 2_000_000), film(2, 2_500_000), film(3, 300_000));
    let commit = |message: &str, actions: Value| json!({ "branch": "work", "message": message, "actions": actions });
    let up = upload(&s, &film_1).await;
    assert_eq!(up["size"], 2_000_000);
    let mut body = commit(
        "one",
        json!([
            { "action": "put", "path": "片/intro cut.mp4", "upload": up },
            { "action": "create", "path": "assets/ab/car", "upload": upload(&s, &model).await },
            text("workflow.json", "{\"v\":1}"),
        ]),
    );
    body["lfs_track"] = json!(["*.mp4", "assets/**"]);
    let one = s.ok("dev", "POST", "/commits", body).await;
    assert_eq!(one["created"], true);
    assert_eq!(
        changed(&one),
        [
            "added .gitattributes",
            "added assets/ab/car",
            "added workflow.json",
            "added 片/intro cut.mp4"
        ]
    );
    let first = one["commit"].as_str().unwrap().to_string();
    assert_eq!(
        pointer(&s, "work", "assets/ab/car").unwrap().size,
        model.len() as u64
    );

    let actions = json!([
        { "action": "update", "path": "片/intro cut.mp4", "upload": upload(&s, &film_2).await },
        text("workflow.json", "{\"v\":2}"),
        { "action": "delete", "path": "assets" },
        text("later.txt", "x"),
    ]);
    let two = s
        .ok("dev", "POST", "/commits", commit("two", actions))
        .await;
    assert_eq!(two["parent"], first.as_str());

    // One file goes back, the others stay.
    let body =
        json!({ "branch": "work", "commit": first, "paths": [{ "path": "片/intro cut.mp4" }] });
    let back = s.ok("dev", "POST", "/restore", body).await;
    assert_eq!(changed(&back), ["modified 片/intro cut.mp4"]);
    let now = back["commit"].as_str().unwrap();
    assert_eq!(
        pointer(&s, now, "片/intro cut.mp4"),
        pointer(&s, &first, "片/intro cut.mp4")
    );
    assert_eq!(s.server_file(now, "workflow.json"), "{\"v\":2}");
    let subject = repo(&s).text(&["log", "-1", "--format=%s", now]).unwrap();
    assert_eq!(
        subject,
        format!("Restore `片/intro cut.mp4` to {}", &first[..10])
    );

    // Everything: first as a preview, then for real.
    let mut body = json!({ "branch": "work", "commit": first, "everything": true, "head": now, "dry_run": true });
    let preview = s.ok("dev", "POST", "/restore", body.clone()).await;
    let expected = [
        "added assets/ab/car",
        "deleted later.txt",
        "modified workflow.json",
    ];
    assert_eq!(changed(&preview), expected);
    assert_eq!(s.server_sha("work").as_deref(), Some(now));
    body["dry_run"] = json!(false);
    let all = s.ok("dev", "POST", "/restore", body).await;
    assert_eq!(changed(&all), expected);
    let same = |rev: &str| repo(&s).text(&["rev-parse", &format!("{rev}^{{tree}}")]);
    assert_eq!(same("work").unwrap(), same(&first).unwrap());

    // Nothing left to do is not another commit.
    let body = json!({ "branch": "work", "commit": first, "everything": true });
    let none = s.ok("dev", "POST", "/restore", body).await;
    assert_eq!(
        (&none["created"], &none["commit"]),
        (&json!(false), &all["commit"])
    );

    // The restore can be taken back as well, and git-lfs gets the content.
    let body = json!({ "branch": "work", "commit": two["commit"], "everything": true });
    s.ok("dev", "POST", "/restore", body).await;
    if !lfs_is_missing() {
        let to = s.root.join("clone");
        let at = to.to_str().unwrap();
        let from = url(&s, "rep");
        git_ok(&s.root, &["clone", "-q", "-n", &from, at]).await;
        git_ok(&to, &["lfs", "install", "--local"]).await;
        git_ok(&to, &["checkout", "-q", "work"]).await;
        assert!(std::fs::read(to.join("片/intro cut.mp4")).unwrap() == film_2);
        assert_eq!(git_ok(&to, &["status", "--porcelain"]).await, "");
        git_ok(&to, &["checkout", "-q", &first]).await;
        assert!(std::fs::read(to.join("片/intro cut.mp4")).unwrap() == film_1);
        assert!(std::fs::read(to.join("assets/ab/car")).unwrap() == model);
        assert_eq!(git_ok(&to, &["status", "--porcelain"]).await, "");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rules_of_a_push_hold_for_commits_and_restores() {
    let s = start().await;
    let on =
        |branch: &str| json!({ "branch": branch, "message": "m", "actions": [text("a.txt", "x")] });
    // `main` is protected, a reporter may not write, a guest sees nothing.
    assert_eq!(s.api("dev", "POST", "/commits", on("main")).await.0, 403);
    assert_eq!(s.api("rep", "POST", "/commits", on("main")).await.0, 403);
    let back = json!({ "branch": "main", "commit": "main", "everything": true });
    assert_eq!(s.api("dev", "POST", "/restore", back.clone()).await.0, 403);
    assert_eq!(s.api("rep", "POST", "/restore", back).await.0, 403);
    let at = format!("/api/repos/{REPO}/uploads");
    assert_eq!(raw(&s, Some("rep"), "POST", &at, &[], vec![1]).await.0, 403);
    assert_eq!(raw(&s, None, "POST", &at, &[], vec![1]).await.0, 401);
    s.ok("max", "POST", "/commits", on("main")).await;

    // Somebody else's lock holds for both.
    work(&s).await;
    let first = s.server_sha("work").unwrap();
    let edit =
        |t: &str| json!({ "branch": "work", "message": "m", "actions": [text("notes.txt", t)] });
    s.ok("dev", "POST", "/commits", edit("second\n")).await;
    s.ok("dev2", "POST", "/locks", json!({ "path": "notes.txt" }))
        .await;
    let head = s.server_sha("work").unwrap();
    let (status, why) = s.api("dev", "POST", "/commits", edit("third\n")).await;
    assert_eq!(status, 403);
    assert!(why["error"].as_str().unwrap().contains("locked by `dev2`"));
    let back = json!({ "branch": "work", "commit": first, "everything": true });
    assert_eq!(s.api("dev", "POST", "/restore", back.clone()).await.0, 403);
    assert_eq!(s.server_sha("work").unwrap(), head);
    s.ok("dev2", "POST", "/restore", back).await;

    // A branch that moved is not overwritten.
    let mut late = edit("late\n");
    late["head"] = json!(head);
    assert_eq!(s.api("dev2", "POST", "/commits", late).await.0, 409);

    s.set("push_rules", json!({ "commit_message": "^ART-" }))
        .await;
    assert_eq!(s.api("dev2", "POST", "/commits", edit("x")).await.0, 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_happens_as_a_whole_or_not_at_all() {
    let s = start().await;
    work(&s).await;
    let head = s.server_sha("work");
    let gone = json!({ "oid": "0".repeat(64), "size": 5 });
    let up = upload(&s, b"hello").await;
    let wrong = json!({ "oid": up["oid"], "size": 6 });
    for (action, want) in [
        (json!({ "action": "put", "path": "x" }), 400),
        (
            json!({ "action": "put", "path": "x", "text": "a", "base64": "YQ==" }),
            400,
        ),
        (json!({ "action": "put", "path": "x", "base64": "?" }), 400),
        (json!({ "action": "put", "path": "x", "upload": gone }), 404),
        (
            json!({ "action": "put", "path": "x", "upload": wrong }),
            400,
        ),
        (
            json!({ "action": "create", "path": "a.txt", "text": "" }),
            409,
        ),
        (
            json!({ "action": "update", "path": "b.txt", "text": "" }),
            404,
        ),
        (json!({ "action": "delete", "path": "b.txt" }), 404),
        (
            json!({ "action": "move", "from": "a.txt", "to": "notes.txt" }),
            409,
        ),
        (text("a.txt/b", ""), 409),
        (text("../x", ""), 400),
        (text("/x", ""), 400),
        (text("d/.GIT/config", ""), 400),
        (
            json!({ "action": "put", "path": "x", "text": "", "txet": "" }),
            422,
        ),
    ] {
        let body =
            json!({ "branch": "work", "message": "m", "actions": [text("ok.txt", "ok"), action] });
        let (status, why) = s.api("dev", "POST", "/commits", body).await;
        assert_eq!(status, want, "{action}: {why}");
    }
    for (body, want) in [
        (json!({ "branch": "work", "commit": "main" }), 400),
        (
            json!({ "branch": "work", "commit": "main", "everything": true, "paths": [{ "path": "a.txt" }] }),
            400,
        ),
        (
            json!({ "branch": "work", "commit": "", "everything": true }),
            404,
        ),
        (
            json!({ "branch": "work", "commit": "nope", "everything": true }),
            404,
        ),
        (
            json!({ "branch": "gone", "commit": "main", "everything": true }),
            404,
        ),
        (
            json!({ "branch": "work", "commit": "main", "paths": [{ "path": "notes.txt" }] }),
            404,
        ),
    ] {
        let (status, why) = s.api("dev", "POST", "/restore", body.clone()).await;
        assert_eq!(status, want, "{body}: {why}");
    }
    let new = |more: Value| {
        let mut body = json!({ "branch": "new", "message": "m", "actions": [text("n", "")] });
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        body
    };
    assert_eq!(
        s.api("dev", "POST", "/commits", new(json!({}))).await.0,
        404
    );
    let taken = json!({ "branch": "work", "start": "main" });
    assert_eq!(s.api("dev", "POST", "/commits", new(taken)).await.0, 409);
    assert_eq!(
        s.api("dev", "POST", "/commits", new(json!({ "message": " " })))
            .await
            .0,
        400
    );
    assert_eq!(s.server_sha("work"), head);
    assert_eq!(s.server_sha("new"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_and_directories_are_moved_replaced_and_restored() {
    let s = start().await;
    work(&s).await;
    let send = |actions: Value| json!({ "branch": "work", "message": "m", "actions": actions });
    let tool = json!({ "action": "put", "path": "d/tool.sh", "text": "#!", "executable": true });
    let first = s
        .ok(
            "dev",
            "POST",
            "/commits",
            send(json!([tool, text("d/e/f", "1"), text("dx", "2")])),
        )
        .await["commit"]
        .clone();
    let actions = json!([
        { "action": "move", "from": "d", "to": "k/d" },
        text("k/d/tool.sh", "#!2"),
        // A file where the directory was.
        text("d", "3"),
    ]);
    let moved = s.ok("dev", "POST", "/commits", send(actions)).await;
    assert_eq!(
        changed(&moved),
        [
            "added d",
            "deleted d/e/f",
            "deleted d/tool.sh",
            "added k/d/e/f",
            "added k/d/tool.sh"
        ]
    );
    let mode = repo(&s).text(&["ls-tree", "work", "k/d/tool.sh"]).unwrap();
    assert!(mode.starts_with("100755"), "{mode}");

    // Under its new name, from the one it had then.
    let body =
        json!({ "branch": "work", "commit": first, "paths": [{ "path": "k/d", "from": "d" }] });
    let back = s.ok("dev", "POST", "/restore", body).await;
    assert_eq!(changed(&back), ["modified k/d/tool.sh"]);
    let body = json!({ "branch": "work", "commit": first, "paths": [{ "path": "d" }] });
    let back = s.ok("dev", "POST", "/restore", body).await;
    assert_eq!(
        changed(&back),
        ["deleted d", "added d/e/f", "added d/tool.sh"]
    );
    assert_eq!(s.server_file("work", "dx"), "2");
}

#[tokio::test(flavor = "multi_thread")]
async fn content_is_kept_where_the_attributes_say() {
    let s = start().await;
    work(&s).await;
    let glb = |content: Value| {
        let mut file = json!({ "action": "put", "path": "m.glb" });
        file.as_object_mut()
            .unwrap()
            .extend(content.as_object().unwrap().clone());
        json!({ "branch": "work", "message": "m", "actions": [file] })
    };
    // Without a rule even an upload is an ordinary file.
    let up = upload(&s, b"\0one").await;
    let plain = s
        .ok("dev", "POST", "/commits", glb(json!({ "upload": up })))
        .await;
    assert_eq!(
        repo(&s).file_at("work", "m.glb").unwrap().unwrap(),
        b"\0one"
    );

    // With one, the files that are here move too, and so does short content.
    let body = json!({ "branch": "work", "message": "m", "lfs_track": ["*.glb"] });
    let tracked = s.ok("dev", "POST", "/commits", body.clone()).await;
    assert_eq!(
        changed(&tracked),
        ["added .gitattributes", "modified m.glb"]
    );
    assert_eq!(pointer(&s, "work", "m.glb").unwrap().size, 4);
    assert_eq!(
        s.ok("dev", "POST", "/commits", body).await["created"],
        false
    );
    s.ok(
        "dev",
        "POST",
        "/commits",
        glb(json!({ "base64": "AHR3bw==" })),
    )
    .await;
    assert_eq!(pointer(&s, "work", "m.glb").unwrap().size, 4);

    // Without the rule again, however it goes, the content is back in git.
    let rules = json!({ "branch": "work", "message": "m", "actions": [{ "action": "delete", "path": ".gitattributes" }] });
    let off = s.ok("dev", "POST", "/commits", rules).await;
    assert_eq!(changed(&off), ["deleted .gitattributes", "modified m.glb"]);
    assert_eq!(
        repo(&s).file_at("work", "m.glb").unwrap().unwrap(),
        b"\0two"
    );
    let paths = json!([{ "path": ".gitattributes" }]);
    let on = json!({ "branch": "work", "commit": tracked["commit"], "paths": paths });
    let on = s.ok("dev", "POST", "/restore", on).await;
    assert_eq!(changed(&on), ["added .gitattributes", "modified m.glb"]);
    assert_eq!(pointer(&s, "work", "m.glb").unwrap().size, 4);

    // A version from before the rule comes back as a large file ...
    let paths = json!([{ "path": "m.glb" }]);
    let old = json!({ "branch": "work", "commit": plain["commit"], "paths": paths });
    s.ok("dev", "POST", "/restore", old).await;
    assert_eq!(
        pointer(&s, "work", "m.glb").unwrap().oid,
        up["oid"].as_str().unwrap()
    );
    // ... and one whose content is gone does not come back at all.
    let other = glb(json!({ "base64": "AHR3bw==" }));
    s.ok("dev", "POST", "/commits", other).await;
    let store = s.state.projects.store.lfs(REPO).unwrap();
    std::fs::remove_file(store.path(up["oid"].as_str().unwrap()).unwrap()).unwrap();
    // Something else can still be done, a new rule included.
    let now = pointer(&s, "work", "m.glb").unwrap();
    std::fs::remove_file(store.path(&now.oid).unwrap()).unwrap();
    let body = json!({ "branch": "work", "message": "m", "lfs_track": ["*.mov"], "actions": [text("n", "")] });
    let rule = s.ok("dev", "POST", "/commits", body).await;
    assert_eq!(changed(&rule), ["modified .gitattributes", "added n"]);
    let before = s.server_sha("work");
    let lost = json!({ "branch": "work", "commit": tracked["commit"], "everything": true });
    assert_eq!(s.api("dev", "POST", "/restore", lost).await.0, 409);
    assert_eq!(s.server_sha("work"), before);

    let limit = json!({ "enabled": true, "max_file_size_mb": 1 });
    s.set("lfs", limit).await;
    let at = format!("/api/repos/{REPO}/uploads");
    let big = vec![0u8; (1 << 20) + 1];
    assert_eq!(raw(&s, Some("dev"), "POST", &at, &[], big).await.0, 413);
    s.set("lfs", json!({ "enabled": false, "max_file_size_mb": 1 }))
        .await;
    assert_eq!(raw(&s, Some("dev"), "POST", &at, &[], vec![1]).await.0, 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_repository_gets_its_first_commit() {
    let s = start().await;
    let path = s.state.config.repo_path(REPO).unwrap();
    crate::project::git::Git::open(&path)
        .unwrap()
        .run(&["update-ref", "-d", "refs/heads/main"])
        .unwrap();
    let on = |branch: &str| json!({ "branch": branch, "message": "m", "lfs_track": ["*.mp4"], "actions": [text("a", "1")] });
    assert_eq!(s.api("max", "POST", "/commits", on("other")).await.0, 409);
    let first = s.ok("max", "POST", "/commits", on("main")).await;
    assert_eq!(
        (&first["parent"], &first["created"]),
        (&Value::Null, &json!(true))
    );
    assert_eq!(s.server_file("main", "a"), "1");
}
