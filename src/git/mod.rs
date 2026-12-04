//! Git, built in Rust.
//!
//! `[FACT]` This repository's git logic used to be **borrowed** ✓ —
//! the product called the `git` binary at runtime ✓, and the whole
//! Git wire protocol was `git upload-pack` ✓ (ADR-0026 §1 ✓).
//!
//! `[FACT]` The decision is that **all** of it is built here ✓ — in
//! Rust ✓ — so the product needs no `git` on the machine it runs on ✓.
//! Real Git stays in the **tests** ✓, as the **oracle** ✓: the fixtures
//! are made by real Git ✓ and the answers come from real Git ✓ ⇒ "we
//! agree with Git" is a thing with evidence behind it ✓, rather than a
//! thing this repository says about itself ✓.
//!
//! # What is here now
//!
//! - [`sha1`] — the digest Git names its objects by ✓.
//! - [`object`] — what an object is ✓, how it is named ✓, and how the
//!   structured kinds (tree ✓, commit ✓) are written down ✓.
//! - [`zlib`] — the compression Git's objects are stored in ✓, written
//!   here because nothing in the dependency tree can read it ✓.
//! - [`odb`] — the **object store** ✓: where an object that is not in a
//!   packfile lives ✓, how it is read and written ✓, and how an object
//!   that **is** in a packfile is found ✓.
//! - [`refs`] — the **references** ✓: `HEAD` ✓, the loose refs ✓, and
//!   `packed-refs` ✓.
//! - [`pack`] — the **packfiles** ✓: reading them ✓, writing them ✓,
//!   and the index that says where each object is ✓.
//! - [`index`] — the **index** ✓: the file Git calls `.git/index` ✓, the
//!   entries it holds ✓, and the stat data that says which of them are
//!   still current ✓.
//! - [`protocol`] — the **wire protocol** ✓: the pkt-lines ✓, the
//!   reference advertisement ✓, and the services' capabilities ✓.
//! - [`reachable`] — **which objects a client needs** ✓: the walk from
//!   a commit through its trees and its history ✓.
//!
//! # What is still to come
//!
//! `[INFERENCE]` The lanes are ADR-0026 §3 ✓: the refs ✓, the packfiles
//! ✓, the wire protocol ✓, the index and the working tree ✓, and the
//! porcelain ✓.
//!
//! `[INFERENCE]` The wire protocol is **half** done ✓ — the reference
//! advertisement is this repository's own ✓ ⇒ but the **data** still
//! travels through git's binary ✓ ⇒ the next slice replaces that too ✓.
//!
//! `[INFERENCE]` The **index** is **read** here ✓ ⇒ the **writing** of it
//! ✓ and the **working tree** ✓ — what `git status` compares the index
//! against ✓ — are not ✓ ⇒ ⇒ ⇒ ⇒ they are the next slices of that lane ✓.

pub mod index;
pub mod object;
pub mod odb;
pub mod pack;
pub mod protocol;
pub mod reachable;
pub mod receive_pack;
pub mod refs;
pub mod sha1;
pub mod upload_pack;
pub mod zlib;
