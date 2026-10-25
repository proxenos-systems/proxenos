// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/7.3 (P7-19): every phase-6 lifecycle pin of `ask_tests.rs` a third
//! time — the two factors of `ask_two_factor_tests.rs` with
//! `prefer_factor = "yubikey_piv"`, so the YubiKey's helper is the one that
//! answers `ready`: the spend, the sheet, the verify against the token's key,
//! the decline, the timeout and the withdrawal all run on the token's factor
//! (the two-factor build alone would only ever see Touch ID answer). The
//! tables that fix their own enrolled set run once, in the one-factor build.

use super::*;

macro_rules! one_factor_only {
    ($($item:item)*) => {};
}

const RIG_FACTORS: usize = 2;
const RIG_PREFER: Option<FactorKind> = Some(FactorKind::YubikeyPiv);
const RIG_SELECTION: Selection = Selection::Live;

#[allow(
    clippy::duplicate_mod,
    reason = "a third build of the same tables is the point (P7-19)"
)]
#[path = "ask_tests.rs"]
mod tests;
