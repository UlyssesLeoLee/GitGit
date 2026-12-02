//! The **upload-pack** service ✓ — the half that answers a fetch ✓.
//!
//! `[FACT]` A client POSTs its wishes to `POST /git-upload-pack` ✓ and
//! the body is **pkt-lines** ✓ — not raw lines ✓ (a bare line is
//! refused ✓: "fatal: protocol error: bad line length character: want" ✓).
//!
//! `[FACT]` The request has **two sections** ✓: the **wants** ✓ and then
//! the **haves** ✓ ⇒ and a **flush** stands between them ✓ ⇒ a request
//! that does not have that flush is refused ✓ ("expected to get object
//! ID, not 'done'" ✓).
//!
//! `[FACT]` The **first** want carries the **capabilities the client
//! wants** ✓ ⇒ the rest of that line is not part of the id ✓.
//!
//! `[FACT]` The server answers with the **ACK/NAK** section ✓ — and
//! those lines are **plain pkt-lines** ✓ ⇒ their first byte is **not** a
//! side-band channel ✓ ⇒ side-band only starts when the **pack** does ✓.
//!
//! `[FACT]` The **pack** travels in side-band **channel 1** ✓ ⇒ the
//! progress in **channel 2** ✓ ⇒ the errors in **channel 3** ✓ ⇒ and
//! the response ends with a **flush** ✓.

use crate::error::{GitGitError, Result};

use super::odb::ObjectStore;
use super::pack::PackWriter;
use super::protocol::{pkt_line, read_pkt_line, FLUSH};
use super::reachable::reachable;
use super::sha1::hex;

/// The most bytes one side-band packet carries ✓.
///
/// `[FACT]` A pkt-line's length is at most **65520** ✓ ⇒ the header takes
/// four ✓ ⇒ the channel byte takes one ✓ ⇒ what is left is **65515** ✓.
pub const SIDEBAND_PAYLOAD_MAX: usize = 65515;

/// The channel the **data** travels in ✓.
pub const CHANNEL_DATA: u8 = 1;

/// The channel the **progress** travels in ✓.
pub const CHANNEL_PROGRESS: u8 = 2;

/// The channel the **errors** travel in ✓.
pub const CHANNEL_ERROR: u8 = 3;

/// What the client asked for ✓.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Request {
    /// The objects the client wants ✓ — the first one may carry the
    /// client's capabilities ✓ ⇒ those are **not** part of the id ✓.
    pub wants: Vec<String>,
    /// The objects the client says it already has ✓.
    pub haves: Vec<String>,
    /// Whether the client said **done** ✓ — that it has everything it
    /// needs ✓ ⇒ the pack may go out now ✓.
    pub done: bool,
    /// The capabilities the **client asked for** ✓ — they ride on the
    /// **first** want ✓ ⇒ and the answer has to match them ✓.
    pub capabilities: Vec<String>,
}

impl Request {
    /// Whether the client asked for this capability ✓.
    pub fn wants_capability(&self, name: &str) -> bool {
        self.capabilities.iter().any(|c| c == name)
    }

    /// Whether the client understands the **detailed** acknowledgements
    /// ✓.
    ///
    /// `[FACT]` `multi_ack_detailed` is a **different** answer than
    /// `multi_ack` ✓ ⇒ a server that sends `ACK <sha> ready` to a client
    /// that asked for plain `multi_ack` says something the client does
    /// not understand ✓ ⇒ the detailed form is only sent when it was
    /// asked for ✓.
    pub fn wants_detailed_ack(&self) -> bool {
        self.wants_capability("multi_ack_detailed")
    }

    /// Whether the pack travels inside **side-band** packets ✓.
    ///
    /// `[FACT]` `side-band-64k` is a **promise** ✓ ⇒ a server that sends
    /// a side-band pack to a client that did not ask for one hands it
    /// bytes it cannot read ✓ ⇒ the pack is only wrapped when the client
    /// asked ✓.
    pub fn wants_sideband(&self) -> bool {
        self.wants_capability("side-band-64k")
    }
}

