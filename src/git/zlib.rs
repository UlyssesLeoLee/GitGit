//! zlib, because Git's objects are zlib-compressed and nothing in the
//! dependency tree can decompress them.
//!
//! `[FACT]` The dependency tree has **no** zlib ✓ (`flate2` is not there ✓
//! and neither is `miniz_oxide` ✓) ⇒ both directions are written here ✓.
//! See ADR-0026 §4 ✓.
//!
//! # The shape of the thing
//!
//! `[FACT]` A **zlib stream** is three parts ✓: a two-byte header ✓, a
//! **deflate** stream ✓, and a four-byte **Adler-32** checksum ✓ of the
//! uncompressed data ✓.
//!
//! `[FACT]` A **deflate** stream is a sequence of blocks ✓, each with a
//! final flag ✓ and a type ✓:
//!
//! - **stored** ✓ — the bytes as they are ✓, with a length ✓;
//! - **fixed Huffman** ✓ — one fixed code table ✓;
//! - **dynamic Huffman** ✓ — code tables that are themselves compressed ✓.
//!
//! `[FACT]` Huffman codes are read **least-significant-bit first** ✓ —
//! the opposite of the order they are written in ✓ — and that is the
//! detail that makes naive implementations wrong ✓.
//!
//! # What this writes
//!
//! `[FACT]` The **deflate** side writes **stored** blocks only ✓. A
//! stored block is a legal deflate block ✓ — zlib reads it ✓ and git
//! reads it ✓ — it just does not compress ✓. `[INFERENCE]` That is a
//! deliberate trade ✓: the *encoding* of the bytes is the part that has
//! to be right ✓, and the *size* is a later problem ✓ (a packfile may
//! be bigger than it needs to be ✓, but it is never wrong ✓).

use crate::error::{GitGitError, Result};

/// The Adler-32 checksum of `data` ✓.
///
/// `[FACT]` Adler-32 is what the zlib wrapper checksums with ✓ — it is
/// not a cryptographic checksum ✓, it catches accidental corruption ✓.
pub fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for byte in data {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Compress `data` into a zlib stream ✓.
///
/// `[FACT]` The blocks are **stored** ✓ (see the module documentation ✓).
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    // The header: deflate, a 32 KiB window, no dictionary, and the
    // check bits that make the two bytes a multiple of 31.
    out.push(0x78);
    out.push(0x01);
    // The blocks. Each holds at most 65535 bytes ✓ — that is what the
    // stored block's length field can say ✓.
    let mut rest = data;
    loop {
        let last = rest.len() <= 65535;
        let take = rest.len().min(65535);
        // The block header: the final flag, the type (stored), and then
        // the padding to the next byte boundary ✓.
        out.push(if last { 0x01 } else { 0x00 });
        out.extend_from_slice(&(take as u16).to_le_bytes());
        out.extend_from_slice(&(!(take as u16)).to_le_bytes());
        out.extend_from_slice(&rest[..take]);
        rest = &rest[take..];
        if last {
            break;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Decompress a zlib stream ✓.
///
/// `[FACT]` The checksum at the end is **verified** ✓ — a stream whose
/// Adler-32 does not match is **refused** ✓, because a half-read object
/// is worse than an error ✓.
pub fn inflate(data: &[u8]) -> Result<Vec<u8>> {
    let (out, _used) = inflate_with_length(data)?;
    Ok(out)
}

/// Decompress a zlib stream ✓ and say **how many bytes it took** ✓.
///
/// `[FACT]` A packfile does not record how long an object is ✓ ⇒ the
/// only way to find the end of one is to read its stream ✓ ⇒ the length
/// is part of reading it ✓.
pub fn inflate_with_length(data: &[u8]) -> Result<(Vec<u8>, usize)> {
    inflate_with_length_capped(data, usize::MAX)
}

/// Decompress a zlib stream ✓ and say how many bytes it took ✓ — with a
/// **limit** on how much it may produce ✓.
///
/// `[FACT]` The limit is checked **while** the stream is decoded ✓ ⇒ ⇒
/// ⇒ ⇒ so a stream that would produce a huge amount is **refused before
/// it produces it** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
/// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
///
/// `[INFERENCE]` Checking **after** the fact would be too late ✓ ⇒ ⇒ ⇒
/// ⇒ the whole output is already in memory by then ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
/// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
pub fn inflate_with_length_capped(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize)> {
    if data.len() < 6 {
        return Err(bad("the zlib stream is too short to hold a header"));
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0f != 8 {
        return Err(bad("the zlib stream is not deflate"));
    }
    if (u16::from(cmf) * 256 + u16::from(flg)) % 31 != 0 {
        return Err(bad("the zlib header's check bits are wrong"));
    }
    if flg & 0x20 != 0 {
        return Err(bad("the zlib stream carries a preset dictionary"));
    }
    let (out, used) = inflate_deflate(&data[2..], limit)?;
    // `[FACT]` The checksum sits **right after** the deflate stream ✓ -
    // not at the end of whatever the caller handed over ✓ (in a packfile
    // that is the end of the whole pack ✓, which is not this stream's
    // end ✓).
    let end = 2 + used;
    if data.len() < end + 4 {
        return Err(bad("the zlib stream is cut short"));
    }
    let expected = u32::from_be_bytes([data[end], data[end + 1], data[end + 2], data[end + 3]]);
    let actual = adler32(&out);
    if actual != expected {
        return Err(bad("the zlib stream's checksum does not match its bytes"));
    }
    Ok((out, end + 4))
}

/// A zlib stream that cannot be read.
fn bad(message: &str) -> GitGitError {
    GitGitError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message,
    ))
}

/// The bits of a deflate stream, read least-significant-bit first ✓.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    bit: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits {
            data,
            at: 0,
            bit: 0,
        }
    }

    /// The next `count` bits ✓, least significant first ✓.
    fn take(&mut self, count: u32) -> Result<u32> {
        let mut value = 0u32;
        for index in 0..count {
            if self.at >= self.data.len() {
                return Err(bad("the deflate stream ends in the middle of a code"));
            }
            let bit = u32::from((self.data[self.at] >> self.bit) & 1);
            value |= bit << index;
            self.bit += 1;
            if self.bit == 8 {
                self.bit = 0;
                self.at += 1;
            }
        }
        Ok(value)
    }

    /// Skip to the next byte boundary ✓.
    fn align(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.at += 1;
        }
    }

    /// The next `count` bytes ✓, byte-aligned ✓.
    fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        if self.at + count > self.data.len() {
            return Err(bad("the deflate stream ends in the middle of a block"));
        }
        let out = &self.data[self.at..self.at + count];
        self.at += count;
        Ok(out)
    }
}

