//! The Git wire protocol ✓ — the half that talks to a client ✓.
//!
//! `[FACT]` Git's smart HTTP protocol is **pkt-lines** ✓: a packet is
//! four hex digits saying how long it is ✓ (the four digits included ✓)
//! followed by that many bytes of payload ✓. `0000` is the **flush**
//! packet ✓ and ends a section ✓.
//!
//! `[FACT]` The first thing a client fetches is the **advertisement**
//! ✓: `GET /repo.git/info/refs?service=git-upload-pack` ✓ ⇒ the answer
//! starts with a **service line** ✓ (`001e# service=git-upload-pack` ✓)
//! then a flush ✓, then one packet per ref ✓, then a flush ✓.
//!
//! `[FACT]` The **capabilities** ride on the **first** ref's line ✓ —
//! after a NUL ✓ — and every other ref's line has no capabilities ✓.
//!
//! `[INFERENCE]` And they must be **only the ones we really implement**
//! ✓: a client that sees `side-band-64k` ✓ will expect the pack to
//! arrive **inside side-band packets** ✓ ⇒ announcing it and then
//! sending a bare pack is how a client breaks ✓.

use crate::error::{GitGitError, Result};

use super::refs::Refs;

/// The four bytes of a flush packet ✓.
pub const FLUSH: [u8; 4] = *b"0000";

/// One packet ✓ — its length prefix and its payload ✓.
pub fn pkt_line(payload: &[u8]) -> Vec<u8> {
    let length = payload.len() + 4;
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(format!("{length:04x}").as_bytes());
    out.extend_from_slice(payload);
    out
}

/// The service line that opens an advertisement ✓.
///
/// `[FACT]` Its length is fixed ✓ — the payload is
/// `# service=git-upload-pack\n` ✓ — but the payload differs per service
/// ✓ ⇒ the length is computed ✓.
pub fn service_announcement(service: &str) -> Vec<u8> {
    pkt_line(format!("# service={service}\n").as_bytes())
}

/// The capabilities this implementation announces ✓.
///
/// `[FACT]` Each one is something this code really does ✓ — see
/// ADR-0026's G4 lane ✓:
///
/// - `multi_ack` ✓ — the negotiation may acknowledge several rounds ✓;
/// - `multi_ack_detailed` ✓ — **required** ✓: git's own `upload-pack`
///   refuses `--stateless-rpc` without it ✓ ("the option
///   '--stateless-rpc' requires 'multi_ack_detailed'" ✓), so an
///   advertisement without it breaks every fetch ✓;
/// - `thin-pack` ✓ — the pack may leave out the objects the client
///   already has ✓;
/// - `ofs-delta` ✓ — a delta may name its base by offset ✓;
/// - `side-band-64k` ✓ — the pack travels inside side-band packets ✓;
/// - `agent=…` ✓ — the server says who it is ✓.
pub const UPLOAD_CAPABILITIES: &str =
    "multi_ack multi_ack_detailed thin-pack ofs-delta side-band-64k agent=gitgit";

/// The capabilities **receive-pack** advertises ✓ — the ones **git's
/// binary** honours ✓.
///
/// `[FACT]` The two services have **different** capability lists ✓:
/// `multi_ack` is upload-pack's ✓, and `report-status` ✓ `delete-refs` ✓
/// `atomic` ✓ `quiet` are receive-pack's ✓.
///
/// `[INFERENCE]` Advertising a capability the service does not have is a
/// promise the client will rely on ✓ so the list must be **that service's** ✓.
///
/// `[FACT]` **This** list is the one **git's binary** honours ✓ ⇒ it is
/// what goes out on the **old** path ✓ ⇒ and the **own** path advertises
/// [`OUR_RECEIVE_CAPABILITIES`] ✓ ⇒ because that is the list **this
/// repository** honours ✓ (ADR-0026's G4 lane ✓).
pub const RECEIVE_CAPABILITIES: &str =
    "report-status report-status-v2 delete-refs side-band-64k ofs-delta atomic quiet agent=gitgit";