/// Read the client's request ✓.
///
/// `[FACT]` The body is **pkt-lines** ✓ ⇒ the first section holds the
/// **wants** ✓ ⇒ a **flush** ends it ✓ ⇒ the second section holds the
/// **haves** ✓ and possibly **done** ✓ ⇒ another flush ends it ✓.
pub fn parse_request(body: &[u8]) -> Result<Request> {
    let mut request = Request::default();
    let mut at = 0usize;
    // `[FACT]` Which section the reader is in ✓ ⇒ zero means the wants
    // section ✓ ⇒ one means the haves section ✓ ⇒ a **flush** moves it
    // on ✓ ⇒ and the second flush ends the request ✓.
    let mut section = 0usize;
    while at < body.len() {
        match read_pkt_line(body, &mut at)? {
            None => {
                section += 1;
                if section >= 2 {
                    break;
                }
            }
            Some(payload) => {
                let text = String::from_utf8_lossy(&payload);
                let line = text.trim_end_matches(['\n', '\r']);
                if section == 0 {
                    let Some(rest) = line.strip_prefix("want ") else {
                        return Err(bad(
                            "the first section of a request holds wants - a flush must stand between the wants and the haves",
                        ));
                    };
                    let mut words = rest.split_whitespace();
                    let Some(id) = words.next() else {
                        return Err(bad("a want line names no object"));
                    };
                    // `[FACT]` The **first** want carries the client's
                    // capabilities ✓ ⇒ they are collected **here** ✓ ⇒
                    // and only here ✓ ⇒ a later want line's words are
                    // part of that line ✓.
                    if request.wants.is_empty() {
                        request.capabilities = words.map(|w| w.to_string()).collect();
                    }
                    request.wants.push(peeled(id));
                } else if line == "done" {
                    request.done = true;
                } else if let Some(rest) = line.strip_prefix("have ") {
                    let id = rest.trim();
                    if id.is_empty() {
                        return Err(bad("a have line names no object"));
                    }
                    request.haves.push(id.to_string());
                } else {
                    return Err(bad("the second section of a request holds haves"));
                }
            }
        }
    }
    if request.wants.is_empty() {
        return Err(bad("a request must want at least one object"));
    }
    Ok(request)
}

/// The object a **peeled** want names ✓.
///
/// `[FACT]` A want may carry the `^{}` suffix ✓ ⇒ that asks for the
/// **peeled** object ✓ ⇒ the id before the suffix ✓ is what is wanted ✓.
/// `[INFERENCE]` The **tag** itself is still sent along ✓ ⇒ because the
/// walk follows the tag to its target ✓ ⇒ and git sends the tag object
/// too ✓ ⇒ so the two agree ✓.
fn peeled(id: &str) -> String {
    id.strip_suffix("^{}").unwrap_or(id).to_string()
}

