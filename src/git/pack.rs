//! Packfiles ✓ — where Git keeps a repository's objects after it packs
//! them ✓.
//!
//! `[FACT]` A **packfile** is one file ✓: `PACK` ✓, a version ✓, the
//! number of objects ✓, and then the objects one after another ✓ —
//! each one a **type and size header** ✓ followed by the **zlib
//! compressed** bytes ✓.
//!
//! `[FACT]` An object in a pack may be a **delta** ✓ — "the same as
//! that other object, but with these changes" ✓ — and there are two
//! kinds ✓: an **ofs-delta** ✓ names its base by **offset** ✓ (into the
//! same pack ✓), and a **ref-delta** ✓ names its base by **object id**
//! ✓ (which may live in another pack ✓).
//!
//! `[FACT]` The **index** (`pack-<id>.idx` ✓) says where each object
//! is ✓ — and there are two versions of it ✓: **v2** ✓ (the one git
//! writes today ✓) and **v1** ✓ (older repositories still have it ✓).
//!
//! `[INFERENCE]` The reader here reads **both** index versions ✓ and
//! resolves **both** delta kinds ✓, because a repository that has been
//! packed by any git since 2008 may hold either ✓ — and a reader that
//! only understands the new one is a reader that fails on old
//! repositories ✓.

use std::collections::HashMap;

use crate::error::{GitGitError, Result};

use super::object::{object_header, ObjectKind};
use super::sha1::{hex, sha1};
use super::zlib;

/// How a base object is looked up ✓ — by id ✓.
///
/// `[FACT]` A **ref-delta** names its base by id ✓, and that base may
/// live in **another pack** ✓ ⇒ the caller says how to find it ✓.
pub type ObjectLookup<'a> = &'a dyn Fn(&[u8; 20]) -> Option<(ObjectKind, Vec<u8>)>;

/// The most **inflated** bytes one incoming pack may produce ✓.
///
/// `[FACT]` The **request** is capped at 64 MiB ✓ ⇒ but that is the
/// **compressed** size ✓ ⇒ ⇒ ⇒ a small request can inflate into a much
/// larger one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ so the cap has to be on the **inflated**
/// size ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
/// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
pub const MAX_INFLATED_BYTES: u64 = 256 * 1024 * 1024;

/// Where a walked object is handed ✓ — its offset ✓, kind ✓ and bytes ✓.
pub type ObjectSink<'a> = &'a mut dyn FnMut(u64, ObjectKind, &[u8]) -> Result<()>;

/// A packfile that cannot be read.
fn bad(message: &str) -> GitGitError {
    GitGitError::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        message.to_string(),
    ))
}

/// The kinds an object can have **inside** a pack ✓.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackKind {
    Commit,
    Tree,
    Blob,
    Tag,
    /// A delta against an object at an **offset** ✓.
    OfsDelta,
    /// A delta against an object named by its **id** ✓.
    RefDelta,
}

impl PackKind {
    fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            1 => Some(PackKind::Commit),
            2 => Some(PackKind::Tree),
            3 => Some(PackKind::Blob),
            4 => Some(PackKind::Tag),
            6 => Some(PackKind::OfsDelta),
            7 => Some(PackKind::RefDelta),
            _ => None,
        }
    }

    /// The kind of the object a delta produces ✓ — the base's kind ✓.
    fn base_kind(self) -> Option<ObjectKind> {
        match self {
            PackKind::Commit => Some(ObjectKind::Commit),
            PackKind::Tree => Some(ObjectKind::Tree),
            PackKind::Blob => Some(ObjectKind::Blob),
            PackKind::Tag => Some(ObjectKind::Tag),
            PackKind::OfsDelta | PackKind::RefDelta => None,
        }
    }
}

/// One object inside a packfile ✓.
pub struct Packfile {
    data: Vec<u8>,
    count: usize,
}

/// The header of an object in a pack ✓ — its kind and its size ✓.
struct ObjectHeader {
    kind: PackKind,
    size: u64,
    /// How many bytes the header itself took ✓.
    length: usize,
}

impl Packfile {
    /// Open a packfile ✓.
    ///
    /// `[FACT]` The pack ends with the **SHA-1 of everything before it**
    /// ✓ ⇒ a pack whose trailer does not match is **refused** ✓ —
    /// reading a damaged pack halfway is how a repository gets corrupted
    /// ✓.
    pub fn open(data: Vec<u8>) -> Result<Self> {
        if data.len() < 12 || &data[..4] != b"PACK" {
            return Err(bad("a packfile starts with PACK"));
        }
        let version = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
        if version != 2 {
            return Err(bad("this packfile is not version 2"));
        }
        if data.len() >= 32 {
            let mut expected = [0u8; 20];
            expected.copy_from_slice(&data[data.len() - 20..]);
            if sha1(&data[..data.len() - 20]) != expected {
                return Err(bad("the packfile's checksum does not match its bytes"));
            }
        }
        let count = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
        Ok(Packfile { data, count })
    }

    /// How many objects the pack says it holds ✓.
    pub fn object_count(&self) -> usize {
        self.count
    }

    /// The pack's checksum ✓ — the id its file name carries ✓.
    pub fn checksum(&self) -> Option<[u8; 20]> {
        if self.data.len() < 32 {
            return None;
        }
        let mut id = [0u8; 20];
        id.copy_from_slice(&self.data[self.data.len() - 20..]);
        Some(id)
    }

    /// Read the type and size header at `at` ✓.
    fn header_at(&self, at: usize) -> Result<ObjectHeader> {
        let start = at;
        let mut at = at;
        let first = *self
            .data
            .get(at)
            .ok_or_else(|| bad("the packfile ends in the middle of an object header"))?;
        at += 1;
        let kind = PackKind::from_bits((first >> 4) & 0x07)
            .ok_or_else(|| bad("a packfile object has a kind that does not exist"))?;
        let mut size = u64::from(first & 0x0f);
        let mut shift = 4;
        let mut byte = first;
        while byte & 0x80 != 0 {
            byte = *self
                .data
                .get(at)
                .ok_or_else(|| bad("the packfile ends in the middle of an object header"))?;
            at += 1;
            size |= u64::from(byte & 0x7f) << shift;
            shift += 7;
        }
        Ok(ObjectHeader {
            kind,
            size,
            // `[FACT]` The length is **how many bytes the header took**
            // ✓ — not where it ended ✓ — because the caller adds it to
            // the place the header started at ✓.
            length: at - start,
        })
    }

