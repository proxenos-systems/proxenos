// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/7.3 (P7-19): every phase-6 lifecycle pin of `ask_tests.rs` again
//! with TWO enrolled factors — Touch ID's and a YubiKey's, each kind served by
//! its own copy of the fake helper reading the same control files — under
//! the `Dark` selection, production's until gortyn/7.5 flipped `SELECTION`
//! and its rollback since: the first file by name, Touch ID's, is the one
//! candidate and answers; a pre-`ready` fault a table arms ends the ask with
//! no fallback, exactly as with one factor. The `Live` selection's lifecycle
//! runs in `ask_token_first_tests.rs`; the tables that fix their own enrolled
//! set run once, in the one-factor build.

use super::*;

macro_rules! one_factor_only {
    ($($item:item)*) => {};
}

const RIG_FACTORS: usize = 2;
/// The rollback selection: `Dark`'s whole ask lifecycle stays pinned while
/// production runs `Live`.
const RIG_SELECTION: Selection = Selection::Dark;

#[allow(
    clippy::duplicate_mod,
    reason = "the second build of the same tables is the point (P7-19)"
)]
#[path = "ask_tests.rs"]
mod tests;