/// The **ACK/NAK** section ✓ — the negotiation's answer ✓.
///
/// `[FACT]` The lines are **plain** pkt-lines ✓ ⇒ no channel byte ✓.
/// `[FACT]` A client that has objects in common is told so ✓ ⇒
/// `ACK <sha> common` ✓ for each of them ✓ ⇒ and then either
/// `ACK <sha> ready` ✓ (the client may stop looking ✓) or `ACK <sha>` ✓
/// (the client is done ✓).
/// `[FACT]` A client with nothing in common is told `NAK` ✓.
pub fn negotiate(store: &ObjectStore, request: &Request) -> Vec<u8> {
    let common: Vec<&String> = request.haves.iter().filter(|id| store.has(id)).collect();
    let mut out = Vec::new();
    if common.is_empty() {
        out.extend_from_slice(&pkt_line(b"NAK\n"));
        return out;
    }
    let last = common[common.len() - 1];
    // `[FACT]` The **detailed** form says `common` ✓ ⇒ the plain form
    // says `continue` ✓ ⇒ they are **different words** ✓ ⇒ a client that
    // asked for one does not understand the other ✓ ⇒ the server has to
    // answer in the form the client asked for ✓.
    //
    // `[FACT]` The **plain** form is what git sends when the client asks
    // for `multi_ack` **without** `multi_ack_detailed` ✓ ⇒
    // `ACK <sha> continue` ✓ ⇒ then, when the client is done ✓, a final
    // `ACK <sha>` ✓ ⇒ and no `NAK` ✓.
    if request.wants_detailed_ack() {
        for id in &common {
            out.extend_from_slice(&pkt_line(format!("ACK {id} common\n").as_bytes()));
        }
    } else if request.wants_capability("multi_ack") {
        for id in &common {
            out.extend_from_slice(&pkt_line(format!("ACK {id} continue\n").as_bytes()));
        }
    }
    // The **last** line ✓ — the one that ends the negotiation ✓.
    if request.done {
        out.extend_from_slice(&pkt_line(format!("ACK {last}\n").as_bytes()));
    } else {
        if request.wants_detailed_ack() {
            out.extend_from_slice(&pkt_line(format!("ACK {last} ready\n").as_bytes()));
        }
        out.extend_from_slice(&pkt_line(b"NAK\n"));
    }
    out
}

/// Put `data` into side-band packets ✓.
///
/// `[FACT]` The **channel number is the first byte** of every packet's
/// payload ✓ ⇒ channel 1 is the data ✓ ⇒ channel 2 the progress ✓ ⇒
/// channel 3 the errors ✓ ⇒ channel 0 means no side-band at all ✓.
///
/// `[FACT]` A packet carries at most **65515** bytes ✓ ⇒ longer data is
/// split ✓ ⇒ and a packet is never empty ✓ ⇒ an empty `data` produces
/// **no** packet ✓ (an empty packet is not a thing on the wire ✓).
pub fn sideband(data: &[u8], channel: u8) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(SIDEBAND_PAYLOAD_MAX) {
        let mut payload = Vec::with_capacity(chunk.len() + 1);
        payload.push(channel);
        payload.extend_from_slice(chunk);
        out.extend_from_slice(&pkt_line(&payload));
    }
    out
}

/// The objects the client still needs ✓ — the wants **minus** the haves
/// ✓.
///
/// `[FACT]` The client says what it has ✓ ⇒ those objects are **not**
/// sent again ✓ ⇒ the pack holds only what is **missing** ✓.
pub fn missing(store: &ObjectStore, request: &Request) -> Result<Vec<[u8; 20]>> {
    let wanted = reachable(store, &request.wants)?;
    if request.haves.is_empty() {
        return Ok(wanted);
    }
    // `[FACT]` The client may hold objects the server does **not** have
    // ✓ ⇒ a have we cannot read is **not** an error ✓ ⇒ it is
    // **skipped** ✓ ⇒ the walk only covers the haves we can read ✓.
    //
    // `[INFERENCE]` Reading it as an error would break a **fetch** ✓ ⇒
    // the client is ahead of the server ✓ (a force-push on the server ✓
    // or a client that cloned elsewhere ✓) ⇒ and the fetch must still
    // answer ✓ ⇒ so the objects the server cannot vouch for are simply
    // not subtracted ✓ ⇒ the pack is **bigger** ✓ ⇒ but **correct** ✓.
    let readable: Vec<String> = request
        .haves
        .iter()
        .filter(|id| store.has(id))
        .cloned()
        .collect();
    if readable.is_empty() {
        return Ok(wanted);
    }
    let held = reachable(store, &readable)?;
    let held: std::collections::HashSet<[u8; 20]> = held.into_iter().collect();
    Ok(wanted.into_iter().filter(|id| !held.contains(id)).collect())
}

