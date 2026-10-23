// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Session.swift — whether this GUI session can show the person a sheet or a
// PIN dialog right now: readiness's first check in both modes, before `ready`
// (main.swift's `requireUnlockedSession`). Pure over the session dictionary
// (`CGSessionCopyCurrentDictionary()`), so its rows run in the helper's test
// executable (tests/SessionTests.swift).

/// `kCGSessionOnConsoleKey` (CGSession.h; a CFSTR macro, which Swift does not
/// import): whether this session owns the console. Public.
let sessionOnConsoleKey = "kCGSSessionOnConsoleKey"
/// Whether the screen is locked. Undocumented; measured at gortyn/6.0 G3.
let sessionScreenLockedKey = "CGSSessionScreenIsLocked"

/// `true` only for a session that is on the console and not locked.
///
/// - No dictionary: no GUI session, which shows nothing.
/// - Locked: every other check passes and the sign then fails at once with no
///   sheet (6.0 G3).
/// - Not on the console: a fast-user-switched-away session keeps its
///   dictionary, with no lock flag, so the lock flag alone admitted it and
///   the ask was spent on a sheet or dialog no one could see (the gortyn/
///   phase-7 security review, S6: measured 2026-10-16 on mac-dev,
///   `kCGSSessionOnConsoleKey` false and `CGSSessionScreenIsLocked` absent
///   in every sample while switched away). A dictionary without the key is
///   refused too.
func sessionAdmits(_ session: [String: Any]?) -> Bool {
    guard let session else { return false }
    if (session[sessionScreenLockedKey] as? Bool) == true { return false }
    return (session[sessionOnConsoleKey] as? Bool) == true
}