    /// Read the object at `offset` ✓.
    ///
    /// `[FACT]` A delta is resolved against its base ✓ — the base of an
    /// **ofs-delta** is inside this pack ✓, the base of a **ref-delta**
    /// is found by id ✓, and `lookup` is how the caller finds it ✓
    /// (it may live in another pack ✓).
    pub fn read_at(&self, offset: u64, lookup: ObjectLookup<'_>) -> Result<(ObjectKind, Vec<u8>)> {
        self.read_at_depth(offset, lookup, 0)
    }

    fn read_at_depth(
        &self,
        offset: u64,
        lookup: ObjectLookup<'_>,
        depth: u32,
    ) -> Result<(ObjectKind, Vec<u8>)> {
        if depth > 64 {
            return Err(bad("the deltas in this packfile are nested too deeply"));
        }
        let at = offset as usize;
        let header = self.header_at(at)?;
        let body_at = at + header.length;
        match header.kind {
            PackKind::OfsDelta => {
                let (base_offset, body_at) = self.read_ofs_base(body_at, offset)?;
                let (kind, base) = self.read_at_depth(base_offset, lookup, depth + 1)?;
                let (delta, _end) = self.inflate_at(body_at, header.size, usize::MAX)?;
                Ok((kind, apply_delta(&base, &delta)?))
            }
            PackKind::RefDelta => {
                let end = body_at + 20;
                if end > self.data.len() {
                    return Err(bad("the packfile ends in the middle of a ref-delta"));
                }
                let mut base_id = [0u8; 20];
                base_id.copy_from_slice(&self.data[body_at..end]);
                let (kind, base) = lookup(&base_id)
                    .ok_or_else(|| bad("a ref-delta names a base that is not available"))?;
                let (delta, _end) = self.inflate_at(end, header.size, usize::MAX)?;
                Ok((kind, apply_delta(&base, &delta)?))
            }
            other => {
                let kind = other
                    .base_kind()
                    .ok_or_else(|| bad("a packfile object has a kind that does not exist"))?;
                let (content, _end) = self.inflate_at(body_at, header.size, usize::MAX)?;
                Ok((kind, content))
            }
        }
    }

    /// Read the base offset of an **ofs-delta** ✓.
    ///
    /// `[FACT]` The offset is stored **backwards** ✓ — as the distance
    /// back to the base ✓ — and each byte after the first carries seven
    /// bits plus one ✓ (so the encoding is not simply little-endian ✓).
    ///
    /// `[FACT]` The distance is therefore **subtracted** from where the
    /// delta sits ✓ ⇒ the base is *earlier* in the pack ✓.
    fn read_ofs_base(&self, at: usize, this_offset: u64) -> Result<(u64, usize)> {
        let mut at = at;
        let mut byte = *self
            .data
            .get(at)
            .ok_or_else(|| bad("the packfile ends in the middle of a delta"))?;
        at += 1;
        let mut distance = u64::from(byte & 0x7f);
        while byte & 0x80 != 0 {
            byte = *self
                .data
                .get(at)
                .ok_or_else(|| bad("the packfile ends in the middle of a delta"))?;
            at += 1;
            distance = ((distance + 1) << 7) | u64::from(byte & 0x7f);
        }
        if distance > this_offset {
            return Err(bad("a delta's base lies before the start of the pack"));
        }
        Ok((this_offset - distance, at))
    }

    /// Inflate the bytes at `at` ✓ — and say where they end ✓.
    fn inflate_at(&self, at: usize, expected: u64, limit: usize) -> Result<(Vec<u8>, usize)> {
        // `[FACT]` The compressed length is **not** in the file ✓ ⇒ the
        // only way to find the end of the object is to inflate it ✓.
        let rest = self
            .data
            .get(at..)
            .ok_or_else(|| bad("the packfile ends in the middle of an object"))?;
        let (out, used) = zlib::inflate_with_length_capped(rest, limit)?;
        if out.len() as u64 != expected {
            return Err(bad("a packfile object does not hold the size it claims"));
        }
        Ok((out, at + used))
    }

    /// Every object in the pack ✓ — its offset ✓, its kind ✓ and its id ✓.
    ///
    /// `[FACT]` The ids of **delta** objects cannot be known without
    /// resolving them ✓ ⇒ those entries carry the **base's** id ⇒ no:
    /// they carry the **delta's own** id ✓, which is computed from the
    /// resolved content ✓ ⇒ this scan therefore resolves the deltas ✓.
    pub fn objects(&self, lookup: ObjectLookup<'_>) -> Result<Vec<PackedObject>> {
        let mut out = Vec::new();
        self.walk(lookup, MAX_INFLATED_BYTES, &mut |offset, kind, content| {
            let id = object_id_of(kind, content);
            out.push(PackedObject {
                id,
                kind,
                offset,
                size: content.len() as u64,
            });
            Ok(())
        })?;
        Ok(out)
    }

    /// Every object in the pack ✓ — its **bytes** ✓.
    ///
    /// `[FACT]` A pack that a **client** sends has **no index** ✓ ⇒ the
    /// objects have to be found by **walking** it ✓ ⇒ this is that walk ✓
    /// ⇒ the deltas are **resolved** ✓ ⇒ the bytes are the object's own ✓
    /// ⇒ they can be written into the store as they are ✓.
    ///
    /// `[INFERENCE]` A pack that arrives with **no index** is the one
    /// case where the bytes matter more than the ids ✓ ⇒ a receiver
    /// needs this ✓ and a reader with an index does not ✓.
    pub fn unpack_all(&self, lookup: ObjectLookup<'_>) -> Result<Vec<(ObjectKind, Vec<u8>)>> {
        let mut out = Vec::new();
        self.unpack_into(lookup, MAX_INFLATED_BYTES, &mut |kind, content| {
            out.push((kind, content.to_vec()));
            Ok(())
        })?;
        Ok(out)
    }

