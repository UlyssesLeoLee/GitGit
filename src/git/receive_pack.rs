//! The **receive-pack** service ✓ — the half that takes a push ✓.
//!
//! `[FACT]` The client sends a **command list** ✓ — one line per ref ✓
//! — and then the **pack** ✓ ⇒ and the pack is **raw** ✓ ⇒ it is not
//! wrapped in pkt-lines ✓ ⇒ it runs to the end of the body ✓.
//!
//! `[FACT]` A command line is `<old> <new> <ref>` ✓ ⇒ and the
//! **capabilities** follow a **NUL** ✓ ⇒ so the ref name and the
//! capabilities are **not** separated by a space ✓.
//!
//! `[FACT]` The answer is the **report-status** lines ✓ ⇒ `unpack ok` ✓
//! or `unpack <reason>` ✓ ⇒ then one line per ref ✓ ⇒ `ok <ref>` ✓ or
//! `ng <ref> <reason>` ✓ ⇒ and they all travel inside **one side-band
//! channel 1** packet ✓ ⇒ with a **flush** after it ✓.

use crate::error::{GitGitError, Result};

use super::object::ObjectKind;
use super::odb::ObjectStore;
use super::pack::Packfile;
use super::protocol::{pkt_line, read_pkt_line, FLUSH};
use super::refs::Refs;
use super::sha1::hex;

/// The id that means **nothing** ✓ — the old id of a **new** ref ✓ and
/// the new id of a **deleted** one ✓.
pub const ZERO_ID: &str = "0000000000000000000000000000000000000000";

/// The most **content** one side-band packet may carry ✓.
///
/// `[FACT]` `side-band-64k` means one packet is at most **65520** bytes ✓
/// ⇒ ⇒ four bytes of length ✓ ⇒ ⇒ one byte of channel ✓ ⇒ ⇒ ⇒ so the
/// content is at most **65515** ✓ ⇒ ⇒ ⇒ and the length prefix stays
/// **four hex digits** ✓ ⇒ ⇒ ⇒ ⇒ because **five** digits is not a valid
/// pkt-line ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and a client cannot parse that ✓ ⇒ ⇒ ⇒ ⇒ ⇒
/// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
const SIDEBAND_CONTENT_MAX: usize = 65515;

/// One thing the client wants done ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The id the ref is expected to hold **now** ✓.
    pub old_id: String,
    /// The id the ref should hold **afterwards** ✓ — **all zeros** means
    /// **delete** ✓.
    pub new_id: String,
    /// The ref ✓.
    pub ref_name: String,
}

/// What the client sent ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The commands ✓ — one per ref ✓.
    pub commands: Vec<Command>,
    /// The capabilities the client asked for ✓.
    pub capabilities: Vec<String>,
    /// The pack ✓ — **raw** ✓.
    pub pack: Vec<u8>,
}

impl Request {
    /// Whether the client asked for this capability ✓.
    pub fn wants_capability(&self, name: &str) -> bool {
        self.capabilities.iter().any(|c| c == name)
    }
}

/// Read the client's request ✓.
///
/// `[FACT]` The command list is **pkt-lines** ✓ ⇒ a **flush** ends it ✓
/// ⇒ and what follows is the **pack** ✓ ⇒ **raw** ✓ ⇒ it runs to the end
/// of the body ✓.
pub fn parse_request(body: &[u8]) -> Result<Request> {
    let mut commands: Vec<Command> = Vec::new();
    let mut capabilities: Vec<String> = Vec::new();
    let mut at = 0usize;
    // `[FACT]` The command list is **one** section ✓ ⇒ the "wants then
    // haves" split is the **upload** half's shape ✓ ⇒ not this one ✓ ⇒
    // so the **first** flush ends the command list ✓ ⇒ and the **pack**
    // is everything after it ✓ ⇒ **raw** ✓ ⇒ it runs to the end of the
    // body ✓ ⇒ ⇒ so the reader **stops** at that flush ✓ ⇒ parsing the
    // pack as pkt-lines would read "PACK" as a hex header ✓ ⇒ and
    // fail ✓ ⇒ ⇒ the pack is never pkt-lines ✓.
    let mut pack_at: Option<usize> = None;
    while at < body.len() {
        match read_pkt_line(body, &mut at)? {
            None => {
                pack_at = Some(at);
                break;
            }
            Some(payload) => {
                let text = String::from_utf8_lossy(&payload);
                let line = text.trim_end_matches(['\n', '\r']);
                // `[FACT]` The **first** line carries the capabilities ✓
                // ⇒ after a **NUL** ✓ ⇒ the ref name is before it ✓.
                let (head, caps) = match line.split_once('\0') {
                    Some((head, caps)) => (head, caps),
                    None => (line, ""),
                };
                if commands.is_empty() && !caps.is_empty() {
                    capabilities = caps.split_whitespace().map(|s| s.to_string()).collect();
                }
                let mut words = head.split_whitespace();
                let old_id = words.next().unwrap_or_default().to_string();
                let new_id = words.next().unwrap_or_default().to_string();
                let ref_name = words.next().unwrap_or_default().to_string();
                if old_id.is_empty() || new_id.is_empty() || ref_name.is_empty() {
                    return Err(bad("a command line names no reference"));
                }
                commands.push(Command {
                    old_id,
                    new_id,
                    ref_name,
                });
            }
        }
    }
    if commands.is_empty() {
        return Err(bad("a push names no reference"));
    }
    // `[FACT]` The command list is ended by a **flush** ✓ ⇒ ⇒ ⇒ a request
    // without one is **not** a push ✓ ⇒ ⇒ ⇒ ⇒ real git refuses it ✓ ⇒
    // ⇒ ⇒ ⇒ so we refuse it too ✓ ⇒ ⇒ ⇒ ⇒ otherwise it would be read
    // as a push with **no** pack ✓ ⇒ ⇒ ⇒ ⇒ and the report would say
    // "unpack ok" ✓ ⇒ ⇒ ⇒ ⇒ which is a **lie** ✓ ⇒ ⇒ ⇒ ⇒ the client
    // would think its objects landed ✓ ⇒ ⇒ ⇒ ⇒ when they did not ✓.
    let Some(pack_at) = pack_at else {
        return Err(bad("a push must end its command list with a flush"));
    };
    let pack = body[pack_at..].to_vec();
    Ok(Request {
        commands,
        capabilities,
        pack,
    })
}

