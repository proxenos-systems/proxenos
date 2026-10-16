// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// tests/main.swift — classifyToken's rows (gortyn/7.2b; the operator's D5
// option 3, 2026-10-14, answering the delta /review's D5): every mapping
// unwrapped and wrapped in an OSStatus, the 12 s floor, −3 without 6982, an
// OSStatus with nothing inside, and the depth cap; then a −5's name from the
// retries read after the call (pinFailure(retries:)); then the other pure
// files' rows (tests/*Tests.swift). Built with those files alone
// (scripts/test-approval-helper-macos.sh), so no token, dialog or main.swift
// is involved. One line per row; any FAIL exits 1.

import Foundation
import LocalAuthentication
import Security

// A re-run of this executable as a stand-in process (ParentWatchTests.swift)
// plays its part and exits here.
parentWatchRole()

func ctk(_ code: Int, _ text: String) -> NSError {
    NSError(domain: "CryptoTokenKit", code: code, userInfo: [NSLocalizedDescriptionKey: text])
}

func la(_ code: LAError.Code) -> NSError {
    NSError(domain: LAErrorDomain, code: code.rawValue)
}

/// An OSStatus error, wrapping `inner` when given. `errSecAuthFailed` names
/// none of the classifier's own codes, so it is walked through.
func status(_ code: OSStatus = errSecAuthFailed, wrapping inner: NSError? = nil) -> NSError {
    NSError(
        domain: NSOSStatusErrorDomain, code: Int(code),
        userInfo: inner.map { [NSUnderlyingErrorKey: $0] } ?? [:])
}

/// `inner` under `depth` OSStatus wrappers.
func wrapped(_ inner: NSError, depth: Int) -> NSError {
    (0..<depth).reduce(inner) { e, _ in status(wrapping: e) }
}

let expired = "SmartCard returned error 6982"
let late: Duration = .milliseconds(21_060)  // G9 b's expiry, into the call

// (name, error, elapsed since the call began, the outcome)
let mappings: [(String, NSError, Duration, TokenOutcome)] = [
    ("Cancel at the PIN dialog (LA −2)", la(.userCancel), late, .declined),
    ("another LocalAuthentication code (LA −1)", la(.authenticationFailed), late,
     .failed(.helperUnavailable)),
    ("errSecUserCanceled", status(errSecUserCanceled), late, .declined),
    ("errSecInteractionNotAllowed: locked after readiness",
     status(errSecInteractionNotAllowed), late, .failed(.sessionLocked)),
    ("CTK −5: PIN verification failed", ctk(-5, "PIN verification failed, PIN blocked"), late,
     .pinFailed),
    ("CTK −3 with 6982, past the floor", ctk(-3, expired), late, .touchExpired),
    ("CTK −3 with 6982, at the floor", ctk(-3, expired), .seconds(12), .touchExpired),
    ("CTK −3 with 6982, under the floor", ctk(-3, expired), .milliseconds(11_999),
     .failed(.helperUnavailable)),
    ("CTK −3 without 6982", ctk(-3, "SmartCard returned error 6a80"), late,
     .failed(.helperUnavailable)),
    ("another CTK code", ctk(-1, "Unknown error"), late, .failed(.helperUnavailable)),
    ("an unknown domain with nothing inside", NSError(domain: "Elsewhere", code: 1), late,
     .failed(.helperUnavailable)),
]

var rows: [(String, NSError, Duration, TokenOutcome)] = []
for (name, error, elapsed, want) in mappings {
    rows.append((name, error, elapsed, want))
    rows.append(("\(name), wrapped in an OSStatus", status(wrapping: error), elapsed, want))
}
rows += [
    ("an OSStatus with nothing inside", status(), late, .failed(.helperUnavailable)),
    // The walk examines six errors: the cause under five wrappers is read,
    // under six it is not.
    ("the cause under five wrappers", wrapped(la(.userCancel), depth: 5), late, .declined),
    ("the cause under six wrappers (the depth cap)", wrapped(la(.userCancel), depth: 6), late,
     .failed(.helperUnavailable)),
]

var failures = 0
for (name, error, elapsed, want) in rows {
    let got = classifyToken(error, after: elapsed)
    if got == want {
        print("ok    \(name)")
    } else {
        failures += 1
        print("FAIL  \(name): \(got), expected \(want)")
    }
}
// The −5's name, from the retries read after the call (F2).
let retryRows: [(String, Result<UInt8, Kind>, Kind)] = [
    ("−5, no retries left", .success(0), .pinBlocked),
    ("−5, one retry left", .success(1), .pinWrong),
    ("−5, two retries left", .success(2), .pinWrong),
    ("−5, the token held at the read", .failure(.tokenBusy), .tokenBusy),
    ("−5, the token gone at the read", .failure(.tokenAbsent), .tokenAbsent),
    ("−5, no PC/SC service at the read", .failure(.smartcardUnavailable), .pinBlocked),
    ("−5, an unreadable answer", .failure(.helperUnavailable), .pinBlocked),
]
for (name, retries, want) in retryRows {
    let got = pinFailure(retries: retries)
    if got == want {
        print("ok    \(name)")
    } else {
        failures += 1
        print("FAIL  \(name): \(got), expected \(want)")
    }
}
// The other files' rows: (name, nil or why it failed).
let otherRows = parentWatchRows() + sessionRows() + factorFileRows() + bannerRows()
for (name, failure) in otherRows {
    if let failure {
        failures += 1
        print("FAIL  \(name): \(failure)")
    } else {
        print("ok    \(name)")
    }
}
let total = rows.count + retryRows.count + otherRows.count
print("\(total - failures) of \(total) rows passed")
exit(failures == 0 ? 0 : 1)