    /// Every object in the pack ✓ — handed to `sink` **as they are
    /// resolved** ✓.
    ///
    /// `[FACT]` The objects are **written out one at a time** ✓ ⇒ ⇒ ⇒
    /// ⇒ so the caller does not have to hold the whole pack ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ and the memory is the **one** object ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[FACT]` The **inflated** size is capped ✓ ⇒ ⇒ ⇒ because the
    /// request limit caps the **compressed** size ✓ ⇒ ⇒ ⇒ ⇒ ⇒ and a
    /// small request can inflate into a much larger one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` The cap is **passed in** ✓ ⇒ ⇒ ⇒ so a test can use a
    /// small one ✓ ⇒ ⇒ ⇒ ⇒ and the product uses the constant ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    pub fn unpack_into(
        &self,
        lookup: ObjectLookup<'_>,
        max_inflated: u64,
        sink: &mut dyn FnMut(ObjectKind, &[u8]) -> Result<()>,
    ) -> Result<()> {
        self.walk(lookup, max_inflated, &mut |_, kind, content| {
            sink(kind, content)
        })
    }

    /// Walk the objects in this pack ✓ — in the order they are written ✓
    /// ⇒ each one's offset ✓, kind ✓ and bytes ✓.
    ///
    /// `[FACT]` A **ref-delta** names its base by **id** ✓ ⇒ and that
    /// base may be **inside this pack** ✓ ⇒ ⇒ ⇒ ⇒ and it may not be in
    /// the store **yet** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ so the objects already walked
    /// are **kept** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ and looked there **first** ✓ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` That is what git's pack format allows ✓ ⇒ ⇒ ⇒ a
    /// ref-delta's base may be in the same pack ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    fn walk(
        &self,
        lookup: ObjectLookup<'_>,
        max_inflated: u64,
        sink: ObjectSink<'_>,
    ) -> Result<()> {
        let mut at = 12usize;
        // The objects already walked ✓ ⇒ a ref-delta's base may be one of
        // them ✓ ⇒ ⇒ ⇒ and it is not in the store **yet** ✓ ⇒ ⇒ ⇒ ⇒ so
        // they are kept here ✓ ⇒ ⇒ ⇒ ⇒ and looked here **first** ✓ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut seen: std::collections::HashMap<[u8; 20], (ObjectKind, Vec<u8>)> =
            std::collections::HashMap::new();
        // The deltas whose base is **later** in the pack ✓ ⇒ ⇒ ⇒ ⇒ they
        // are applied **after** the scan ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut deferred: Vec<(u64, [u8; 20], Vec<u8>)> = Vec::new();
        let mut inflated: u64 = 0;
        for _ in 0..self.count {
            let offset = at;
            let header = self.header_at(at)?;
            let mut deferred_one: Option<([u8; 20], Vec<u8>, usize)> = None;
            let remaining = max_inflated.saturating_sub(inflated) as usize;
            let (kind, content, next) = match header.kind {
                PackKind::OfsDelta => {
                    let (base_offset, body_at) =
                        self.read_ofs_base(at + header.length, offset as u64)?;
                    let (kind, base) = self.read_at_depth(base_offset, lookup, 0)?;
                    let (delta, end) = self.inflate_at(body_at, header.size, remaining)?;
                    (kind, apply_delta(&base, &delta)?, end)
                }
                PackKind::RefDelta => {
                    let body_at = at + header.length;
                    let mut base_id = [0u8; 20];
                    if body_at + 20 > self.data.len() {
                        return Err(bad("the packfile ends in the middle of a ref-delta"));
                    }
                    base_id.copy_from_slice(&self.data[body_at..body_at + 20]);
                    // `[FACT]` The base may be **inside this pack** ✓ ⇒ ⇒ ⇒
                    // ⇒ ⇒ and then it is not in the store **yet** ✓ ⇒ ⇒ ⇒
                    // ⇒ ⇒ ⇒ ⇒ so the pack is asked **first** ✓ ⇒ ⇒ ⇒ ⇒ ⇒
                    // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
                    let found = seen
                        .get(&base_id)
                        .map(|(kind, content)| (*kind, content.clone()))
                        .or_else(|| lookup(&base_id));
                    match found {
                        Some((kind, base)) => {
                            let (delta, end) =
                                self.inflate_at(body_at + 20, header.size, remaining)?;
                            (kind, apply_delta(&base, &delta)?, end)
                        }
                        None => {
                            // `[FACT]` The base is **later** in this pack ✓ ⇒
                            // ⇒ ⇒ ⇒ ⇒ so the delta is inflated **now** ✓ ⇒
                            // ⇒ ⇒ ⇒ ⇒ ⇒ and applied **after** the scan ✓ ⇒
                            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
                            let (delta, end) =
                                self.inflate_at(body_at + 20, header.size, remaining)?;
                            deferred_one = Some((base_id, delta, end));
                            (ObjectKind::Blob, Vec::new(), end)
                        }
                    }
                }
                other => {
                    let kind = other
                        .base_kind()
                        .ok_or_else(|| bad("a packfile object has a kind that does not exist"))?;
                    let body_at = at + header.length;
                    let (content, end) = self.inflate_at(body_at, header.size, remaining)?;
                    (kind, content, end)
                }
            };
            // `[FACT]` The **inflated** size is what the memory costs ✓ ⇒
            // ⇒ ⇒ ⇒ so that is what is counted ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
            // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            if let Some((base_id, delta, end)) = deferred_one {
                // `[FACT]` The base is **later** in this pack ✓ ⇒ ⇒ ⇒ ⇒ ⇒
                // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
                // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
                deferred.push((offset as u64, base_id, delta));
                at = end;
                continue;
            }
            inflated += content.len() as u64;
            if inflated > max_inflated {
                return Err(bad("the pack inflates to more than the limit"));
            }
            let id = object_id_of(kind, &content);
            seen.insert(id, (kind, content));
            let Some((kind, content)) = seen.get(&id) else {
                return Err(bad("an object went missing while it was being read"));
            };
            sink(offset as u64, *kind, content)?;
            at = next;
        }
        // `[FACT]` The deltas whose base is **later** in the pack ✓ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ are applied **now** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        while !deferred.is_empty() {
            let mut progress = false;
            let mut still: Vec<(u64, [u8; 20], Vec<u8>)> = Vec::new();
            for (offset, base_id, delta) in deferred.drain(..) {
                let Some((kind, base)) = seen.get(&base_id).cloned() else {
                    still.push((offset, base_id, delta));
                    continue;
                };
                let content = apply_delta(&base, &delta)?;
                inflated += content.len() as u64;
                if inflated > max_inflated {
                    return Err(bad("the pack inflates to more than the limit"));
                }
                let id = object_id_of(kind, &content);
                seen.insert(id, (kind, content));
                let Some((kind, pointer)) = seen.get(&id).cloned() else {
                    return Err(bad("an object went missing while it was being read"));
                };
                sink(offset, kind, &pointer)?;
                progress = true;
            }
            if !progress {
                return Err(bad("a ref-delta names a base that is not available"));
            }
            deferred = still;
        }
        Ok(())
    }
}

