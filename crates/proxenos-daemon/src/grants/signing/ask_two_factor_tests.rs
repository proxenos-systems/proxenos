// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/7.3 (P7-19): every phase-6 lifecycle pin of `ask_tests.rs` again
//! with TWO enrolled factors — Touch ID's and a YubiKey's, each kind served by
//! its own copy of the fake helper reading the same control files — under
//! the production selection, `SELECTION`: Touch ID's factor is tried first
//! (native first, or first by file name) and answers; a pre-`ready` fault a
//! table arms ends the ask as with one factor (where the selection falls back,
//! the YubiKey's copy reads the same control files and faults the same way).
//! The token-first order runs in `ask_token_first_tests.rs`; the tables that
//! fix their own enrolled set run once, in the one-factor build.

use super::*;

macro_rules! one_factor_only {
    ($($item:item)*) => {};
}

const RIG_FACTORS: usize = 2;
/// Production's selection: a rollback re-points this build with it.
const RIG_SELECTION: Selection = SELECTION;

#[allow(
    clippy::duplicate_mod,
    reason = "the second build of the same tables is the point (P7-19)"
)]
#[path = "ask_tests.rs"]
mod tests;
