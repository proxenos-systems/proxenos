// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// tests/SessionTests.swift — Session.swift's rows (the gortyn/phase-7 code
// security review, S6): which session dictionaries readiness admits. The
// values are NSNumber where the system hands CFBoolean.

import Foundation

/// (name, nil when it passed or why it failed)
func sessionRows() -> [(String, String?)] {
    let yes = NSNumber(value: true)
    let no = NSNumber(value: false)
    let table: [(String, [String: Any]?, Bool)] = [
        ("no session dictionary (no GUI session)", nil, false),
        ("on the console, the lock flag absent", [sessionOnConsoleKey: yes], true),
        ("on the console, unlocked", [sessionOnConsoleKey: yes, sessionScreenLockedKey: no], true),
        ("on the console, Swift Bools", [sessionOnConsoleKey: true, sessionScreenLockedKey: false], true),
        ("on the console, locked", [sessionOnConsoleKey: yes, sessionScreenLockedKey: yes], false),
        // S6's measured shape: switched away, no lock flag.
        ("switched away (not on the console, the lock flag absent)", [sessionOnConsoleKey: no], false),
        ("not on the console, unlocked", [sessionOnConsoleKey: no, sessionScreenLockedKey: no], false),
        ("not on the console, locked", [sessionOnConsoleKey: no, sessionScreenLockedKey: yes], false),
        ("no on-console key, the lock flag absent", [:], false),
        ("no on-console key, unlocked", [sessionScreenLockedKey: no], false),
        ("the on-console key not a boolean", [sessionOnConsoleKey: "true"], false),
    ]
    return table.map { name, session, want in
        let got = sessionAdmits(session)
        return ("session: \(name) → \(want ? "admitted" : "session_locked")",
                got == want ? nil : "got \(got ? "admitted" : "refused")")
    }
}