/// The capabilities **this repository's own** receive-pack advertises ✓.
///
/// `[FACT]` The list must be **what the implementation honours** ✓ ⇒ an
/// advertised capability is a **promise** the client will rely on ✓ ⇒
///
/// - `report-status` ✓ — the answer is the **report-status** section ✓;
/// - `delete-refs` ✓ — an all-zero new id **deletes** the ref ✓;
/// - `side-band-64k` ✓ — the answer may travel in **channel 1** ✓;
/// - `ofs-delta` ✓ — the client's pack may carry **offset deltas** ✓ and
///   they are resolved ✓;
/// - `agent=gitgit` ✓ — the server says who it is ✓.
///
/// `[FACT]` Two are **missing** ✓ and **must** stay missing ✓:
/// `atomic` ✓ — the refs move **one at a time** ✓ ⇒ a failure halfway
/// leaves the earlier ones moved ✓ ⇒ so an all-or-nothing push is **not**
/// what this implementation does ✓ ⇒ advertising it would be a promise it
/// does not keep ✓.
/// `report-status-v2` ✓ — the report is the **version one** shape ✓ ⇒ so
/// the version two shape is not the one that goes out ✓.
pub const OUR_RECEIVE_CAPABILITIES: &str =
    "report-status delete-refs side-band-64k ofs-delta agent=gitgit";

/// The capabilities of one service ✓.
pub fn capabilities_for(service: &str) -> &'static str {
    match service {
        "git-receive-pack" => RECEIVE_CAPABILITIES,
        _ => UPLOAD_CAPABILITIES,
    }
}

/// The advertisement for one service ✓.
///
/// `[FACT]` The **first** ref's line carries the capabilities ✓ — after
/// a NUL ✓ — and the rest carry none ✓. `[FACT]` A repository with **no**
/// refs still gets one line ✓ — a zero id with the name
/// `capabilities^{}` ✓ — because that is how a client learns the server
/// is alive and what it can do ✓.
pub fn advertise(service: &str, refs: &[(String, String)]) -> Vec<u8> {
    advertise_with(capabilities_for(service), refs)
}