/// Answer a request ✓ — the whole response ✓.
///
/// `[FACT]` The **ACK/NAK** section comes first ✓ ⇒ then the **pack** ✓
/// in side-band channel 1 ✓ ⇒ then a **flush** ✓.
///
/// `[FACT]` A client that has **not** said **done** gets **no pack** ✓
/// ⇒ it asks again ✓ ⇒ that is the negotiation ✓.
pub fn serve(store: &ObjectStore, request: &Request) -> Result<Vec<u8>> {
    let mut out = negotiate(store, request);
    if !request.done {
        return Ok(out);
    }
    let objects = missing(store, request)?;
    let mut writer = PackWriter::new();
    for id in &objects {
        let (kind, content) = store.read(&hex(id))?;
        writer.add(kind, &content);
    }
    let pack = writer.finish();
    if request.wants_sideband() {
        out.extend_from_slice(&sideband(&pack, CHANNEL_DATA));
        out.extend_from_slice(&FLUSH);
    } else {
        // `[FACT]` The client did **not** ask for side-band ✓ ⇒ the
        // pack travels **raw** ✓ ⇒ the bytes are the pack itself ✓ ⇒
        // no channel byte ✓ ⇒ and no flush after it ✓ ⇒ because the
        // flush belongs to the side-band stream ✓.
        out.extend_from_slice(&pack);
    }
    Ok(out)
}