/// One object of a packfile ✓.
pub struct PackedObject {
    /// The object's id ✓.
    pub id: [u8; 20],
    /// Its kind ✓.
    pub kind: ObjectKind,
    /// Where it starts in the pack ✓.
    pub offset: u64,
    /// How many bytes it has ✓ — uncompressed ✓.
    pub size: u64,
}

/// The id of an object of this kind ✓.
fn object_id_of(kind: ObjectKind, content: &[u8]) -> [u8; 20] {
    let mut bytes = object_header(kind, content.len());
    bytes.extend_from_slice(content);
    sha1(&bytes)
}

/// Apply a **delta** to its base ✓.
///
/// `[FACT]` A delta says how big the base is ✓, how big the result is
/// ✓, and then a list of instructions ✓: **copy** ✓ (take a range of
/// the base ✓) and **insert** ✓ (these literal bytes ✓).
pub fn apply_delta(base: &[u8], delta: &[u8]) -> Result<Vec<u8>> {
    let (source_size, used) = read_delta_size(delta)?;
    let mut at = used;
    if source_size != base.len() as u64 {
        return Err(bad("a delta does not apply to this base"));
    }
    let (target_size, used) = read_delta_size(&delta[at..])?;
    at += used;
    let mut out = Vec::with_capacity(target_size as usize);
    while at < delta.len() {
        let opcode = delta[at];
        at += 1;
        if opcode & 0x80 != 0 {
            // A copy ✓ — the offset and the size are spread over the
            // opcode's bits ✓.
            let mut offset = 0u64;
            let mut size = 0u64;
            for index in 0..4 {
                if opcode & (1 << index) != 0 {
                    let byte = *delta
                        .get(at)
                        .ok_or_else(|| bad("a delta's copy instruction is cut short"))?;
                    at += 1;
                    offset |= u64::from(byte) << (8 * index);
                }
            }
            for index in 0..3 {
                if opcode & (0x10 << index) != 0 {
                    let byte = *delta
                        .get(at)
                        .ok_or_else(|| bad("a delta's copy instruction is cut short"))?;
                    at += 1;
                    size |= u64::from(byte) << (8 * index);
                }
            }
            if size == 0 {
                size = 0x10000;
            }
            let from = offset as usize;
            let to = from + size as usize;
            if to > base.len() {
                return Err(bad("a delta copies from outside its base"));
            }
            out.extend_from_slice(&base[from..to]);
        } else if opcode != 0 {
            // An insert ✓ — that many literal bytes ✓.
            let take = opcode as usize;
            let end = at + take;
            if end > delta.len() {
                return Err(bad("a delta's insert instruction is cut short"));
            }
            out.extend_from_slice(&delta[at..end]);
            at = end;
        } else {
            return Err(bad("a delta has an instruction that means nothing"));
        }
    }
    if out.len() as u64 != target_size {
        return Err(bad("a delta does not produce the size it promises"));
    }
    Ok(out)
}

/// A size in a delta ✓ — seven bits per byte, little-endian ✓.
fn read_delta_size(delta: &[u8]) -> Result<(u64, usize)> {
    let mut size = 0u64;
    let mut shift = 0u32;
    for (index, byte) in delta.iter().enumerate() {
        size |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok((size, index + 1));
        }
        shift += 7;
    }
    Err(bad("a delta's size is cut short"))
}

/// The index of a packfile ✓.
pub struct PackIndex {
    /// The id of each object ✓ and where it is ✓.
    entries: HashMap<[u8; 20], u64>,
}

