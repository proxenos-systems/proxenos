// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fuzz target `verify_basic_voucher` (release-readiness T8.4): `verify_checks::check` —
//! the shared input drives BOTH verifiers, and this target's seeds start it
//! from `verify_basic_voucher`'s own valid vouchers (ADR 0028 binding rules 13 and 14: a
//! BASIC voucher never passes `verify_voucher`, a PREMIUM one never passes
//! `verify_basic_voucher`).
//!
//! Seeds: `fuzz/corpus/verify_basic_voucher/` — byte 0, then the committed voucher of this
//! target's tier.

#![no_main]

mod verify_checks;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    verify_checks::check(data);
});
