// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/7.3 (P7-19): every phase-6 lifecycle pin of `ask_tests.rs` again
//! with TWO enrolled factors — Touch ID's and a YubiKey's, each kind served by
//! its own copy of the fake helper reading the same control files. Native
//! first, so Touch ID's helper answers; a pre-`ready` fault a table arms
//! reaches every candidate, so "every candidate failed before `ready`" is
//! still one ask's exit (one streak advance, nothing spent). The tables that
//! fix their own enrolled set run once, in the one-factor build.

use super::*;

macro_rules! one_factor_only {
    ($($item:item)*) => {};
}

const RIG_FACTORS: usize = 2;

#[allow(
    clippy::duplicate_mod,
    reason = "the second build of the same tables is the point (P7-19)"
)]
#[path = "ask_tests.rs"]
mod tests;
