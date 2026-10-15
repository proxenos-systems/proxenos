// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// ClassifyToken.swift — how the YubiKey mode's one `SecKeyCreateSignature`
// ended (gortyn/phase-7): pure over the error and the call's elapsed time, so
// its rows run in a test executable on the macos lane (tests/main.swift,
// scripts/test-approval-helper-macos.sh; the operator's D5 option 3,
// 2026-10-14) with no token. main.swift acts on the outcome.

import Foundation
import LocalAuthentication
import Security

/// A CryptoTokenKit 6982 sooner than this after the signing call BEGAN is not
/// a touch expiry. The touch window opens only once the PIN dialog closes, so
/// a real expiry arrives no sooner than the window's length after the call
/// began, however fast the PIN was typed. Measured windows: 14.35 s on the
/// keyring key 31781758 (firmware 5.7.1, one CryptoTokenKit reading,
/// 2026-10-14); 14.45 s on 39070350 (5.8.0, CryptoTokenKit, 7.0 G9 b) and
/// 14.46–14.49 s there over PC/SC (7.0 G2). 12 s leaves ~2.35 s below the
/// shortest; ASSUMED, unmeasured: that no supported key or firmware (enroll
/// admits 5.3 and later) has a window shorter than 12 s — such a key's real
/// expiry would answer `helper_unavailable` at once, with no "no touch"
/// banner, spent either way. The floor catches an immediate 6982 whenever the
/// PIN took under 12 s (measured 4.9–10.8 s for a correct entry, M7.0's g2
/// records and G9; 4.9 s on 31781758). Linux's floor (`proxenos-factor`'s
/// `TOUCH_WINDOW_FLOOR`, 7 s, gortyn/7.2a) times the GENERAL AUTHENTICATE
/// alone, after the PIN; CryptoTokenKit shows the helper no such moment, so
/// the Mac counts from the call. Operator ruling 2026-10-14: 12 s.
let touchWindowFloor: Duration = .seconds(12)

/// How the one `SecKeyCreateSignature` ended, walked down the NSError chain
/// (7.0 G9, measured from a LaunchAgent-spawned helper). Touch ID's `classify`
/// stays its own: there, CryptoTokenKit −3 means the finger set changed.
enum TokenOutcome: Equatable {
    case declined
    case failed(Kind)
    case touchExpired
    /// CryptoTokenKit −5, "PIN verification failed, PIN blocked": which of
    /// `pin_wrong` and `pin_blocked` it was is the caller's raw read
    /// (`pinFailure(retries:)`), made after the call returned.
    case pinFailed
}

func classifyToken(_ error: Error, after elapsed: Duration) -> TokenOutcome {
    var current: NSError? = error as NSError
    var depth = 0
    while let e = current, depth < 6 {
        switch e.domain {
        case LAErrorDomain:
            // −2: Cancel at the PIN dialog ("Authentication canceled.").
            return e.code == LAError.userCancel.rawValue ? .declined : .failed(.helperUnavailable)
        case NSOSStatusErrorDomain where e.code == Int(errSecUserCanceled):
            return .declined
        // −25308: the session locked in the gap after readiness.
        case NSOSStatusErrorDomain where e.code == Int(errSecInteractionNotAllowed):
            return .failed(.sessionLocked)
        case "CryptoTokenKit":
            switch e.code {
            // −5 "PIN verification failed, PIN blocked": the dialog re-asked in
            // place until the last try was spent (G9 d2, PIN 0/3 after). A −5
            // without the block is unmeasured, so the caller reads the
            // retries (#644's review, F2).
            case -5: return .pinFailed
            // −3 "SmartCard returned error 6982": the touch window ended inside
            // the call (G9 b, measured in English: 21.06 s into the call,
            // ~14.5 s after the PIN) — and only past `touchWindowFloor`,
            // counted from the call's start: a 6982 sooner than that cannot be
            // an expired window, so it answers `helper_unavailable` at once. ASSUMED, unmeasured:
            // that −3 also carries other status words (so the arm needs 6982
            // itself), and that the word stays in the text as hex digits in
            // every localization — a text without it answers
            // `helper_unavailable` at once, spent either way.
            case -3 where e.localizedDescription.contains("6982") && elapsed >= touchWindowFloor:
                return .touchExpired
            default: return .failed(.helperUnavailable)
            }
        default:
            current = e.userInfo[NSUnderlyingErrorKey] as? NSError
            depth += 1
        }
    }
    return .failed(.helperUnavailable)
}

/// A −5's failure, from the PIN's retries read after the call returned
/// (#644's review, F2). CryptoTokenKit's −5 reads "PIN verification failed,
/// PIN blocked", and G9 d2 measured exactly that: Apple's dialog re-asks in
/// place until the retries are spent, so a −5 is a block, `pin_blocked`,
/// unless the read says otherwise. Retries left is `pin_wrong` (a −5 no
/// measurement has shown). A token the read finds held or gone is that state,
/// `token_busy` / `token_absent`, the fact the read observed. Any other read
/// failure keeps CryptoTokenKit's own words (#651's review rounds). The ask
/// has failed whichever it names, and the next ask's readiness reads the
/// count again before `ready`.
func pinFailure(retries: Result<UInt8, Kind>) -> Kind {
    switch retries {
    case .success(0): return .pinBlocked
    case .success: return .pinWrong
    case .failure(.tokenBusy): return .tokenBusy
    case .failure(.tokenAbsent): return .tokenAbsent
    case .failure: return .pinBlocked
    }
}