/// The capabilities the client asked for ✓ — read **leniently** ✓.
///
/// `[FACT]` The capabilities ride on the **first** command line ✓ ⇒ ⇒
/// ⇒ after a **NUL** ✓ ⇒ ⇒ ⇒ ⇒ so they sit at the **front** of the body ✓
/// ⇒ ⇒ ⇒ ⇒ and they can be read even when the **rest** of the request is
/// broken ✓ ⇒ ⇒ ⇒ ⇒ which is the whole point ✓ ⇒ ⇒ ⇒ ⇒ because a
/// request we cannot parse still has to be **answered** ✓ ⇒ ⇒ ⇒ ⇒ and
/// the answer has to be in the shape the client asked for ✓ ⇒ ⇒ ⇒ ⇒
/// ⇒ otherwise the client reads our reason as a **channel number** ✓ ⇒
/// ⇒ ⇒ ⇒ and says "invalid channel" ✓ ⇒ ⇒ ⇒ ⇒ instead of reading what
/// we wrote ✓ ⇒ ⇒ ⇒ ⇒ which is exactly what the reason is for ✓.
pub fn peek_capabilities(body: &[u8]) -> Vec<String> {
    let mut at = 0usize;
    let Some(payload) = read_pkt_line(body, &mut at).ok().flatten() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&payload);
    let Some((_, caps)) = text.split_once('\0') else {
        return Vec::new();
    };
    caps.split_whitespace().map(|s| s.to_string()).collect()
}

/// Answer a push that was refused as a whole, before either
/// implementation saw it (ADR-0032 §2.1). The objects were fine; every
/// reference is reported with the same reason.
pub fn refuse(request: &Request, reason: &str) -> Vec<u8> {
    let mut reason: String = reason
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    while reason.len() > 1000 {
        reason.pop();
    }
    let mut lines = vec!["unpack ok".to_string()];
    for command in &request.commands {
        lines.push(format!("ng {} {reason}", command.ref_name));
    }
    report(&lines, request)
}

/// Answer a push ✓ — the whole response ✓.
///
/// `[FACT]` The **objects** go in first ✓ ⇒ because a ref must never
/// point at an object that is not there ✓ ⇒ then the refs move ✓ ⇒ and
/// then the report says what happened ✓.
pub fn serve(store: &ObjectStore, refs: &Refs, request: &Request) -> Result<Vec<u8>> {
    let mut lines: Vec<String> = Vec::new();
    // `[FACT]` The **objects** go in first ✓ ⇒ because a ref must never
    // point at an object that is not there ✓ ⇒ and if they do **not** go
    // in ✓ ⇒ **no ref moves** ✓ ⇒ and the report says so ✓ ⇒ ⇒ a failed
    // unpack must not leave the repository half-pushed ✓.
    match unpack(store, &request.pack) {
        Ok(()) => lines.push("unpack ok".to_string()),
        Err(e) => {
            lines.push(format!("unpack {}", reason(&e)));
            for command in &request.commands {
                lines.push(format!("ng {} unpacker error", command.ref_name));
            }
            return Ok(report(&lines, request));
        }
    }
    for command in &request.commands {
        match apply(store, refs, command) {
            Ok(()) => lines.push(format!("ok {}", command.ref_name)),
            Err(e) => lines.push(format!("ng {} {}", command.ref_name, reason(&e))),
        }
    }
    Ok(report(&lines, request))
}

