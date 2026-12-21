// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Formal model of the Proxenos capability attenuation lattice.
//!
//! This crate treats the attenuation lattice from `proxenos-capabilities`
//! as a symbolic object and answers *reachability* questions over the
//! attenuation DAG with the [Z3](https://github.com/Z3Prover/z3) SMT
//! solver. It reads; it persists nothing; it changes no shipped code path.
//!
//! # What it is for
//!
//! Two complementary jobs:
//!
//! 1. **Differential checking** ([`lattice_smt`], [`grant_lattice_smt`]).
//!    Each lattice predicate — and each grant launch-class order from
//!    `proxenos-grants` (ADR 0029 decision 7) — is transliterated into an
//!    SMT formula. The differential test in `tests/lattice_differential.rs`
//!    then asserts that the hand-written `match` and the SMT encoding here
//!    *agree* on every generated input. The SMT encoding is thus a second,
//!    independent implementation of the order: a bug in the `match` and a
//!    bug in the encoding cannot share a blind spot. Same spirit as the
//!    `compile_fail` doctests pinning `CapabilityCheckPass` / `Secret`.
//!    The grant module additionally proves per-class closure theorems
//!    (reflexivity + transitivity) with vacuity-guarded `Unsat` assertions.
//!
//! 2. **Bounded reachability** ([`chain`]). Unlike a ground "is this child
//!    ≤ this parent?" check, the chain builder leaves the *attenuation
//!    choices at each delegation step free*, so `check-sat` is a genuine
//!    search over the reachable authority space. `Unsat` is a theorem ("no
//!    chain of depth ≤ k reaches the bad target"); `Sat` hands back a
//!    witness chain.
//!
//! # Solver-result discipline
//!
//! For a *safety* query, [`chain::Reachability::Reachable`] is the unsafe
//! verdict and [`chain::Reachability::Unreachable`] is the theorem. Z3's
//! string theory can return `Unknown` on hard instances; this crate maps
//! `Unknown` to `Reachable` (potentially reachable). **Never read `Unknown`
//! as "safe."**
//!
//! # The `smt` feature
//!
//! Every module sits behind the `smt` feature, off by default: without it
//! this crate is empty and needs no Z3. With it, it links the **system** Z3
//! (`libz3`): `brew install z3` (macOS) / `apt install libz3-dev`
//! (Debian/Ubuntu) / `dnf install z3-devel` (Fedora). See `README.md`.

#![deny(missing_docs)]
// The links above name modules that exist only under `smt`; the gate and CI
// build the docs with it, where every link is checked.
#![cfg_attr(not(feature = "smt"), allow(rustdoc::broken_intra_doc_links))]

#[cfg(feature = "smt")]
pub mod chain;
#[cfg(feature = "smt")]
pub mod grant_lattice_smt;
#[cfg(feature = "smt")]
pub mod lattice_smt;

#[cfg(feature = "smt")]
pub use chain::{ExfilQuery, HostScope, Reachability, check_exfil_recombination};
