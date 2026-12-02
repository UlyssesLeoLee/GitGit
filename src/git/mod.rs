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
//! - [`odb`] — the **loose** object store ✓: where an object that is
//!   not in a packfile lives ✓, and how it is read and written ✓.
//! - [`refs`] — the **references** ✓: `HEAD` ✓, the loose refs ✓, and
//!   `packed-refs` ✓.
//!
//! # What is still to come
//!
//! `[INFERENCE]` The lanes are ADR-0026 §3 ✓: the refs ✓, the packfiles
//! ✓, the wire protocol ✓, the index and the working tree ✓, and the
//! porcelain ✓.
//!
//! `[INFERENCE]` Until the packfiles exist ✓, an object that is not
//! loose is **not found** ✓ rather than found wrong ✓.

pub mod object;
pub mod odb;
pub mod pack;
pub mod protocol;
pub mod refs;
pub mod sha1;
pub mod zlib;
