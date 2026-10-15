// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Kind.swift — the helper's failure kinds: proxd's closed `factor_failure` set
// (proxenos_grants::approval::FactorFailure) as this helper reports it — every
// kind but `signature_invalid`, which only proxd may author, and
// `pin_required`, which only the Linux helper reports. Its own file so the
// classifier's test executable (tests/main.swift) compiles without main.swift.

enum Kind: String, Error {
    case sessionLocked = "session_locked"
    case biometryUnavailable = "biometry_unavailable"
    case biometryNotEnrolled = "biometry_not_enrolled"
    case biometryLockedOut = "biometry_locked_out"
    case keyInvalidated = "key_invalidated"
    case notMatched = "not_matched"
    case helperUnavailable = "helper_unavailable"
    case tokenAbsent = "token_absent"
    case pinBlocked = "pin_blocked"
    // The raw reads' (7.2b): the Linux helper's strings for the same states.
    case tokenBusy = "token_busy"
    case smartcardUnavailable = "smartcard_unavailable"
    case pinWrong = "pin_wrong"
}