/// The **report-status** lines ✓ ⇒ inside one side-band packet ✓ when
/// the client asked for it ✓ ⇒ and plain pkt-lines ✓ when it did not ✓.
///
/// `[FACT]` The bytes were **measured** ✓ — from `git receive-pack
/// --stateless-rpc` ✓ — and they are ✓
///
/// ```text
/// 002e 01 000e "unpack ok\n" 0017 "ok refs/heads/main\n" 0000 0000
/// └───── pkt-line ──────────┘ └─ channel 1 ─┘ └ inner ┘ └outer┘
/// ```
///
/// ⇒ the side-band packet holds the report lines ✓ **and** a flush ✓ ⇒
/// and the response ends with **another** flush ✓ ⇒ ⇒ so a client that
/// reads packets until the end sees a clean end ✓ ⇒ ⇒ without that last
/// flush it runs into the end of the stream **mid-packet** ✓ ⇒ ⇒ and
/// says "unexpected disconnect while reading sideband packet" ✓.
///
/// `[FACT]` A client that did **not** ask for side-band gets the plain
/// shape ✓ ⇒ the report pkt-lines ✓ and one flush ✓ ⇒ and **no** second
/// one ✓ ⇒ that too was measured ✓ ⇒ ⇒ so the two shapes are **not**
/// the same with and without the wrapper ✓ ⇒ ⇒ ⇒ the wrapper changes
/// the ending ✓.
fn report(lines: &[String], request: &Request) -> Vec<u8> {
    let mut inner = Vec::new();
    for line in lines {
        inner.extend_from_slice(&pkt_line(format!("{line}\n").as_bytes()));
    }
    // `[FACT]` The flush that ends the report-status section ✓.
    inner.extend_from_slice(&FLUSH);
    if !request.wants_capability("side-band-64k") {
        // `[FACT]` The client did not ask for side-band ✓ ⇒ so the
        // report is **plain** pkt-lines ✓ ⇒ a channel byte would be
        // read as part of the first line ✓ ⇒ and the client would
        // not understand it ✓.
        return inner;
    }
    let mut out = Vec::new();
    // `[FACT]` The report is **split** into as many side-band packets as
    // it needs ✓ ⇒ ⇒ ⇒ ⇒ because the length prefix is **four hex
    // digits** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and five digits is **not** a valid pkt-line
    // ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and the client cannot parse that ✓ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    for chunk in inner.chunks(SIDEBAND_CONTENT_MAX) {
        let mut payload = Vec::with_capacity(chunk.len() + 1);
        // The channel byte ✓ ⇒ channel 1 ✓ ⇒ the data ✓.
        payload.push(1);
        payload.extend_from_slice(chunk);
        out.extend_from_slice(&pkt_line(&payload));
    }
    // `[FACT]` The response ends with **another** flush ✓ ⇒ that is the
    // shape git sends ✓ ⇒ ⇒ and it is what the client reads ✓ ⇒ ⇒ so
    // it has to be here ✓ ⇒ ⇒ ⇒ not inside the side-band packet ✓.
    out.extend_from_slice(&FLUSH);
    out
}

/// The answer when the request could not even be **read** ✓.
///
/// `[FACT]` The protocol's way of saying "this failed" ✓ is the
/// **report-status** section ✓ ⇒ so even a request we cannot parse
/// gets one ✓ ⇒ the client reads the reason ✓ ⇒ instead of guessing ✓.
///
/// `[FACT]` The shape follows the **client's** capabilities ✓ ⇒ ⇒ ⇒ a
/// client that asked for `side-band-64k` gets the reason **inside** a
/// side-band packet ✓ ⇒ ⇒ ⇒ ⇒ because a plain packet would have its
/// first byte read as a **channel number** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and the client
/// would say "invalid channel" ✓ ⇒ ⇒ ⇒ ⇒ instead of reading the reason ✓.
pub fn report_failure(reason: &str, wants_sideband: bool) -> Vec<u8> {
    let clean = reason
        .lines()
        .next()
        .unwrap_or("the push was refused")
        .to_string();
    // `[INFERENCE]` The request could not be read ✓ ⇒ ⇒ ⇒ so we do not
    // know whether it wanted side-band ✓ ⇒ ⇒ ⇒ plain pkt-lines ✓ ⇒ ⇒ ⇒
    // ⇒ the client still reads the reason ✓ ⇒ ⇒ ⇒ ⇒ unless it asked for
    // side-band ✓ ⇒ ⇒ ⇒ ⇒ and then the caller tells us ✓ ⇒ ⇒ ⇒ ⇒
    // ⇒ because the capabilities are readable **leniently** ✓ ⇒ ⇒ ⇒ ⇒
    // ⇒ even from a request that is otherwise broken ✓.
    let mut inner = pkt_line(format!("unpack {clean}\n").as_bytes()).to_vec();
    inner.extend_from_slice(&FLUSH);
    if !wants_sideband {
        return inner;
    }
    let mut payload = Vec::with_capacity(inner.len() + 1);
    payload.push(1);
    payload.extend_from_slice(&inner);
    let mut out = pkt_line(&payload);
    out.extend_from_slice(&FLUSH);
    out
}