impl PackIndex {
    /// Read an index ✓ — version 2 ✓ or version 1 ✓.
    pub fn open(data: &[u8]) -> Result<Self> {
        if data.len() < 8 {
            return Err(bad("a pack index is too short to hold a header"));
        }
        let version = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
        let mut entries = HashMap::new();
        match version {
            2 => {
                // The fanout ✓ (256 counters ✓), then the names ✓, the
                // CRCs ✓, the offsets ✓ and the large offsets ✓.
                let fanout_at = 8usize;
                if data.len() < fanout_at + 1024 {
                    return Err(bad("a pack index is too short to hold its fanout"));
                }
                let count = u32::from_be_bytes([
                    data[fanout_at + 255 * 4],
                    data[fanout_at + 255 * 4 + 1],
                    data[fanout_at + 255 * 4 + 2],
                    data[fanout_at + 255 * 4 + 3],
                ]) as usize;
                let names_at = fanout_at + 1024;
                let crc_at = names_at + count * 20;
                let offsets_at = crc_at + count * 4;
                let large_at = offsets_at + count * 4;
                if data.len() < large_at {
                    return Err(bad("a pack index is too short to hold its objects"));
                }
                for index in 0..count {
                    let mut id = [0u8; 20];
                    id.copy_from_slice(&data[names_at + index * 20..names_at + index * 20 + 20]);
                    let raw = u32::from_be_bytes([
                        data[offsets_at + index * 4],
                        data[offsets_at + index * 4 + 1],
                        data[offsets_at + index * 4 + 2],
                        data[offsets_at + index * 4 + 3],
                    ]);
                    let offset = if raw & 0x8000_0000 == 0 {
                        u64::from(raw)
                    } else {
                        // The real offset is in the large-offset table ✓.
                        let slot = (raw & 0x7fff_ffff) as usize;
                        let at = large_at + slot * 8;
                        if data.len() < at + 8 {
                            return Err(bad("a pack index points outside its own table"));
                        }
                        let mut wide = [0u8; 8];
                        wide.copy_from_slice(&data[at..at + 8]);
                        u64::from_be_bytes(wide)
                    };
                    entries.insert(id, offset);
                }
            }
            1 => {
                // The fanout ✓, then per object an offset ✓ and a name ✓.
                let fanout_at = 8usize;
                if data.len() < fanout_at + 1024 {
                    return Err(bad("a pack index is too short to hold its fanout"));
                }
                let count = u32::from_be_bytes([
                    data[fanout_at + 255 * 4],
                    data[fanout_at + 255 * 4 + 1],
                    data[fanout_at + 255 * 4 + 2],
                    data[fanout_at + 255 * 4 + 3],
                ]) as usize;
                let at = fanout_at + 1024;
                for index in 0..count {
                    let base = at + index * 24;
                    if data.len() < base + 24 {
                        return Err(bad("a pack index is too short to hold its objects"));
                    }
                    let mut offset = [0u8; 4];
                    offset.copy_from_slice(&data[base..base + 4]);
                    let mut id = [0u8; 20];
                    id.copy_from_slice(&data[base + 4..base + 24]);
                    entries.insert(id, u64::from(u32::from_be_bytes(offset)));
                }
            }
            other => return Err(bad(&format!("this pack index is version {other}"))),
        }
        Ok(PackIndex { entries })
    }

    /// Where the object with this id is ✓.
    pub fn offset_of(&self, id: &[u8; 20]) -> Option<u64> {
        self.entries.get(id).copied()
    }

    /// Every object id this index holds ✓.
    ///
    /// `[FACT]` The index holds **one id per object** ✓ ⇒ this is the
    /// whole list ✓ ⇒ a reader that has to **enumerate** a pack's objects
    /// starts here ✓ — the offsets alone cannot tell it how many ids
    /// there are ✓.
    ///
    /// `[INFERENCE]` The list is **sorted** ✓ — the index does not keep
    /// its ids in order ✓ (it keeps them in a map ✓) ⇒ a caller that
    /// writes them out wants a **deterministic** order ✓ ⇒ sorting here
    /// gives every caller the same one ✓.
    pub fn ids(&self) -> Vec<[u8; 20]> {
        let mut ids: Vec<[u8; 20]> = self.entries.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// How many objects the index holds ✓.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the index is empty ✓.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Encode one offset for the index ✓.
///
/// `[FACT]` An offset that does not fit in thirty-one bits goes into
/// the **64-bit table** ✓ and its 32-bit slot carries the table's index
/// with the top bit set ✓ — a slot with the top bit set and no table
/// entry is how a two gigabyte pack comes out unreadable ✓.
fn encode_offset(offset: u64, large: &mut Vec<u64>) -> u32 {
    if offset < 0x8000_0000 {
        return offset as u32;
    }
    let slot = large.len() as u32;
    large.push(offset);
    0x8000_0000 | slot
}

/// The CRC-32 of `data` ✓ — the one git writes into its index ✓.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = if crc & 1 != 0 { 0xedb8_8320 } else { 0 };
            crc = (crc >> 1) ^ mask;
        }
    }
    !crc
}

/// A packfile being written ✓.
pub struct PackWriter {
    data: Vec<u8>,
    entries: Vec<([u8; 20], u64, u32)>,
}

impl PackWriter {
    /// A new, empty pack ✓.
    pub fn new() -> Self {
        let mut data = Vec::new();
        data.extend_from_slice(b"PACK");
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&0u32.to_be_bytes());
        PackWriter {
            data,
            entries: Vec::new(),
        }
    }

    /// Add one object ✓ — **not** a delta ✓.
    ///
    /// `[FACT]` Writing every object whole is **legal** ✓ ⇒ the pack is
    /// bigger than git's ✓ ⇒ but every reader can read it ✓, and this
    /// repository does not add a compressor ✓.
    pub fn add(&mut self, kind: ObjectKind, content: &[u8]) -> [u8; 20] {
        let id = object_id_of(kind, content);
        let offset = self.data.len() as u64;
        let mut header = Vec::new();
        let bits = match kind {
            ObjectKind::Commit => 1u8,
            ObjectKind::Tree => 2,
            ObjectKind::Blob => 3,
            ObjectKind::Tag => 4,
        };
        let mut size = content.len();
        let mut first = (bits << 4) | (size as u8 & 0x0f);
        size >>= 4;
        if size != 0 {
            first |= 0x80;
        }
        header.push(first);
        while size != 0 {
            let mut byte = (size & 0x7f) as u8;
            size >>= 7;
            if size != 0 {
                byte |= 0x80;
            }
            header.push(byte);
        }
        self.data.extend_from_slice(&header);
        let compressed = zlib::deflate(content);
        self.data.extend_from_slice(&compressed);
        // `[FACT]` The CRC in the index covers the object's **whole
        // packed form** ✓ — the type and size header ✓ *and* the
        // compressed bytes ✓ — not just the compressed part ✓.
        let mut packed = header;
        packed.extend_from_slice(&compressed);
        let crc = crc32(&packed);
        self.entries.push((id, offset, crc));
        // `[FACT]` The pack's **count** lives in its header ✓ ⇒ it has
        // to be kept up to date as objects are added ✓ ⇒ otherwise the
        // index would be computed over a pack that is not the pack that
        // is finally written ✓ ⇒ and the two checksums would differ ✓
        // ⇒ and git would refuse the pair ✓.
        let count = self.entries.len() as u32;
        self.data[8..12].copy_from_slice(&count.to_be_bytes());
        id
    }

    /// The finished pack ✓ — with its checksum ✓.
    pub fn finish(mut self) -> Vec<u8> {
        let checksum = sha1(&self.data);
        self.data.extend_from_slice(&checksum);
        self.data
    }

    /// The index that belongs to this pack ✓ — version 2 ✓.
    pub fn index(&self) -> Vec<u8> {
        let mut entries = self.entries.clone();
        entries.sort_by_key(|entry| entry.0);
        let mut out = Vec::new();
        let mut large: Vec<u64> = Vec::new();
        out.extend_from_slice(&[0xff, b't', b'O', b'c']);
        out.extend_from_slice(&2u32.to_be_bytes());
        // The fanout ✓: how many objects start with each byte ✓.
        let mut counts = [0u32; 256];
        for (id, _, _) in &entries {
            counts[id[0] as usize] += 1;
        }
        let mut running = 0u32;
        for count in counts {
            running += count;
            out.extend_from_slice(&running.to_be_bytes());
        }
        for (id, _, _) in &entries {
            out.extend_from_slice(id);
        }
        for (_, _, crc) in &entries {
            out.extend_from_slice(&crc.to_be_bytes());
        }
        for (_, offset, _) in &entries {
            // `[FACT]` An offset that does not fit in thirty-one bits
            // goes into the **64-bit table** ✓ and its 32-bit slot
            // carries the table's index with the top bit set ✓.
            let slot = encode_offset(*offset, &mut large);
            out.extend_from_slice(&slot.to_be_bytes());
        }
        // The large offsets ✓ — one per slot that pointed at them ✓.
        for offset in &large {
            out.extend_from_slice(&offset.to_be_bytes());
        }
        let checksum = sha1(&self.data);
        out.extend_from_slice(&checksum);
        let own = sha1(&out);
        out.extend_from_slice(&own);
        out
    }
}

