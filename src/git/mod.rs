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
//!
//! # What is still to come
//!
//! `[INFERENCE]` The lanes are ADR-0026 §3 ✓: the object layer (this
//! module and the loose store ✓), the refs ✓, the packfiles ✓, the
//! wire protocol ✓, the index and the working tree ✓, and the
//! porcelain ✓.

pub mod object;
pub mod sha1;