/// A request that cannot be read.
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
            "gitgit-test-uploadpack-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A pkt-line ✓.
    fn pkt(payload: &str) -> Vec<u8> {
        pkt_line(payload.as_bytes())
    }

    /// `[FACT]` The request carries the **wants** ✓ the **haves** ✓ and
    /// the **done** ✓ ⇒ and the **capabilities** ride on the first want ✓
    /// ⇒ and are not part of the id ✓.
    #[test]
    fn a_request_line_carries_the_wants_the_haves_and_the_done() {
        let mut body = Vec::new();
        body.extend_from_slice(&pkt(
            "want 1111111111111111111111111111111111111111 multi_ack_detailed side-band-64k\n",
        ));
        body.extend_from_slice(&FLUSH);
        body.extend_from_slice(&pkt("have 2222222222222222222222222222222222222222\n"));
        body.extend_from_slice(&pkt("done\n"));
        body.extend_from_slice(&FLUSH);

        let request = parse_request(&body).unwrap();
        assert_eq!(
            request.wants,
            vec!["1111111111111111111111111111111111111111".to_string()],
            "the capabilities must not be part of the id"
        );
        assert_eq!(
            request.haves,
            vec!["2222222222222222222222222222222222222222".to_string()]
        );
        assert!(request.done, "the done must be seen");
    }

    /// `[FACT]` The request has **two sections** ✓ ⇒ a flush stands
    /// between them ✓ ⇒ a body that has no flush before the `done` is
    /// **refused** ✓ — git refuses it too ✓.
    #[test]
    fn a_request_without_the_flush_between_the_sections_is_refused() {
        let mut body = Vec::new();
        body.extend_from_slice(&pkt("want 1111111111111111111111111111111111111111\n"));
        body.extend_from_slice(&pkt("done\n"));
        body.extend_from_slice(&FLUSH);
        let err = parse_request(&body).unwrap_err();
        assert!(
            format!("{err}").contains("a flush must stand between"),
            "the error must say what is wrong: {err}"
        );
    }

    /// `[FACT]` A want may carry the **peeled** suffix ✓ ⇒ the id is the
    /// one before it ✓.
    #[test]
    fn a_peeled_want_is_recognised() {
        let mut body = Vec::new();
        body.extend_from_slice(&pkt("want 1111111111111111111111111111111111111111^{}\n"));
        body.extend_from_slice(&FLUSH);
        body.extend_from_slice(&pkt("done\n"));
        body.extend_from_slice(&FLUSH);
        let request = parse_request(&body).unwrap();
        assert_eq!(
            request.wants,
            vec!["1111111111111111111111111111111111111111".to_string()]
        );
    }

    /// `[FACT]` The side-band **channel number is the first byte** ✓ ⇒
    /// channel 1 is the data ✓.
    #[test]
    fn the_pack_travels_in_sideband_channel_one() {
        let bytes = sideband(b"hello", CHANNEL_DATA);
        let mut at = 0usize;
        let payload = read_pkt_line(&bytes, &mut at).unwrap().unwrap();
        assert_eq!(payload[0], CHANNEL_DATA, "the channel must come first");
        assert_eq!(&payload[1..], b"hello");
        assert!(at >= bytes.len(), "the one packet must be all of them");
    }

    /// `[FACT]` Longer data is **split** ✓ ⇒ and every packet stays
    /// within the limit ✓ ⇒ and the pieces come back **in order** ✓.
    #[test]
    fn long_data_is_split_into_packets_that_stay_within_the_limit() {
        let data = vec![b'x'; SIDEBAND_PAYLOAD_MAX * 2 + 17];
        let bytes = sideband(&data, CHANNEL_DATA);
        let mut at = 0usize;
        let mut pieces: Vec<Vec<u8>> = Vec::new();
        while at < bytes.len() {
            let payload = read_pkt_line(&bytes, &mut at).unwrap().unwrap();
            assert!(payload.len() <= SIDEBAND_PAYLOAD_MAX + 1);
            pieces.push(payload[1..].to_vec());
        }
        assert_eq!(pieces.len(), 3, "the data must be split in three");
        let joined: Vec<u8> = pieces.concat();
        assert_eq!(joined, data, "the pieces must come back in order");
    }

    /// `[FACT]` A client with **nothing** in common is told `NAK` ✓ ⇒
    /// and that is the **only** line ✓ ⇒ the pack follows it ✓.
    #[test]
    fn a_client_with_nothing_in_common_is_told_nak() {
        let dir = unique_temp("nak");
        let store = ObjectStore::open(&dir);
        let request = Request {
            wants: vec!["1111111111111111111111111111111111111111".to_string()],
            haves: vec![],
            done: true,
            capabilities: vec!["multi_ack_detailed".to_string()],
        };
        let bytes = negotiate(&store, &request);
        assert_eq!(bytes, pkt("NAK\n"), "the answer must be a plain NAK");
    }

    /// `[FACT]` The **first** want carries the client's capabilities ✓ ⇒
    /// they are kept ✓ ⇒ and a later want line does not carry any ✓.
    #[test]
    fn the_capabilities_of_the_first_want_are_kept() {
        let mut body = Vec::new();
        body.extend_from_slice(&pkt(
            "want 1111111111111111111111111111111111111111 multi_ack_detailed side-band-64k agent=git/2.45\n",
        ));
        // `[FACT]` The **second** want is in the **same** section ✓ ⇒ it
        // comes **before** the flush ✓ ⇒ and it carries no capabilities ✓.
        body.extend_from_slice(&pkt("want 2222222222222222222222222222222222222222\n"));
        body.extend_from_slice(&FLUSH);
        body.extend_from_slice(&pkt("done\n"));
        body.extend_from_slice(&FLUSH);

        let request = parse_request(&body).unwrap();
        assert_eq!(request.wants.len(), 2);
        assert!(
            request.wants_capability("multi_ack_detailed"),
            "the detailed acknowledgement must be recognised"
        );
        assert!(
            request.wants_capability("side-band-64k"),
            "the side-band must be recognised"
        );
        assert!(
            !request.wants_capability("agent"),
            "the agent is a value the client sends, not a capability it asks for"
        );
    }

    /// `[FACT]` The client may hold an object the server does **not**
    /// have ✓ ⇒ that have is **not** an error ✓ ⇒ the fetch still
    /// answers ✓ ⇒ and the pack holds everything the want needs ✓.
    ///
    /// `[INFERENCE]` A client **ahead** of the server ✓ ⇒ a force-push
    /// on the server ✓ ⇒ the client still has the old commit ✓ ⇒ and
    /// the fetch must not fail ✓ ⇒ the have is skipped ✓ ⇒ the pack is
    /// bigger ✓ ⇒ but correct ✓.
    #[test]
    fn a_have_the_server_does_not_have_is_skipped() {
        let dir = unique_temp("unknown-have");
        let store = ObjectStore::open(&dir);
        let blob = store
            .write(crate::git::object::ObjectKind::Blob, b"the only object\n")
            .unwrap();
        let want = hex(&blob);
        let request = Request {
            wants: vec![want.clone()],
            haves: vec!["2222222222222222222222222222222222222222".to_string()],
            done: true,
            capabilities: vec![
                "multi_ack_detailed".to_string(),
                "side-band-64k".to_string(),
            ],
        };
        let missing = missing(&store, &request).unwrap();
        assert_eq!(missing.len(), 1, "the want must still be sent");
        assert_eq!(hex(&missing[0]), want);
        // And the negotiation must not fail on it either ✓.
        let bytes = negotiate(&store, &request);
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains("NAK"),
            "an unknown have must not be acknowledged: {text}"
        );
    }

    /// `[FACT]` The **detailed** acknowledgements are only sent when the
    /// client asked for them ✓ ⇒ a client that asked for plain
    /// `multi_ack` gets the plain form ✓.
    ///
    /// `[INFERENCE]` The store holds the object the client claims ✓ ⇒
    /// the negotiation really has something **in common** ✓ ⇒ the
    /// answer is not the empty one ✓ ⇒ the assertion is about the
    /// **shape** ✓ ⇒ and it bites ✓ ⇒ an implementation that always
    /// sent the detailed form would fail here ✓.
    #[test]
    fn the_detailed_acknowledgements_are_only_sent_when_they_were_asked_for() {
        let dir = unique_temp("plainack");
        let store = ObjectStore::open(&dir);
        let blob = store
            .write(crate::git::object::ObjectKind::Blob, b"shared\n")
            .unwrap();
        let id = hex(&blob);
        let request = Request {
            wants: vec!["1111111111111111111111111111111111111111".to_string()],
            haves: vec![id.clone()],
            done: false,
            capabilities: vec!["multi_ack".to_string()],
        };
        let bytes = negotiate(&store, &request);
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains(&format!("ACK {id} continue")),
            "the plain form must be used: {text}"
        );
        assert!(
            !text.contains("common"),
            "the detailed form must not be sent to a client that did not ask for it: {text}"
        );
        assert!(
            !text.contains("ready"),
            "the detailed form must not be sent to a client that did not ask for it: {text}"
        );
    }

    /// `[FACT]` A client that asked for `multi_ack_detailed` gets the
    /// **detailed** form ✓ ⇒ `common` ✓ ⇒ and `ready` while it has not
    /// said **done** ✓.
    #[test]
    fn the_detailed_acknowledgements_are_sent_when_they_were_asked_for() {
        let dir = unique_temp("detailedack");
        let store = ObjectStore::open(&dir);
        let blob = store
            .write(crate::git::object::ObjectKind::Blob, b"shared\n")
            .unwrap();
        let id = hex(&blob);
        let request = Request {
            wants: vec!["1111111111111111111111111111111111111111".to_string()],
            haves: vec![id.clone()],
            done: false,
            capabilities: vec!["multi_ack_detailed".to_string()],
        };
        let bytes = negotiate(&store, &request);
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains(&format!("ACK {id} common")),
            "the detailed form must be used: {text}"
        );
        assert!(
            text.contains("ready"),
            "the client that has not said done must be told it may: {text}"
        );
    }
}
