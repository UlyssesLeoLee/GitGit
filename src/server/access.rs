//! Who is asking, and may they — for both HTTP surfaces (ADR-0031).
//!
//! The Git routes and the REST API answer in different formats, but they
//! must never **decide** differently. Both go through [`authenticate`]
//! and [`crate::identity::Directory::decide`].

use axum::http::header::AUTHORIZATION;
use axum::http::HeaderMap;
use base64::Engine;

use crate::error::{GitGitError, Result};
use crate::identity::{now_unix_ms, Decision, Principal, Role, Scope};
use crate::server::auth::check_basic;
use crate::server::http::AppState;

/// Turn the request's credential into a [`Principal`].
///
/// - no credential ⇒ [`Principal::Anonymous`];
/// - the bootstrap administrator ⇒ [`Principal::Root`], **without**
///   reading the identity store, so a damaged store cannot lock out the
///   one account that can repair it;
/// - a token, as `Basic user:token` (what git sends) or `Bearer token`;
/// - anything else ⇒ [`GitGitError::Unauthenticated`]. A bad credential
///   is never downgraded to anonymous: the caller believes they are
///   signed in, and has to be told that they are not.
pub fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<Principal> {
    let Some(value) = headers.get(AUTHORIZATION) else {
        return Ok(Principal::Anonymous);
    };
    let root = state.admin.current();
    if check_basic(headers, &root) {
        return Ok(Principal::Root {
            name: root.user.clone(),
        });
    }
    let value = value.to_str().map_err(|_| GitGitError::Unauthenticated)?;
    let (user, secret) = parse(value).ok_or(GitGitError::Unauthenticated)?;
    state
        .identity
        .load()?
        .authenticate(user.as_deref(), &secret, now_unix_ms())
        .ok_or(GitGitError::Unauthenticated)
}

/// `(user, secret)` from an `Authorization` value. A bearer token names
/// no user.
fn parse(value: &str) -> Option<(Option<String>, String)> {
    let (scheme, rest) = value.split_once(' ')?;
    let rest = rest.trim();
    if scheme.eq_ignore_ascii_case("bearer") {
        return Some((None, rest.to_string()));
    }
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(rest)
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let (user, secret) = text.split_once(':')?;
    Some((Some(user.to_string()), secret.to_string()))
}

/// Decide whether `who` may act on `repo`. Administrators are answered
/// without reading the store, for the same reason as above.
pub fn decide(
    state: &AppState,
    who: &Principal,
    repo: &str,
    needed: Role,
    scope: Scope,
) -> Result<Decision> {
    if matches!(who, Principal::Root { .. }) {
        return Ok(Decision::Allow);
    }
    Ok(state.identity.load()?.decide(who, repo, needed, scope))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn basic_and_bearer_are_read_and_anything_else_is_not() {
        let basic = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("alice:ggp_a:b")
        );
        assert_eq!(
            parse(&basic),
            Some((Some("alice".into()), "ggp_a:b".into()))
        );
        assert_eq!(parse("bearer ggp_x"), Some((None, "ggp_x".into())));
        for bad in ["", "Basic", "Basic !!!", "Digest abc", "Basic YWxpY2U="] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }
}