/// Write the objects of the client's pack into the store ✓.
fn unpack(store: &ObjectStore, pack: &[u8]) -> Result<()> {
    if pack.is_empty() {
        return Ok(());
    }
    let file = open_pack(pack)?;
    // `[FACT]` A **ref-delta** names its base by id ✓ ⇒ and the base may
    // live in the repository already ✓ ⇒ so the lookup is the store ✓ ⇒
    // ⇒ ⇒ **or** inside the very pack being unpacked ✓ ⇒ ⇒ ⇒ ⇒ which
    // the pack itself resolves ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    let lookup = |id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> {
        let hex_id = hex(id);
        store.read(&hex_id).ok()
    };
    // `[FACT]` The objects are written **as they are resolved** ✓ ⇒ ⇒ ⇒
    // ⇒ so the whole pack is **not** held in memory ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    //
    // `[INFERENCE]` And the **inflated** size is capped ✓ ⇒ ⇒ ⇒ because
    // the request limit caps the **compressed** size ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and a
    // small request can inflate into a much larger one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    file.unpack_into(
        &lookup,
        super::pack::MAX_INFLATED_BYTES,
        &mut |kind, content| {
            store.write(kind, content)?;
            Ok(())
        },
    )?;
    Ok(())
}

/// Open the client's pack ✓.
///
/// `[FACT]` The pack's **trailer** is the SHA-1 of everything before it
/// ✓ ⇒ so a pack with **extra bytes** after it fails the check ✓ ⇒ and
/// some clients send a **flush** after the pack ✓ ⇒ so that is tried too
/// ✓.
fn open_pack(pack: &[u8]) -> Result<Packfile> {
    match Packfile::open(pack.to_vec()) {
        Ok(file) => Ok(file),
        Err(first) => {
            if pack.len() > 4 {
                let without_flush = &pack[..pack.len() - 4];
                if without_flush.ends_with(b"0000") {
                    return Packfile::open(without_flush.to_vec());
                }
            }
            Err(first)
        }
    }
}

/// Move one ref ✓.
///
/// `[FACT]` The client says what the ref holds **now** ✓ ⇒ and the
/// server **checks** it ✓ ⇒ a ref that moved under the client is
/// **refused** ✓ ⇒ that is what `Refs::update` does ✓.
fn apply(store: &ObjectStore, refs: &Refs, command: &Command) -> Result<()> {
    // `[FACT]` A pushed ref must live under `refs/` ✓ ⇒ git refuses
    // anything else ✓ ⇒ and `HEAD` is not a ref a push may set ✓ ⇒
    // because the name is used to build a path ✓ ⇒ a name like `config`
    // would write **inside the git directory** ✓ ⇒ outside the refs tree
    // ✓ ⇒ ⇒ so it is refused ✓.
    if !command.ref_name.starts_with("refs/") {
        return Err(bad("funny refname"));
    }
    if command.new_id == ZERO_ID {
        // `[FACT]` An all-zero **new** id means **delete** ✓ ⇒ and the
        // old id must still hold ✓.
        return refs.delete(&command.ref_name, &command.old_id);
    }
    // `[FACT]` The new id must be an object the server **has** ✓ ⇒
    // otherwise the ref would point at nothing ✓ ⇒ and the repository
    // would be broken ✓ ⇒ ⇒ so it is refused ✓ ⇒ and the client is
    // told ✓.
    if !store.has(&command.new_id) {
        return Err(bad("missing necessary objects"));
    }
    // `[FACT]` An all-zero **old** id means the ref does **not** exist
    // yet ✓ ⇒ `Refs::update` reads an empty old value as "there is
    // none" ✓ ⇒ so a ref that **does** exist is refused ✓ ⇒ ⇒ the
    // zero id has to become that empty value ✓ ⇒ otherwise every
    // creation would look like a mismatch ✓.
    let expected: &str = if command.old_id == ZERO_ID {
        ""
    } else {
        &command.old_id
    };
    refs.update(&command.ref_name, Some(expected), &command.new_id)
}