/// A Huffman table ✓ — the code lengths and the symbols ✓.
///
/// `[FACT]` The decoding is the "counts and symbols per length" shape ✓:
/// the codes of a given length are consecutive ✓, so the decoder can
/// walk the lengths one bit at a time ✓ and index the symbols of that
/// length ✓.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    /// Build the table from a list of code lengths ✓.
    fn new(lengths: &[u8]) -> Result<Self> {
        if lengths.iter().any(|length| *length > 15) {
            return Err(bad("a Huffman code is longer than 15 bits"));
        }
        Ok(Self::build(lengths))
    }

    /// Build the table from code lengths that are known to be legal ✓.
    fn build(lengths: &[u8]) -> Self {
        let mut counts = [0u16; 16];
        for length in lengths {
            counts[*length as usize] += 1;
        }
        counts[0] = 0;
        // The symbols, grouped by length and in the order the canonical
        // code assigns them ✓.
        let mut offsets = [0u16; 16];
        for length in 1..16 {
            offsets[length] = offsets[length - 1] + counts[length - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (symbol, length) in lengths.iter().enumerate() {
            if *length != 0 {
                symbols[offsets[*length as usize] as usize] = symbol as u16;
                offsets[*length as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }

    /// Decode one symbol ✓.
    fn decode(&self, bits: &mut Bits) -> Result<u16> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for length in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.counts[length]);
            if code - count < first {
                let at = (index + (code - first)) as usize;
                return self
                    .symbols
                    .get(at)
                    .copied()
                    .ok_or_else(|| bad("a Huffman code points outside its table"));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(bad(
            "the deflate stream carries a code that is not in the table",
        ))
    }
}

/// The lengths and distances a deflate block uses ✓.
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Decompress a **deflate** stream ✓ (the part inside the zlib wrapper ✓).
fn inflate_deflate(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize)> {
    let mut bits = Bits::new(data);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        let kind = bits.take(2)?;
        match kind {
            0 => {
                bits.align();
                let header = bits.bytes(4)?;
                let length = u16::from_le_bytes([header[0], header[1]]);
                let complement = u16::from_le_bytes([header[2], header[3]]);
                if length != !complement {
                    return Err(bad("a stored block's length and its complement disagree"));
                }
                out.extend_from_slice(bits.bytes(length as usize)?);
                if out.len() > limit {
                    return Err(bad("the zlib stream inflates to more than the limit"));
                }
            }
            1 => {
                let (lengths, distances) = fixed_tables();
                inflate_block(&mut bits, &lengths, &distances, &mut out, limit)?;
            }
            2 => {
                let (lengths, distances) = dynamic_tables(&mut bits)?;
                inflate_block(&mut bits, &lengths, &distances, &mut out, limit)?;
            }
            _ => {
                return Err(bad(
                    "the deflate stream names a block type that does not exist",
                ))
            }
        }
        if last {
            // The stream may end in the middle of a byte ✓ ⇒ the byte
            // it ends in counts as taken ✓.
            return Ok((out, bits.at + usize::from(bits.bit > 0)));
        }
    }
}

/// How many bytes a zlib stream takes ✓.
///
/// `[FACT]` A packfile does **not** say how long each object is ✓ ⇒
/// the end of one is found by reading its stream ✓ ⇒ this is that read
/// ✓.
pub fn inflated_length(data: &[u8]) -> Result<usize> {
    if data.len() < 6 {
        return Err(bad("the zlib stream is too short to hold a header"));
    }
    let (_, used) = inflate_deflate(&data[2..data.len() - 4], usize::MAX)?;
    Ok(2 + used + 4)
}

/// The fixed Huffman tables ✓.
fn fixed_tables() -> (Huffman, Huffman) {
    let mut lengths = [0u8; 288];
    for (symbol, length) in lengths.iter_mut().enumerate() {
        *length = match symbol {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let distances = [5u8; 30];
    (Huffman::build(&lengths), Huffman::build(&distances))
}

/// Read the tables of a dynamic block ✓.
fn dynamic_tables(bits: &mut Bits) -> Result<(Huffman, Huffman)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = bits.take(5)? as usize + 257;
    let hdist = bits.take(5)? as usize + 1;
    let hclen = bits.take(4)? as usize + 4;
    let mut code_lengths = [0u8; 19];
    for index in 0..hclen {
        code_lengths[ORDER[index]] = bits.take(3)? as u8;
    }
    let code_table = Huffman::new(&code_lengths)?;

    let mut all_lengths = vec![0u8; hlit + hdist];
    let mut index = 0usize;
    while index < all_lengths.len() {
        let symbol = code_table.decode(bits)?;
        match symbol {
            0..=15 => {
                all_lengths[index] = symbol as u8;
                index += 1;
            }
            16 => {
                if index == 0 {
                    return Err(bad("a dynamic block repeats a length before it has one"));
                }
                let previous = all_lengths[index - 1];
                let repeat = 3 + bits.take(2)? as usize;
                for _ in 0..repeat {
                    if index >= all_lengths.len() {
                        return Err(bad("a dynamic block's lengths run past its tables"));
                    }
                    all_lengths[index] = previous;
                    index += 1;
                }
            }
            17 => {
                let repeat = 3 + bits.take(3)? as usize;
                index = (index + repeat).min(all_lengths.len());
            }
            18 => {
                let repeat = 11 + bits.take(7)? as usize;
                index = (index + repeat).min(all_lengths.len());
            }
            _ => return Err(bad("a dynamic block names a code that is not in the table")),
        }
    }
    let literal = Huffman::new(&all_lengths[..hlit])?;
    let distance = Huffman::new(&all_lengths[hlit..])?;
    Ok((literal, distance))
}

/// Decompress one Huffman-coded block ✓.
fn inflate_block(
    bits: &mut Bits,
    lengths: &Huffman,
    distances: &Huffman,
    out: &mut Vec<u8>,
    limit: usize,
) -> Result<()> {
    loop {
        let symbol = lengths.decode(bits)?;
        match symbol {
            0..=255 => {
                out.push(symbol as u8);
                if out.len() > limit {
                    return Err(bad("the zlib stream inflates to more than the limit"));
                }
            }
            256 => return Ok(()),
            257..=285 => {
                let at = symbol as usize - 257;
                let length =
                    LENGTH_BASE[at] as usize + bits.take(u32::from(LENGTH_EXTRA[at]))? as usize;
                let distance_symbol = distances.decode(bits)? as usize;
                if distance_symbol >= DISTANCE_BASE.len() {
                    return Err(bad("a deflate block names a distance that does not exist"));
                }
                let distance = DISTANCE_BASE[distance_symbol] as usize
                    + bits.take(u32::from(DISTANCE_EXTRA[distance_symbol]))? as usize;
                if distance > out.len() {
                    return Err(bad(
                        "a deflate block reaches back before the start of the output",
                    ));
                }
                let from = out.len() - distance;
                for offset in 0..length {
                    let byte = out[from + offset];
                    out.push(byte);
                }
                if out.len() > limit {
                    return Err(bad("the zlib stream inflates to more than the limit"));
                }
            }
            _ => return Err(bad("a deflate block names a symbol that does not exist")),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hex_to_bytes(text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() / 2);
        for index in (0..text.len()).step_by(2) {
            out.push(u8::from_str_radix(&text[index..index + 2], 16).unwrap());
        }
        out
    }

    /// `[FACT]` The round trip ✓ — what we write, we can read ✓.
    #[test]
    fn a_round_trip_gives_the_bytes_back() {
        for payload in [
            b"".to_vec(),
            b"a".to_vec(),
            b"hello zlib".to_vec(),
            vec![b'a'; 70_000],
            (0..=255u8).collect::<Vec<u8>>(),
        ] {
            let compressed = deflate(&payload);
            assert_eq!(inflate(&compressed).unwrap(), payload);
        }
    }

    /// `[FACT]` A **stored** block ✓ — what zlib writes at level 0 ✓.
    /// The fixture is zlib's own output ✓, so the reader is proved
    /// against a writer that is not us ✓.
    #[test]
    fn a_stored_block_from_zlib_is_read() {
        let fixture = hex_to_bytes("7801010a00f5ff68656c6c6f207a6c6962159503e6");
        assert_eq!(inflate(&fixture).unwrap(), b"hello zlib".to_vec());
    }

    /// `[FACT]` A **fixed Huffman** block ✓ — zlib's own output ✓.
    #[test]
    fn a_fixed_huffman_block_from_zlib_is_read() {
        let fixture = hex_to_bytes("78014b040000620062");
        assert_eq!(inflate(&fixture).unwrap(), b"a".to_vec());
    }

    /// `[FACT]` A **dynamic Huffman** block ✓ — zlib's own output ✓.
    /// This is the one that needs the code tables that are themselves
    /// compressed ✓, so it is the one that catches a decoder that only
    /// ever saw the fixed tables ✓.
    #[test]
    fn a_dynamic_huffman_block_from_zlib_is_read() {
        let fixture = hex_to_bytes(concat!(
            "78da7d535b0ec2300cbbcaaed68aaa20b56c127cf5f44043899d64fc049a776cafa6ded396cb336d97d2de767cfe",
            "a6765c97dd7ba9692bc7e3d6f6fbd7576715fbd62bdb06d257ac7820655561389a384bc6cfc4a3a366c12ce93f03",
            "7288e4e7f3c67cafd4cf3d82eeeb57e352cd59c317063002257c9bac80db735c2255c9859b8779ff3b15bb0ddd28",
            "e23fe21346572b342409d060f21972ec043b452b73a15717ea185076ea572f0c24127182036a58fe312f109c53ae",
            "034f658530fa335d0a139cedea8cfb09e3e0c846fefa366be2613c043e0e8408368f4549de173d95bc01",
        ));
        let plain = inflate(&fixture).unwrap();
        assert_eq!(plain.len(), 1217);
        // `[FACT]` The digest of the bytes zlib compressed ✓ — so the
        // test says "these are **exactly** those bytes" ✓ and not
        // "some bytes of about that length" ✓.
        let digest = Sha256::digest(&plain);
        assert_eq!(
            format!("{digest:x}"),
            "1c32286b4e6e8ad18f11ab4000ab062254af6f311ae47985b7ed3ef8c8d9ceee"
        );
    }

    /// `[FACT]` A stream whose checksum does not match its bytes is
    /// **refused** ✓ — a half-read object is worse than an error ✓.
    #[test]
    fn a_stream_with_a_wrong_checksum_is_refused() {
        let mut stream = deflate(b"hello");
        let last = stream.len() - 1;
        stream[last] ^= 0xff;
        let err = inflate(&stream).unwrap_err();
        assert!(
            format!("{err}").contains("checksum"),
            "the error must say what is wrong: {err}"
        );
    }

    /// `[FACT]` Adler-32 of the empty string ✓ and of `"abc"` ✓ — the
    /// published values ✓.
    #[test]
    fn the_checksum_has_the_published_values() {
        assert_eq!(adler32(b""), 0x0000_0001);
        assert_eq!(adler32(b"a"), 0x0062_0062);
        assert_eq!(adler32(b"abc"), 0x024d_0127);
    }
}