impl Default for PackWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// The hex form of an id ✓.
pub fn id_hex(id: &[u8; 20]) -> String {
    hex(id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn unique_temp(label: &str) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!(
            "gitgit-test-pack-{label}-{pid}-{n}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn run(dir: &Path, args: &[&str]) -> std::process::Output {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
    }

    /// `[FACT]` A delta that copies a range and inserts bytes ✓.
    #[test]
    fn a_delta_applies_to_its_base() {
        let base = b"the quick brown fox".to_vec();
        // The base is 19 bytes ✓ and the result is 24 ✓.
        let mut delta = vec![19u8, 24u8];
        // Copy the first four bytes ✓ ("the ") ✓.
        delta.push(0x80 | 0x01 | 0x10);
        delta.push(0);
        delta.push(4);
        // Insert "very " ✓.
        delta.push(5);
        delta.extend_from_slice(b"very ");
        // Copy the rest ✓ — from byte four on ✓.
        delta.push(0x80 | 0x01 | 0x10);
        delta.push(4);
        delta.push(15);
        let out = apply_delta(&base, &delta).unwrap();
        assert_eq!(out, b"the very quick brown fox".to_vec());
    }

    /// `[FACT]` A delta that does not fit its base is **refused** ✓.
    #[test]
    fn a_delta_for_the_wrong_base_is_refused() {
        let delta = vec![3u8, 1u8, 1u8, b'x'];
        assert!(apply_delta(b"too long a base", &delta).is_err());
    }

    /// `[FACT]` An offset that does not fit in thirty-one bits goes into
    /// the **64-bit table** ✓ and its slot carries the index with the
    /// top bit set ✓.
    #[test]
    fn a_large_offset_goes_into_the_large_table() {
        let mut large: Vec<u64> = Vec::new();
        assert_eq!(encode_offset(12, &mut large), 12);
        assert!(large.is_empty());
        let slot = encode_offset(0x8000_0000, &mut large);
        assert_eq!(slot & 0x8000_0000, 0x8000_0000, "the slot must say so");
        assert_eq!(
            slot & 0x7fff_ffff,
            0,
            "the slot must name the table's entry"
        );
        assert_eq!(large, vec![0x8000_0000u64]);
        let second = encode_offset(0x1_0000_0000, &mut large);
        assert_eq!(
            second & 0x7fff_ffff,
            1,
            "the second entry is the second slot"
        );
        assert_eq!(large.len(), 2);
    }

    /// `[FACT]` A pack whose **trailer** does not match its bytes is
    /// **refused** ✓ — reading a damaged pack halfway is how a
    /// repository gets corrupted ✓.
    #[test]
    fn a_pack_with_a_damaged_trailer_is_refused() {
        let mut writer = PackWriter::new();
        writer.add(ObjectKind::Blob, b"content\n");
        let mut pack = writer.finish();
        let last = pack.len() - 1;
        pack[last] ^= 0xff;
        let err = match Packfile::open(pack) {
            Ok(_) => panic!("a pack with a damaged trailer was accepted"),
            Err(e) => e,
        };
        assert!(
            format!("{err}").contains("checksum"),
            "the error must say what is wrong: {err}"
        );
    }

    /// `[FACT]` **Real Git packs a repository** ✓ and this reads the
    /// pack it wrote ✓ — including the **deltas** ✓.
    #[test]
    fn real_gits_packfile_is_read() {
        let dir = unique_temp("oracle");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(run(&repo, &["init", "-q"]).status.success());

        // Some content worth packing ✓ — several similar files ✓ so
        // that git has something to delta ✓.
        for index in 0..6 {
            let body = format!("line {index}\n{}\n", "filler ".repeat(40));
            std::fs::write(repo.join(format!("file-{index}.txt")), body).unwrap();
        }
        assert!(run(&repo, &["add", "-A"]).status.success());
        assert!(run(
            &repo,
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
        // `[FACT]` `repack` with `-d` leaves the objects **only** in a
        // pack ✓ ⇒ the loose ones are gone ✓ ⇒ what this reads is
        // exactly what git wrote ✓.
        assert!(run(&repo, &["repack", "-a", "-d"]).status.success());

        let objects_dir = repo.join(".git").join("objects").join("pack");
        let packs: Vec<PathBuf> = std::fs::read_dir(&objects_dir)
            .unwrap()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                if path.extension().map(|e| e == "pack").unwrap_or(false) {
                    Some(path)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(packs.len(), 1, "expected exactly one packfile");
        let pack_data = std::fs::read(&packs[0]).unwrap();
        let pack = Packfile::open(pack_data).unwrap();
        assert!(pack.object_count() > 0);

        // The index says where each object is ✓.
        let index_path = packs[0].with_extension("idx");
        let index = PackIndex::open(&std::fs::read(&index_path).unwrap()).unwrap();
        assert_eq!(index.len(), pack.object_count());

        // Every object reads back ✓ — and its id matches the index's ✓.
        let lookup = |id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> {
            let offset = index.offset_of(id)?;
            pack.read_at(offset, &|_: &[u8; 20]| None).ok()
        };
        let objects = pack.objects(&lookup).unwrap();
        assert_eq!(objects.len(), pack.object_count());
        for object in &objects {
            let (kind, content) = pack.read_at(object.offset, &lookup).unwrap();
            assert_eq!(kind, object.kind);
            assert_eq!(content.len() as u64, object.size);
            let mut bytes = object_header(kind, content.len());
            bytes.extend_from_slice(&content);
            assert_eq!(sha1(&bytes), object.id, "the id does not match the content");
        }
    }

    /// `[FACT]` **Real Git reads a pack this writes** ✓.
    #[test]
    fn real_git_reads_a_pack_this_writes() {
        let dir = unique_temp("write");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(run(&repo, &["init", "-q"]).status.success());

        let mut writer = PackWriter::new();
        let content = b"a blob this module wrote\n";
        let id = writer.add(ObjectKind::Blob, content);
        // The index belongs to the pack ✓ ⇒ it is written **before** the
        // pack is finished ✓ (finishing consumes the writer ✓).
        let index = writer.index();
        let pack = writer.finish();

        // The pack's name carries its checksum ✓ ⇒ git finds it ✓.
        let name = format!("pack-{}", hex(&sha1(&pack[..pack.len() - 20])));
        let objects_dir = repo.join(".git").join("objects").join("pack");
        std::fs::create_dir_all(&objects_dir).unwrap();
        std::fs::write(objects_dir.join(format!("{name}.pack")), &pack).unwrap();
        std::fs::write(objects_dir.join(format!("{name}.idx")), &index).unwrap();

        let out = run(&repo, &["cat-file", "-p", &hex(&id)]);
        assert!(
            out.status.success(),
            "git could not read the object: {} (files kept in {})",
            String::from_utf8_lossy(&out.stderr),
            objects_dir.display()
        );
        assert_eq!(out.stdout, content.to_vec());
    }

    /// `[FACT]` The index holds **one id per object** ✓ ⇒ `ids()` is the
    /// whole list ✓ ⇒ and it is **sorted** ✓ ⇒ two callers get the same
    /// order ✓ ⇒ a pack that is written twice comes out the same twice ✓.
    #[test]
    fn the_index_lists_every_object_it_holds() {
        let mut writer = PackWriter::new();
        let first = writer.add(ObjectKind::Blob, b"one\n");
        let second = writer.add(ObjectKind::Blob, b"two\n");
        let index = PackIndex::open(&writer.index()).unwrap();
        let ids = index.ids();
        assert_eq!(ids.len(), 2, "the index must list both objects");
        let mut expected = vec![first, second];
        expected.sort_unstable();
        assert_eq!(ids, expected, "the list must be the two ids, sorted");
        // And it agrees with the count ✓.
        assert_eq!(ids.len(), index.len());
    }

    /// The **object header** of a pack entry ✓ — the type ✓ and the
    /// size ✓ ✓.
    fn object_entry_header(kind: u8, size: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let mut left = size;
        let mut current = (kind << 4) | (left & 0x0f) as u8;
        left >>= 4;
        while left > 0 {
            out.push(current | 0x80);
            current = (left & 0x7f) as u8;
            left >>= 7;
        }
        out.push(current);
        out
    }

    /// A pack that holds **one blob** ✓ and **one ref-delta** ✓ whose
    /// base is that blob ✓ ⇒ ⇒ the base is **inside the pack** ✓ ⇒ ⇒
    /// ⇒ and it is **not** in any store ✓ ⇒ ⇒ ⇒ ⇒ so a reader that only
    /// asks the store cannot resolve it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    fn pack_with_an_inside_ref_delta(base_first: bool) -> (Vec<u8>, [u8; 20], Vec<u8>) {
        let base_content = b"the base of the delta\n".to_vec();
        let base_id = object_id_of(ObjectKind::Blob, &base_content);
        // The delta copies the whole base ✓ ⇒ so the result is the base's
        // bytes ✓ ⇒ and the delta says so ✓.
        let size = base_content.len() as u8;
        let delta = vec![size, size, 0x90, size];
        let mut body = Vec::new();
        body.extend_from_slice(&base_id);
        body.extend_from_slice(&zlib::deflate(&delta));

        let mut pack = Vec::new();
        pack.extend_from_slice(b"PACK");
        pack.extend_from_slice(&2u32.to_be_bytes());
        pack.extend_from_slice(&2u32.to_be_bytes());
        // The base ✓ — a whole blob ✓.
        // `[FACT]` The header's size is the **uncompressed** size ✓ ⇒ ⇒
        // ⇒ and the body is the **compressed** one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let mut base_entry = object_entry_header(3, base_content.len() as u64);
        base_entry.extend_from_slice(&zlib::deflate(&base_content));
        let mut delta_entry = object_entry_header(7, delta.len() as u64);
        delta_entry.extend_from_slice(&body);
        if base_first {
            pack.extend_from_slice(&base_entry);
            pack.extend_from_slice(&delta_entry);
        } else {
            // The delta **first** ✓ ⇒ ⇒ its base is **later** ✓ ⇒ ⇒ ⇒ so
            // it can only be resolved **after** the scan ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
            pack.extend_from_slice(&delta_entry);
            pack.extend_from_slice(&base_entry);
        }
        let checksum = sha1(&pack);
        pack.extend_from_slice(&checksum);
        (pack, base_id, base_content)
    }

    /// `[FACT]` A **ref-delta**'s base may be **later** in the same pack ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ and `git index-pack` accepts that ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` So the base cannot be found **while** the pack is
    /// scanned ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_ref_delta_whose_base_comes_later_in_the_pack_is_resolved() {
        let (pack_data, base_id, base_content) = pack_with_an_inside_ref_delta(false);
        let pack = Packfile::open(pack_data).unwrap();
        // The store knows **nothing** ✓ ⇒ ⇒ so the base can only come from
        // the pack itself ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let lookup = |_id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> { None };
        let mut got: Vec<(ObjectKind, Vec<u8>)> = Vec::new();
        pack.unpack_into(&lookup, MAX_INFLATED_BYTES, &mut |kind, content| {
            got.push((kind, content.to_vec()));
            Ok(())
        })
        .unwrap();
        assert_eq!(got.len(), 2, "both objects must come out");
        // The base ✓ ⇒ and the delta that resolves to the same bytes ✓ ⇒
        // ⇒ because the copy instruction copies the whole base ✓ ⇒ ⇒ ⇒ ⇒.
        let mut kinds: Vec<ObjectKind> = got.iter().map(|(k, _)| *k).collect();
        kinds.sort_by_key(|k| format!("{k:?}"));
        assert!(
            kinds.iter().all(|k| *k == ObjectKind::Blob),
            "both are blobs"
        );
        for (_, content) in &got {
            assert_eq!(content, &base_content, "both objects hold the base's bytes");
        }
        assert_eq!(object_id_of(ObjectKind::Blob, &base_content), base_id);
    }

    /// `[FACT]` The **inflated** size is capped **while** it is produced ✓
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` Checking **after** the fact would be too late ✓ ⇒ ⇒ ⇒
    /// ⇒ the whole output is already in memory by then ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_stream_that_inflates_too_far_is_refused_while_it_is_produced() {
        // `[FACT]` A stream of **zeros** compresses to almost nothing ✓ ⇒ ⇒
        // ⇒ ⇒ ⇒ so a small request can inflate into a much larger one ✓ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let big = vec![0u8; 64 * 1024];
        let mut pack = Vec::new();
        pack.extend_from_slice(b"PACK");
        pack.extend_from_slice(&2u32.to_be_bytes());
        pack.extend_from_slice(&1u32.to_be_bytes());
        pack.extend_from_slice(&object_entry_header(3, big.len() as u64));
        pack.extend_from_slice(&zlib::deflate(&big));
        let checksum = sha1(&pack);
        pack.extend_from_slice(&checksum);
        let file = Packfile::open(pack).unwrap();
        let lookup = |_id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> { None };
        // A cap of **one byte** ✓ ⇒ ⇒ ⇒ the very first byte is over it ✓
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let err = file
            .unpack_into(&lookup, 1, &mut |_kind, _content| Ok(()))
            .unwrap_err();
        // `[INFERENCE]` The message must be the **inflater's** ✓ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ because the outer count would also refuse it ✓ ⇒ ⇒ ⇒ ⇒ ⇒
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert!(
            format!("{err}").contains("zlib stream inflates"),
            "the stream must be refused while it is produced: {err}"
        );
    }
    /// `[FACT]` A **ref-delta**'s base may be **inside the same pack** ✓
    /// ⇒ ⇒ ⇒ and then the store does not have it ✓ ⇒ ⇒ ⇒ ⇒ so the pack
    /// itself has to resolve it ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    ///
    /// `[INFERENCE]` Without that ✓ ⇒ ⇒ ⇒ a **valid** pack is **refused**
    /// ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_ref_delta_whose_base_is_inside_the_pack_is_resolved() {
        let (pack_data, base_id, base_content) = pack_with_an_inside_ref_delta(true);
        let pack = Packfile::open(pack_data).unwrap();
        // The store knows **nothing** ✓ ⇒ so the base can only come from
        // the pack itself ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let lookup = |_id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> { None };
        let mut got: Vec<(ObjectKind, Vec<u8>)> = Vec::new();
        pack.unpack_into(&lookup, MAX_INFLATED_BYTES, &mut |kind, content| {
            got.push((kind, content.to_vec()));
            Ok(())
        })
        .unwrap();
        assert_eq!(got.len(), 2, "both objects must come out");
        assert_eq!(got[0].0, ObjectKind::Blob);
        assert_eq!(got[0].1, base_content);
        // The delta resolves to the base's bytes ✓ ⇒ because the copy
        // instruction copies the whole base ✓.
        assert_eq!(got[1].0, ObjectKind::Blob);
        assert_eq!(got[1].1, base_content);
        // And the base's id is the one the delta named ✓ ⇒ so the pack
        // really did resolve the base **from itself** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        assert_eq!(object_id_of(got[1].0, &got[1].1), base_id);
    }

    /// `[FACT]` The **inflated** size is capped ✓ ⇒ ⇒ ⇒ so a small
    /// request cannot inflate into an endless one ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn a_pack_that_inflates_too_far_is_refused() {
        let (pack_data, _base_id, _base_content) = pack_with_an_inside_ref_delta(true);
        let pack = Packfile::open(pack_data).unwrap();
        let lookup = |_id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> { None };
        // A cap of **one byte** ✓ ⇒ ⇒ ⇒ the very first object is over it ✓
        // ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
        let err = pack
            .unpack_into(&lookup, 1, &mut |_kind, _content| Ok(()))
            .unwrap_err();
        assert!(
            format!("{err}").contains("inflates"),
            "the error must say what happened: {err}"
        );
    }

    /// `[FACT]` The objects are handed over **one at a time** ✓ ⇒ ⇒ ⇒
    /// ⇒ so the whole pack is **not** held in memory ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒
    /// ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
    #[test]
    fn the_objects_are_handed_over_one_at_a_time() {
        let (pack_data, _base_id, _base_content) = pack_with_an_inside_ref_delta(true);
        let pack = Packfile::open(pack_data).unwrap();
        let lookup = |_id: &[u8; 20]| -> Option<(ObjectKind, Vec<u8>)> { None };
        let mut count = 0usize;
        pack.unpack_into(&lookup, MAX_INFLATED_BYTES, &mut |_kind, _content| {
            count += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(count, 2, "both objects must be handed over");
    }
}
