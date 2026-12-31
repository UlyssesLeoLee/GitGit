//! The web console, served by the server itself: one program and one port
//! are a whole installation (ADR-0034).

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

use crate::server::http::AppState;

/// Answer a browser. A path that is no file is an address inside the
/// console, which finds its own page.
pub(crate) async fn serve(state: &AppState, method: &Method, uri: &Uri) -> Response {
    let Some(root) = state.config.console_dir.as_deref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !matches!(*method, Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if let Some(file) = file_of(root, uri.path()) {
        match tokio::fs::read(&file).await {
            Ok(content) => return page(content, content_type(&file), is_hashed(uri.path())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) if file.is_dir() => tracing::debug!(error = %e, "a folder of the console"),
            Err(e) => {
                tracing::error!(error = %e, file = %file.display(), "could not read the console");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        }
    }
    // A script that is gone must not be answered with a page: the browser
    // would report a syntax error in it.
    if is_hashed(uri.path()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(root.join("index.html")).await {
        Ok(content) => page(content, "text/html; charset=utf-8", false),
        Err(e) => {
            tracing::error!(error = %e, dir = %root.display(), "the console has no index.html");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

/// The build puts a digest of the content into these names.
fn is_hashed(path: &str) -> bool {
    path.starts_with("/assets/")
}

/// Only names the build produces. In particular nothing encoded, no `..`
/// and no drive letter, so the file is always below `root`.
fn file_of(root: &Path, path: &str) -> Option<PathBuf> {
    let relative = path.trim_start_matches('/');
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_');
    if relative.is_empty() || !relative.chars().all(plain) {
        return None;
    }
    let relative = Path::new(relative);
    relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| root.join(relative))
}

fn page(content: Vec<u8>, kind: &'static str, forever: bool) -> Response {
    let mut resp = Response::new(Body::from(content));
    let cache = if forever {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    for (name, value) in [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, cache),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        resp.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    resp
}

fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::server::{build_router, vault::FileVault};
    use axum::body::to_bytes;
    use axum::http::Request;
    use std::sync::Arc;
    use tower::ServiceExt;

    fn state(root: &Path, console: bool) -> AppState {
        let dist = root.join("console");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(dist.join("index.html"), "<html>console").unwrap();
        std::fs::write(dist.join("assets/app-1.js"), "run()").unwrap();
        std::fs::write(root.join("secret.txt"), "secret").unwrap();
        let mut config = Config::new("127.0.0.1:0", root.join("repos"), root.join("vault"));
        config.console_dir = console.then_some(dist);
        let vault = Arc::new(FileVault::new(&config.vault_file_root));
        AppState::new(config, vault)
    }

    async fn ask(state: &AppState, method: &str, path: &str) -> (u16, String, String) {
        let request = Request::builder().method(method).uri(path);
        let request = request.body(Body::empty()).unwrap();
        let resp = build_router(state.clone()).oneshot(request).await.unwrap();
        let status = resp.status().as_u16();
        let kind = resp.headers().get("content-type").cloned();
        let kind = kind.map(|v| v.to_str().unwrap().to_string());
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let body = String::from_utf8_lossy(&body).into_owned();
        (status, kind.unwrap_or_default(), body)
    }

    #[tokio::test]
    async fn the_console_is_served_beside_git_and_the_api() {
        let root = std::env::temp_dir().join(format!("gitgit-test-{}", uuid::Uuid::new_v4()));
        let s = state(&root, true);
        // Every address of the console, also after a reload.
        for path in [
            "/",
            "/admin/users",
            "/repos/demo",
            "/repos/demo/files/view?path=a.txt",
            "/repos/demo/merge_requests/1",
        ] {
            let (status, kind, body) = ask(&s, "GET", path).await;
            assert_eq!((status, body.as_str()), (200, "<html>console"), "{path}");
            assert!(kind.starts_with("text/html"), "{path}: {kind}");
        }
        let (status, kind, body) = ask(&s, "GET", "/assets/app-1.js").await;
        assert_eq!((status, body.as_str()), (200, "run()"));
        assert!(kind.starts_with("text/javascript"), "{kind}");
        assert_eq!(ask(&s, "GET", "/assets/gone.js").await.0, 404);
        // Git and the API are what they were.
        assert_eq!(ask(&s, "GET", "/api/health").await.0, 200);
        assert_eq!(ask(&s, "GET", "/api/nothing").await.2, "");
        let refs = "/repos/demo.git/info/refs?service=git-upload-pack";
        assert_eq!(ask(&s, "GET", refs).await.0, 401);
        assert_eq!(ask(&s, "POST", "/repos/demo/files").await.0, 400);
        assert_eq!(ask(&s, "POST", "/").await.0, 405);
        // Nothing outside the folder.
        for path in [
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/assets/../../secret.txt",
        ] {
            assert!(!ask(&s, "GET", path).await.2.contains("secret"), "{path}");
        }
        for path in ["/../x", "/a/../../x", "/C:/x", "/%2e%2e/x", "/a\\..\\x"] {
            assert_eq!(file_of(&root, path), None, "{path}");
        }

        let without = state(&root, false);
        assert_eq!(ask(&without, "GET", "/").await.0, 404);
        assert_eq!(ask(&without, "GET", "/repos/demo/files").await.0, 400);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