/// The advertisement with **these** capabilities ✓.
///
/// `[FACT]` The capabilities ride on the **first** ref ✓ ⇒ and they are
/// **given** here ✓ ⇒ not derived ✓ ⇒ because the caller may have to
/// **add** one ✓ ⇒ `symref=HEAD:<target>` ✓ ⇒ which says which branch
/// `HEAD` names ✓ ⇒ and a client picks its **initial branch** from it ✓
/// ⇒ so dropping it would make the client guess ✓.
pub fn advertise_with(capabilities: &str, refs: &[(String, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    if refs.is_empty() {
        let mut line = Vec::new();
        line.extend_from_slice(b"0000000000000000000000000000000000000000 capabilities^{}");
        line.push(0);
        line.extend_from_slice(capabilities.as_bytes());
        line.push(b'\n');
        out.extend_from_slice(&pkt_line(&line));
    } else {
        for (index, (name, id)) in refs.iter().enumerate() {
            let mut line = Vec::new();
            line.extend_from_slice(id.as_bytes());
            line.push(b' ');
            line.extend_from_slice(name.as_bytes());
            if index == 0 {
                line.push(0);
                line.extend_from_slice(capabilities.as_bytes());
            }
            line.push(b'\n');
            out.extend_from_slice(&pkt_line(&line));
        }
    }
    out.extend_from_slice(&FLUSH);
    out
}

/// The advertisement of a repository ✓.
///
/// `[FACT]` The refs are listed **sorted by name** ✓ — that is the
/// order Git uses ✓ — and `HEAD` sorts **first** ✓ because
/// it starts with a capital letter ✓.
///
/// `[FACT]` `HEAD` is advertised **with the capabilities** ✓ — that is how a
/// client learns which branch is the default one ✓ — via the
/// `symref=HEAD:<target>` capability ✓.
///
/// `[FACT]` A repository with **no** refs gets one line only ✓ — a zero id
/// with the name `capabilities^{}` ✓ — and no `HEAD` ✓, because
/// an unborn branch has no id ✓.
pub fn advertise_repo(service: &str, refs: &Refs) -> Result<Vec<u8>> {
    advertise_repo_with(capabilities_for(service), refs)
}

/// The advertisement of a repository ✓ — with **these** capabilities ✓.
///
/// `[FACT]` The capabilities are **given** ✓ ⇒ not derived ✓ ⇒ because
/// the **server** knows which implementation will answer the push ✓ ⇒
/// and the client must be told what **that** one honours ✓ ⇒ ⇒ the list
/// and the implementation have to **agree** ✓ ⇒ ⇒ so the caller picks
/// the list that matches the code that will run ✓.
pub fn advertise_repo_with(capabilities: &str, refs: &Refs) -> Result<Vec<u8>> {
    let mut list = refs.all_refs()?;
    let head = refs.head()?;
    let mut capabilities = String::from(capabilities);
    if let Some((target, id)) = head {
        capabilities.push_str(" symref=HEAD:");
        capabilities.push_str(&target);
        capabilities.push_str(" object-format=sha1");
        list.push(("HEAD".to_string(), id));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    // `[FACT]` The capabilities computed **here** ✓ — with the
    // `symref=HEAD:` ✓ — are the ones that go out ✓ ⇒ passing them on
    // is the only way the client learns which branch `HEAD` names ✓.
    Ok(advertise_with(&capabilities, &list))
}

/// Read one packet from `bytes` ✓.
///
/// `[FACT]` Returns the payload ✓, `None` at a **flush** ✓, and an
/// error when the stream is malformed ✓ — a length that is not four hex
/// digits ✓ or a packet that runs past the end ✓.
pub fn read_pkt_line(bytes: &[u8], at: &mut usize) -> Result<Option<Vec<u8>>> {
    if *at + 4 > bytes.len() {
        return Err(bad("the pkt-line stream ends in the middle of a header"));
    }
    let header = &bytes[*at..*at + 4];
    let length = usize::from_str_radix(
        std::str::from_utf8(header).map_err(|_| bad("a pkt-line header is not text"))?,
        16,
    )
    .map_err(|_| bad("a pkt-line header is not hexadecimal"))?;
    if length == 0 {
        *at += 4;
        return Ok(None);
    }
    if length < 4 {
        return Err(bad("a pkt-line says it is shorter than its own header"));
    }
    let end = *at + length;
    if end > bytes.len() {
        return Err(bad("a pkt-line runs past the end of the stream"));
    }
    let payload = bytes[*at + 4..end].to_vec();
    *at = end;
    Ok(Some(payload))
}

/// A pkt-line that cannot be read.
fn bad(message: &str) -> GitGitError {
    GitGitError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.to_string(),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_temp(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-proto-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `[FACT]` A packet's length counts **the four digits too** ✓.
    #[test]
    fn a_packet_says_how_long_it_is() {
        assert_eq!(pkt_line(b""), b"0004".to_vec());
        assert_eq!(pkt_line(b"a"), b"0005a".to_vec());
        assert_eq!(pkt_line(b"abc"), b"0007abc".to_vec());
    }

    /// `[FACT]` The service line is the one git sends ✓ ⇒ its length is
    /// fixed by the payload's length ✓.
    #[test]
    fn the_service_line_is_the_one_git_sends() {
        let line = service_announcement("git-upload-pack");
        assert_eq!(
            line,
            b"001e# service=git-upload-pack\n".to_vec(),
            "the service line must be byte-identical to git's"
        );
    }

    /// `[FACT]` The capabilities ride on the **first** ref ✓ — after a
    /// NUL ✓ — and the others carry none ✓.
    #[test]
    fn the_capabilities_ride_on_the_first_ref() {
        // `[FACT]` The pairs are (name, id) ✓ — the same shape
        // `Refs::all_refs` returns ✓.
        let refs = vec![
            (
                "refs/heads/a".to_string(),
                "1111111111111111111111111111111111111111".to_string(),
            ),
            (
                "refs/heads/b".to_string(),
                "2222222222222222222222222222222222222222".to_string(),
            ),
        ];
        let bytes = advertise("git-upload-pack", &refs);
        let mut at = 0usize;
        // The first ref ✓.
        let first = read_pkt_line(&bytes, &mut at).unwrap().unwrap();
        let first = String::from_utf8_lossy(&first);
        assert!(
            first.contains('\0'),
            "the first ref must carry the capabilities: {first}"
        );
        assert!(first.contains("multi_ack"), "got: {first}");
        // `[FACT]` `multi_ack_detailed` is **not optional** ✓: git's own
        // upload-pack refuses `--stateless-rpc` without it ✓ ⇒ an
        // advertisement without it breaks every fetch ✓.
        assert!(
            first.contains("multi_ack_detailed"),
            "the advertisement must carry multi_ack_detailed: {first}"
        );
        // The second ref ✓ — and it carries none ✓.
        let second = read_pkt_line(&bytes, &mut at).unwrap().unwrap();
        let second = String::from_utf8_lossy(&second);
        assert!(
            !second.contains('\0'),
            "only the first ref carries capabilities: {second}"
        );
        // And the advertisement ends with a flush ✓.
        assert!(read_pkt_line(&bytes, &mut at).unwrap().is_none());
    }

    /// `[FACT]` The two services advertise **different** capabilities ✓:
    /// `multi_ack` is upload-pack's ✓, `report-status` is receive-pack's ✓.
    #[test]
    fn each_service_advertises_its_own_capabilities() {
        let refs = vec![(
            "refs/heads/main".to_string(),
            "1111111111111111111111111111111111111111".to_string(),
        )];
        let upload = String::from_utf8_lossy(&advertise("git-upload-pack", &refs)[..]).to_string();
        let receive =
            String::from_utf8_lossy(&advertise("git-receive-pack", &refs)[..]).to_string();
        assert!(upload.contains("multi_ack_detailed"), "got: {upload}");
        assert!(!receive.contains("multi_ack"), "got: {receive}");
        assert!(receive.contains("report-status"), "got: {receive}");
    }

    /// `[FACT]` The **own** receive-pack advertises **only** what it
    /// honours ✓ ⇒ `atomic` is **not** in the list ✓ ⇒ because the refs
    /// move **one at a time** ✓ ⇒ ⇒ and `report-status-v2` is **not** in
    /// it ✓ ⇒ because the report is the **version one** shape ✓.
    ///
    /// `[INFERENCE]` An advertised capability is a **promise** ✓ ⇒ a test
    /// that only checked a capability was **present** would never catch a
    /// promise that is **broken** ✓ ⇒ ⇒ so this one checks the ones that
    /// must be **absent** ✓ ⇒ ⇒ and those are the ones that would make a
    /// client rely on something this implementation does not do ✓.
    #[test]
    fn the_own_receive_pack_does_not_advertise_what_it_does_not_do() {
        assert!(
            !OUR_RECEIVE_CAPABILITIES.contains("atomic"),
            "the own receive-pack does not move the refs all-or-nothing: {OUR_RECEIVE_CAPABILITIES}"
        );
        assert!(
            !OUR_RECEIVE_CAPABILITIES.contains("report-status-v2"),
            "the own receive-pack writes the version one report: {OUR_RECEIVE_CAPABILITIES}"
        );
        for promised in ["report-status", "delete-refs", "side-band-64k"] {
            assert!(
                OUR_RECEIVE_CAPABILITIES.contains(promised),
                "the own receive-pack does honour {promised}: {OUR_RECEIVE_CAPABILITIES}"
            );
        }
        // The bytes that go out must be **that** list ✓ ⇒ so a test that
        // only read the constant would not catch a caller that sends
        // another one ✓.
        let refs = vec![(
            "refs/heads/main".to_string(),
            "1111111111111111111111111111111111111111".to_string(),
        )];
        let body =
            String::from_utf8_lossy(&advertise_with(OUR_RECEIVE_CAPABILITIES, &refs)).to_string();
        assert!(body.contains("report-status"), "got: {body}");
        assert!(!body.contains("atomic"), "got: {body}");
    }

    /// `[FACT]` An empty repository still gets one line ✓ — a zero id
    /// with the name `capabilities^{}` ✓.
    #[test]
    fn an_empty_repository_still_answers() {
        let bytes = advertise("git-upload-pack", &[]);
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains("0000000000000000000000000000000000000000 capabilities^{}"),
            "an empty repository must still answer: {text}"
        );
    }

    /// `[FACT]` The advertisement says **which branch `HEAD` names** ✓
    /// ⇒ via the `symref=HEAD:<target>` capability ✓ ⇒ and a client
    /// picks its **initial branch** from it ✓ ⇒ so dropping it would
    /// make the client guess ✓ ⇒ and guess **wrong** when several refs
    /// point at the same object ✓.
    #[test]
    fn the_advertisement_says_which_branch_head_names() {
        let dir = unique_temp("symref");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        std::fs::write(repo.join("a.txt"), "a\n").unwrap();
        assert!(std::process::Command::new("git")
            .args(["add", "-A"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        assert!(std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "one",
            ])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());

        let refs = Refs::open(&repo.join(".git"));
        let bytes = advertise_repo("git-upload-pack", &refs).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let head = refs.head().unwrap().unwrap();
        assert!(
            text.contains(&format!("symref=HEAD:{}", head.0)),
            "the advertisement must say which branch HEAD names: {text}"
        );
    }
    /// `[FACT]` **Real Git is the oracle** ✓ — the advertisement git
    /// writes for a real repository ✓ and the one this module writes ✓
    /// must carry **the same refs** ✓.
    #[test]
    fn our_advertisement_carries_the_same_refs_as_gits() {
        let dir = unique_temp("oracle");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        std::fs::write(repo.join("a.txt"), "a\n").unwrap();
        assert!(std::process::Command::new("git")
            .args(["add", "-A"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        assert!(std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "one",
            ])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());

        // What git advertises ✓.
        let out = std::process::Command::new("git")
            .args([
                "upload-pack",
                "--stateless-rpc",
                "--advertise-refs",
                repo.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "git upload-pack failed");
        let git_bytes = out.stdout;

        // What this module advertises ✓ — over the **same** repository ✓.
        let refs = Refs::open(&repo.join(".git"));
        let ours = advertise_repo("git-upload-pack", &refs).unwrap();

        // The ref lines have to be the same ✓ (the capabilities may
        // differ ✓ — git says what it does ✓, we say what we do ✓).
        let git_refs = ref_lines(&git_bytes);
        let our_refs = ref_lines(&ours);
        assert_eq!(our_refs, git_refs, "the advertised refs differ");
        assert!(!git_refs.is_empty(), "the fixture advertised nothing");

        fn ref_lines(bytes: &[u8]) -> Vec<String> {
            let mut at = 0usize;
            let mut out = Vec::new();
            // A flush ends a section, not the stream ✓ ⇒ the loop keeps
            // going ✓ until the bytes run out ✓.
            while at < bytes.len() {
                let Some(payload) = read_pkt_line(bytes, &mut at).unwrap() else {
                    continue;
                };
                let text = String::from_utf8_lossy(&payload);
                if text.starts_with('#') {
                    continue;
                }
                // The capabilities live after the NUL ✓ ⇒ cut them off ✓.
                let line = text.split('\0').next().unwrap_or("").trim().to_string();
                if !line.is_empty() {
                    out.push(line);
                }
            }
            out
        }
    }
}
