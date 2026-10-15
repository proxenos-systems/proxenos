// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The PIV commands a YubiKey approval factor sends, and the PC/SC transport
//! they travel on (gortyn/phase-7). Split out of the Linux helper
//! `proxenos-factor` (7.2a) in 7.2b, so the Mac helper's FFI
//! (`macos/proxenos-factor-ffi`) reads the card with the same builders, the
//! same bounded parsers, the same serial pinning and the same verdicts:
//! [`apdu`] is pure functions over bytes, [`card`] the transport seams and
//! their PC/SC implementer (Linux and macOS), [`readiness`] a sign's checks
//! before `ready`, [`cross_check`] `enroll`'s reads of the token, and `rig`
//! (feature `rig`) the replay of the exchanges 7.0 recorded.

// No `unsafe`: the FFI is `pcsc-sys`'s (CLAUDE.md's list of the crates
// allowed it does not name this one).
#![forbid(unsafe_code)]

pub mod apdu;
pub mod card;
pub mod cross_check;
pub mod readiness;
#[cfg(any(test, feature = "rig"))]
pub mod rig;
