//! SHA-1, because that is what Git names its objects by.
//!
//! `[FACT]` Git identifies an object by the **SHA-1** of its bytes ✓ —
//! a 160-bit digest ✓, printed as forty hex characters ✓. The
//! dependency tree has `sha2` ✓ (that is SHA-256 ✓) but **no SHA-1** ✓
//! ⇒ it is written here ✓, because this repository does not add crates ✓.
//!
//! `[FACT]` SHA-1 is broken for collision resistance ✓ — that is why
//! Git has a SHA-256 repository format ✓ — but it is still what Git
//! computes ✓, and an object id has to match Git's **byte for byte** ✓
//! or the repository is a different repository ✓.
//!
//! `[INFERENCE]` This is a plain implementation of the published
//! algorithm ✓ (FIPS 180-4 ✓) — there is nothing clever in it ✓ and
//! nothing to be clever about ✓.

/// The SHA-1 digest of `data`.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    // The five working variables, seeded with the algorithm's constants.
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];

    // The message is padded to a multiple of 64 bytes: a `1` bit, then
    // zeroes, then the length **in bits** as eight big-endian bytes.
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for block in message.chunks(64) {
        // The eighty words of the message schedule.
        let mut w = [0u32; 80];
        for (i, word) in w.iter_mut().enumerate().take(16) {
            *word = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// The SHA-1 digest of `data`, as the forty hex characters Git prints.
pub fn sha1_hex(data: &[u8]) -> String {
    hex(&sha1(data))
}

/// The hex form of some bytes ✓ — two characters per byte ✓, lower case
/// ✓, the way Git prints an object id ✓.
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap_or('0'));
    }
    out
}

/// The bytes behind forty hex characters ✓.
///
/// `[FACT]` An object id is **forty hex characters** ✓ — twenty bytes ✓
/// ⇒ the two forms are the same id ✓ ⇒ a reader that has an id in one
/// form and needs the other needs this ✓.
///
/// `[FACT]` A hex character is one of `0-9` ✓ `a-f` ✓ `A-F` ✓ ⇒
/// anything else is **not** an id ✓ ⇒ it is **refused** ✓ — a reader
/// that guessed would look up an object that does not exist ✓.
pub fn from_hex(text: &str) -> crate::error::Result<[u8; 20]> {
    if text.len() != 40 {
        return Err(crate::error::GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("an object id is forty hex characters, not {}", text.len()),
        )));
    }
    let bytes = text.as_bytes();
    let mut out = [0u8; 20];
    for (index, slot) in out.iter_mut().enumerate() {
        let high = nibble(bytes[index * 2])?;
        let low = nibble(bytes[index * 2 + 1])?;
        *slot = (high << 4) | low;
    }
    Ok(out)
}

/// One hex character's value ✓ — or an error ✓.
fn nibble(byte: u8) -> crate::error::Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(crate::error::GitGitError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a hex character is 0-9 or a-f, not {}", byte as char),
        ))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// `[FACT]` The published test vectors ✓ — the empty message ✓, the
    /// three-letter one ✓, the fox ✓, and the million-`a` one ✓ (that
    /// last one is the one that catches an implementation that only
    /// looks right on short inputs ✓).
    #[test]
    fn the_published_test_vectors_hold() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha1_hex(b"The quick brown fox jumps over the lazy dog"),
            "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
        );
        let million = vec![b'a'; 1_000_000];
        assert_eq!(
            sha1_hex(&million),
            "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
        );
    }

    /// `[FACT]` A message that lands exactly on a block boundary ✓ takes
    /// a **second** block for its length ✓ — an implementation that pads
    /// to 56 bytes and stops would answer something else ✓.
    #[test]
    fn a_message_on_the_block_boundary_is_padded_correctly() {
        // 55 bytes: the length does not fit, so a whole extra block.
        assert_eq!(
            sha1_hex(&[b'a'; 55]),
            "c1c8bbdc22796e28c0e15163d20899b65621d65a"
        );
        // 56 bytes: the length fits exactly.
        assert_eq!(
            sha1_hex(&[b'a'; 56]),
            "c2db330f6083854c99d4b5bfb6e8f29f201be699"
        );
    }

    /// `[FACT]` The digest is twenty bytes ✓ — 160 bits ✓ — and the hex
    /// form is forty characters ✓.
    #[test]
    fn the_digest_has_the_shape_git_expects() {
        assert_eq!(sha1(b"x").len(), 20);
        assert_eq!(sha1_hex(b"x").len(), 40);
    }

    /// `[FACT]` The hex form and the bytes are **the same id** ✓ ⇒ a
    /// reader that has one and needs the other can go both ways ✓.
    #[test]
    fn hex_and_bytes_are_the_same_id() {
        let bytes = sha1(b"hello");
        let text = hex(&bytes);
        assert_eq!(from_hex(&text).unwrap(), bytes);
        // `[FACT]` Upper case is the same id ✓ — git prints lower case ✓
        // but an id that arrives from a client may be either ✓.
        assert_eq!(from_hex(&text.to_uppercase()).unwrap(), bytes);
    }

    /// `[FACT]` Anything that is **not** forty hex characters is **not an
    /// id** ✓ ⇒ it is refused ✓ — a reader that guessed would look up
    /// an object that does not exist ✓.
    #[test]
    fn something_that_is_not_an_id_is_refused() {
        assert!(from_hex("abc").is_err(), "a short id must be refused");
        assert!(
            from_hex("0123456789abcdef0123456789abcdef0123456g").is_err(),
            "a non-hex character must be refused"
        );
        assert!(
            from_hex("0123456789abcdef0123456789abcdef01234567 ").is_err(),
            "a trailing space must be refused"
        );
    }
}