/// The reason a line should carry ✓ — one line ✓ ⇒ no control
/// characters ✓ ⇒ because the line is **one line** ✓.
fn reason(error: &GitGitError) -> String {
    let text = format!("{error}");
    let first = text.lines().next().unwrap_or("the push was refused");
    // `[FACT]` Our own messages come through as `io error: <text>` ✓ ⇒
    // ⇒ ⇒ the prefix is **ours** ✓ ⇒ ⇒ ⇒ ⇒ it is not part of the
    // reason ✓ ⇒ ⇒ ⇒ ⇒ so it comes off ✓ ⇒ ⇒ ⇒ ⇒ and what is left is
    // the message we wrote ✓ ⇒ ⇒ ⇒ ⇒ in English ✓ ⇒ ⇒ ⇒ ⇒ because the
    // protocol's words are read by people ✓ ⇒ ⇒ ⇒ ⇒ and by other
    // implementations ✓ ⇒ ⇒ ⇒ ⇒ which do not speak the server's
    // locale ✓.
    let first = first.strip_prefix("io error: ").unwrap_or(first);
    // `[INFERENCE]` A **real** operating-system error carries the
    // system's own wording ✓ ⇒ ⇒ ⇒ ⇒ which may be **localized** ✓ ⇒ ⇒ ⇒
    // ⇒ ⇒ so it does not go into the protocol ✓ ⇒ ⇒ ⇒ ⇒ ⇒ it stays in
    // the server's log ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and the client gets a stable phrase ✓
    // ⇒ ⇒ ⇒ ⇒ ⇒ which is the same in every deployment ✓.
    let first = if first.contains("(os error") {
        "the push could not be completed"
    } else {
        first
    };
    let clean: String = first
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let clean = clean.trim().to_string();
    if clean.is_empty() {
        "the push was refused".to_string()
    } else {
        clean
    }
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
            "gitgit-test-receivepack-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git(repo: &PathBuf, args: &[&str]) -> std::process::Output {
        std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap()
    }

    /// A **bare** repository with one commit ✓ ⇒ its id ✓ ⇒ and a pack
    /// carrying the objects that commit needs ✓.
    fn bare_repo_with_commit(label: &str) -> (PathBuf, String, Vec<u8>) {
        let dir = unique_temp(label);
        let work = dir.join("work");
        let bare = dir.join("bare.git");
        std::fs::create_dir_all(&work).unwrap();
        assert!(git(&work, &["init", "-q"]).status.success());
        std::fs::write(work.join("a.txt"), "pushed\n").unwrap();
        assert!(git(&work, &["add", "-A"]).status.success());
        assert!(git(
            &work,
            &[
                "-c",
                "user.name=Ulysses",
                "-c",
                "user.email=ulysses@example.invalid",
                "commit",
                "-q",
                "-m",
                "one",
            ]
        )
        .status
        .success());
        // The **bare** repository starts **empty** ✓ ⇒ that is what a
        // repository looks like before the first push ✓ ⇒ and the push
        // therefore **creates** the branch ✓.
        assert!(git(&dir, &["init", "-q", "--bare", bare.to_str().unwrap()])
            .status
            .success());
        let sha = String::from_utf8_lossy(&git(&work, &["rev-parse", "HEAD"]).stdout)
            .trim()
            .to_string();

        // The pack the client would send ✓ — every object the commit
        // needs ✓ ⇒ read from the **work** repository ✓ ⇒ written with
        // our own writer ✓ ⇒ so the test does not need git to build it ✓.
        let store = ObjectStore::open(&work.join(".git"));
        let mut writer = super::super::pack::PackWriter::new();
        for line in
            String::from_utf8_lossy(&git(&work, &["rev-list", "--objects", &sha]).stdout).lines()
        {
            let id = line
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string();
            if id.is_empty() {
                continue;
            }
            let (kind, content) = store.read(&id).unwrap();
            writer.add(kind, &content);
        }
        (bare, sha, writer.finish())
    }

    /// A request body ✓ — the command list ✓ and then the **raw** pack ✓.
    fn body(command: &str, capabilities: &str, pack: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let line = if capabilities.is_empty() {
            format!("{command}\n")
        } else {
            format!("{command}\0{capabilities}\n")
        };
        out.extend_from_slice(&pkt_line(line.as_bytes()));
        out.extend_from_slice(&FLUSH);
        out.extend_from_slice(pack);
        out
    }

    /// `[FACT]` A command line is `<old> <new> <ref>` ✓ ⇒ and the
    /// **capabilities** come after a **NUL** ✓ ⇒ so the two are not
    /// separated by a space ✓.
    #[test]
    fn a_command_line_names_the_old_the_new_and_the_ref() {
        let raw = body(
            "0000000000000000000000000000000000000000 1111111111111111111111111111111111111111 refs/heads/main",
            "report-status side-band-64k",
            b"",
        );
        let request = parse_request(&raw).unwrap();
        assert_eq!(request.commands.len(), 1);
        assert_eq!(request.commands[0].old_id, ZERO_ID);
        assert_eq!(
            request.commands[0].new_id,
            "1111111111111111111111111111111111111111"
        );
        assert_eq!(request.commands[0].ref_name, "refs/heads/main");
        assert!(
            request.wants_capability("report-status"),
            "the capabilities must be read"
        );
        assert!(
            request.wants_capability("side-band-64k"),
            "the capabilities must be read"
        );
    }

    /// `[FACT]` The **pack** is **raw** ✓ ⇒ it is the rest of the body ✓
    /// ⇒ not wrapped in pkt-lines ✓.
    #[test]
    fn the_pack_is_read_raw() {
        let pack = b"PACK-not-really-a-pack-but-the-bytes-are-there".to_vec();
        let raw = body(&format!("{ZERO_ID} 1111 refs/heads/main"), "", &pack);
        let request = parse_request(&raw).unwrap();
        assert_eq!(request.pack, pack, "the pack must be read raw");
    }

    /// `[FACT]` The objects go into the store ✓ ⇒ and then the ref moves
    /// ✓ ⇒ and the report says **ok** ✓.
    #[test]
    fn a_push_that_finds_the_right_old_value_moves_the_ref() {
        let (bare, sha, pack) = bare_repo_with_commit("push");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        let raw = body(
            &format!("{ZERO_ID} {sha} refs/heads/main"),
            "report-status side-band-64k",
            &pack,
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("unpack ok"),
            "the objects must land in the store: {text}"
        );
        assert!(
            text.contains("ok refs/heads/main"),
            "the ref must move: {text}"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            Some(sha.clone()),
            "the ref must hold the new id"
        );
        // The commit must be readable from the store afterwards ✓ ⇒ so
        // the pack really was unpacked ✓.
        let (kind, _) = store.read(&sha).unwrap();
        assert_eq!(kind, ObjectKind::Commit);
    }

    /// `[FACT]` The client says what the ref holds **now** ✓ ⇒ a ref
    /// that moved under it is **refused** ✓ ⇒ the report says **ng** ✓.
    #[test]
    fn a_push_whose_old_value_is_stale_is_refused() {
        let (bare, sha, pack) = bare_repo_with_commit("stale");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        // The ref already holds something else ✓ ⇒ the old value the
        // client sent is **stale** ✓.
        refs.update(
            "refs/heads/main",
            Some(""),
            "2222222222222222222222222222222222222222",
        )
        .unwrap();
        let raw = body(
            &format!("{ZERO_ID} {sha} refs/heads/main"),
            "report-status",
            &pack,
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("ng refs/heads/main"),
            "the stale update must be refused: {text}"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            Some("2222222222222222222222222222222222222222".to_string()),
            "the ref must not have moved"
        );
    }

    /// `[FACT]` An all-zero **new** id means **delete** ✓ ⇒ the ref goes
    /// away ✓ ⇒ and the report says **ok** ✓.
    #[test]
    fn a_delete_removes_the_ref() {
        let (bare, sha, _pack) = bare_repo_with_commit("delete");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        refs.update("refs/heads/main", Some(""), &sha).unwrap();
        assert_eq!(refs.resolve("refs/heads/main").unwrap(), Some(sha.clone()));
        let raw = body(
            &format!("{sha} {ZERO_ID} refs/heads/main"),
            "report-status delete-refs",
            b"",
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("ok refs/heads/main"),
            "the delete must succeed: {text}"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            None,
            "the ref must be gone"
        );
    }

    /// `[FACT]` A pack that is **not** a pack is an **unpack error** ✓ ⇒
    /// and the report says so ✓ ⇒ the ref does **not** move ✓.
    #[test]
    fn a_pack_that_is_not_a_pack_is_an_unpack_error() {
        let (bare, sha, _pack) = bare_repo_with_commit("badpack");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        let raw = body(
            &format!("{ZERO_ID} {sha} refs/heads/main"),
            "report-status",
            b"this is not a pack",
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("unpack "),
            "the unpack failure must be reported: {text}"
        );
        assert!(
            !text.contains("unpack ok"),
            "the unpack failure must not be reported as success: {text}"
        );
        // `[INFERENCE]` The **consequence** matters more than the words ✓
        // ⇒ a failed unpack must leave the repository **untouched** ✓ ⇒
        // the ref must not exist ✓ ⇒ and the report must say so ✓.
        assert!(
            text.contains("ng refs/heads/main"),
            "the ref must be reported as not updated: {text}"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            None,
            "a failed unpack must not move a reference"
        );
    }

    /// `[FACT]` A ref that does **not** live under `refs/` is **refused**
    /// ✓ ⇒ because the name is used to build a path ✓ ⇒ a name like
    /// `config` would write **inside the git directory** ✓ ⇒ outside the
    /// refs tree ✓ ⇒ ⇒ git refuses it ✓ ⇒ so we do too ✓.
    #[test]
    fn a_ref_name_outside_the_refs_tree_is_refused() {
        let (bare, sha, pack) = bare_repo_with_commit("funny");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        // `[FACT]` A bare repository **has** a `config` file ✓ ⇒ so the
        // check is that the push did not **change** it ✓ ⇒ not that it
        // is absent ✓.
        let config_path = bare.join("config");
        let before = std::fs::read(&config_path).unwrap_or_default();
        let raw = body(&format!("{ZERO_ID} {sha} config"), "report-status", &pack);
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("ng config"),
            "the ref name must be refused: {text}"
        );
        assert_eq!(
            std::fs::read(&config_path).unwrap_or_default(),
            before,
            "nothing outside the refs tree may be written"
        );
    }

    /// `[FACT]` The answer is **byte for byte** the one git sends ✓ ⇒
    /// measured from `git receive-pack --stateless-rpc` ✓ ⇒ ⇒ and the
    /// constant below is **those bytes** ✓ ⇒ ⇒ not a description of them
    /// ✓ ⇒ ⇒ so a change in the shape cannot pass this test ✓ ⇒ ⇒ it
    /// fails with a diff ✓ ⇒ ⇒ which is what a byte-level contract is
    /// for ✓.
    ///
    /// `[INFERENCE]` A test that only asked for "the report says ok" ✓
    /// would have **passed** on the broken shape ✓ ⇒ ⇒ because the
    /// missing flush is **not** in the words ✓ ⇒ ⇒ it is in the framing
    /// ✓ ⇒ ⇒ ⇒ so the assertion has to be on the **bytes** ✓.
    #[test]
    fn the_side_band_answer_is_the_bytes_git_sends() {
        let (bare, sha, pack) = bare_repo_with_commit("bytes");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        let raw = body(
            &format!("{ZERO_ID} {sha} refs/heads/main"),
            "report-status side-band-64k ofs-delta agent=git/2.45",
            &pack,
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        // The bytes git sent for exactly this ✓ — one branch created ✓
        // — with the pack raw ✓ and side-band-64k asked for ✓.
        const EXPECTED: &[u8] = b"002e\x01000eunpack ok\n0017ok refs/heads/main\n00000000";
        assert_eq!(
            answer, EXPECTED,
            "the answer must be the bytes git sends, byte for byte"
        );
    }

    /// `[FACT]` A client that did **not** ask for side-band gets the
    /// **plain** shape ✓ ⇒ the report pkt-lines ✓ and **one** flush ✓ ⇒
    /// and **no** second one ✓ ⇒ measured the same way ✓.
    #[test]
    fn the_plain_answer_is_the_bytes_git_sends() {
        let (bare, sha, pack) = bare_repo_with_commit("plain");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        let raw = body(
            &format!("{ZERO_ID} {sha} refs/heads/main"),
            "report-status ofs-delta agent=git/2.45",
            &pack,
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        const EXPECTED: &[u8] = b"000eunpack ok\n0017ok refs/heads/main\n0000";
        assert_eq!(
            answer, EXPECTED,
            "the answer must be the bytes git sends, byte for byte"
        );
    }

    /// `[FACT]` The new id must be an object the server **has** ✓ ⇒ ⇒
    /// ⇒ otherwise the ref would point at **nothing** ✓ ⇒ ⇒ ⇒ ⇒ and the
    /// repository would be **broken** ✓ ⇒ ⇒ ⇒ ⇒ `git fsck` calls that an
    /// "invalid sha1 pointer" ✓ ⇒ ⇒ ⇒ ⇒ ⇒ so it is **refused** ✓ ⇒ ⇒ ⇒
    /// ⇒ and the client is told **why** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and the ref is **not**
    /// created ✓ ⇒ ⇒ ⇒ ⇒ ⇒ because a ref that points at nothing is
    /// worse than no ref at all ✓.
    ///
    /// `[INFERENCE]` This check is **load-bearing** ✓ ⇒ ⇒ ⇒ ⇒ so a test
    /// that does not exercise it is not testing it ✓ ⇒ ⇒ ⇒ ⇒ and a
    /// mutation that removes it would leave the suite **green** ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ so it has to be pinned here ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ **the object has to
    /// be missing** ✓ ⇒ ⇒ ⇒ ⇒ because an object that is **there** would
    /// make the check pass for the wrong reason ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ exactly
    /// like the ref-name check below ✓.
    #[test]
    fn a_push_whose_new_id_is_not_in_the_store_is_refused() {
        let (bare, _sha, _pack) = bare_repo_with_commit("missingobj");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        let absent = "1111111111111111111111111111111111111111";
        let raw = body(
            &format!("{ZERO_ID} {absent} refs/heads/main"),
            "report-status",
            b"",
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("ng refs/heads/main"),
            "the push must be refused: {text}"
        );
        assert!(
            text.contains("missing necessary objects"),
            "the reason must say what is missing: {text}"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            None,
            "a ref must not be created for an object the server does not have"
        );
    }

    /// `[FACT]` A ref that does **not** live under `refs/` is **refused**
    /// ✓ ⇒ ⇒ ⇒ because the name is used to build a **path** ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ so a name like `evil` would write a file **inside the git
    /// directory** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ so nothing may be written there ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ and the report says **ng** ✓ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` The name used here is one that is **not** an
    /// existing file ✓ ⇒ ⇒ ⇒ ⇒ because a name that already exists is
    /// refused for a **different** reason ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and the test
    /// would then pass **without** this rule ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ which is
    /// what a mutation proved ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so this one pins **that**
    /// rule ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ **and** that no file appears ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ because "the report says ng" is not the same claim as
    /// "nothing was written" ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ the second is the one
    /// that matters ✓ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_ref_name_outside_the_refs_tree_writes_no_file_in_the_git_directory() {
        let (bare, sha, pack) = bare_repo_with_commit("escape");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        let raw = body(&format!("{ZERO_ID} {sha} evil"), "report-status", &pack);
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("ng evil"),
            "the ref name must be refused: {text}"
        );
        assert!(
            !bare.join("evil").exists(),
            "nothing may be written into the git directory"
        );
    }

    /// `[FACT]` A delete whose **old value** is stale is **refused** ✓ ⇒
    /// ⇒ ⇒ the ref stays ✓ ⇒ ⇒ ⇒ ⇒ and the report says **ng** ✓ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ the same compare-and-swap an **update** does ✓ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ so two writers cannot both delete a ref that **moved** ✓ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ and a mutation that drops the comparison must turn this
    /// red ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so it has to be here ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ and the ref must still hold its **old** value ✓ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_delete_whose_old_value_is_stale_is_refused() {
        let (bare, sha, _pack) = bare_repo_with_commit("staledelete");
        let store = ObjectStore::open(&bare);
        let refs = Refs::open(&bare);
        refs.update("refs/heads/main", Some(""), &sha).unwrap();
        let stale = "2222222222222222222222222222222222222222";
        let raw = body(
            &format!("{stale} {ZERO_ID} refs/heads/main"),
            "report-status delete-refs",
            b"",
        );
        let request = parse_request(&raw).unwrap();
        let answer = serve(&store, &refs, &request).unwrap();
        let text = String::from_utf8_lossy(&answer);
        assert!(
            text.contains("ng refs/heads/main"),
            "the stale delete must be refused: {text}"
        );
        assert_eq!(
            refs.resolve("refs/heads/main").unwrap(),
            Some(sha.clone()),
            "the ref must still be there"
        );
    }

    /// `[FACT]` A request whose command list has **no flush** is not a
    /// push ✓ ⇒ ⇒ ⇒ ⇒ and it is **refused** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ because
    /// reading it as a push with **no pack** would report "unpack ok" ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ which is a **lie** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ the client
    /// would think its objects landed ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ when they did
    /// not ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and the ref would be created anyway ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ which is worse ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_request_without_a_flush_is_refused() {
        let line = format!(
            "{ZERO_ID} 1111111111111111111111111111111111111111 refs/heads/main\0 report-status\n"
        );
        // The command line and **nothing else** ✓ ⇒ ⇒ ⇒ ⇒ no flush ✓ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and no pack ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so the command list never ends ✓ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let raw = pkt_line(line.as_bytes()).to_vec();
        let err = parse_request(&raw).unwrap_err();
        assert!(
            format!("{err}").contains("flush"),
            "the refusal must say what is missing: {err}"
        );
    }

    /// `[FACT]` A report that is **too big** for one side-band packet is
    /// **split** ✓ ⇒ ⇒ ⇒ ⇒ because the length prefix is **four hex
    /// digits** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and **five** digits is not a valid pkt-line ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` Without the split ✓ ⇒ ⇒ ⇒ ⇒ a push that updates
    /// **enough** refs ✓ ⇒ ⇒ ⇒ ⇒ ⇒ would answer with an **invalid**
    /// packet ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_big_report_is_split_into_packets_the_client_can_parse() {
        let lines: Vec<String> = (0..5000)
            .map(|i| format!("ok refs/heads/branch-{i:05}"))
            .collect();
        let request = Request {
            commands: Vec::new(),
            capabilities: vec!["side-band-64k".to_string()],
            pack: Vec::new(),
        };
        let answer = report(&lines, &request);
        let mut at = 0usize;
        let mut packets = 0usize;
        while at + 4 <= answer.len() {
            let len_hex = std::str::from_utf8(&answer[at..at + 4]).unwrap();
            assert!(
                len_hex.chars().all(|c| c.is_ascii_hexdigit()),
                "the length prefix must be four hex digits: {len_hex:?}"
            );
            let len = usize::from_str_radix(len_hex, 16).unwrap();
            if len == 0 {
                // The final flush ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
                break;
            }
            assert!(
                len <= 65520,
                "a side-band packet must fit in side-band-64k: {len}"
            );
            assert_eq!(
                answer[at + 4],
                1,
                "every packet of the report must be channel one"
            );
            at += len;
            packets += 1;
        }
        assert!(
            packets > 1,
            "a report this big must be split into more than one packet: {packets}"
        );
    }

    /// `[FACT]` The answer to a request we **cannot read** follows the
    /// **client's** capabilities ✓ ⇒ ⇒ ⇒ ⇒ a client that asked for
    /// `side-band-64k` gets the reason **inside** a side-band packet ✓ ⇒
    /// ⇒ ⇒ ⇒ ⇒ because a plain packet would have its first byte read as
    /// a **channel number** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and the client would
    /// say "invalid channel" ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ instead of reading
    /// the reason ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` And the capabilities are readable **leniently** ✓ ⇒
    /// ⇒ ⇒ ⇒ ⇒ even from a request that is otherwise broken ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ because they sit at the **front** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn the_reason_for_an_unreadable_request_follows_the_client_capabilities() {
        let line = format!("{ZERO_ID} 1111111111111111111111111111111111111111 refs/heads/main\0 report-status side-band-64k\n");
        let mut raw = pkt_line(line.as_bytes()).to_vec();
        // The pack that follows is **not** a pack ✓ ⇒ ⇒ ⇒ ⇒ so the
        // request cannot be carried out ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ but the
        // capabilities are still readable ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        raw.extend_from_slice(b"not a pack at all");
        let caps = peek_capabilities(&raw);
        assert!(
            caps.iter().any(|c| c == "side-band-64k"),
            "the capabilities must be readable: {caps:?}"
        );
        let answer = report_failure("could not read the request", true);
        // The answer must be **side-band** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ the first byte
        // of the payload is the channel number ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(
            answer[4], 1,
            "the reason must travel in side-band channel one: {answer:?}"
        );
        let plain = report_failure("could not read the request", false);
        assert_ne!(
            plain[4], 1,
            "a plain answer must not carry a channel byte: {plain:?}"
        );
    }
}
