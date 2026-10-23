// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// ParentWatch.swift — the helper dies with proxd (the gortyn/phase-7 code
// security review, S5): the Linux helper's `parent_watch.rs`, for the Mac.
//
// proxd runs `sign` as the leader of its own process group
// (crates/proxenos-daemon/src/approval/runner.rs, `process_group(0)`, 7.2a)
// and kills that group at its deadline. A proxd that dies ABRUPTLY (SIGKILL, a
// crash, launchd's exit timeout) runs no kill, and since 7.2a the helper is no
// longer in proxd's own group, so launchd's kill of the job's group no longer
// reaches it either: a Touch ID sheet would stay up asking for a finger on
// behalf of no one, and a helper parked after a withheld touch would never
// end.
//
// So proxd passes its pid (`parentPidEnv`, the same name as runner.rs's), and
// the helper compares its parent with it: already different at startup —
// proxd died before the helper looked — and the helper exits before writing
// anything; different later, and it kills its whole group, itself and the
// banner's `osascript` with it. Without the pid (a hand run from a shell) the
// watch is off. Polled, as on Linux: the parent changes the moment proxd dies
// (the helper is re-parented to launchd), so the comparison needs no pid that
// could be reused.
//
// Its own file, compiled into the helper's test executable
// (tests/ParentWatchTests.swift) with no token or dialog involved.

import Foundation

/// proxd's pid, as runner.rs passes it (`PARENT_PID_ENV`).
let parentPidEnv = "PROXENOS_APPROVAL_PARENT_PID"

/// How often the parent is compared, in seconds: a prompt outlives proxd by
/// at most about this (the Linux helper's `POLL`, 100 ms).
let parentPoll: TimeInterval = 0.1

/// What `armParentWatch` did.
enum ParentWatch: Equatable {
    /// No pid was passed: a hand run, never watched.
    case off
    /// The parent is already not proxd: exit before anything.
    case parentGone
    /// Watching: `end` runs the first time the parent differs.
    case armed
}

/// Compare `parent()` with `expected` now; if they agree, keep comparing every
/// `poll` seconds on a thread and run `end` the first time they do not.
func armParentWatch(
    expected: pid_t?, poll: TimeInterval,
    parent: @escaping @Sendable () -> pid_t,
    end: @escaping @Sendable () -> Void
) -> ParentWatch {
    guard let expected else { return .off }
    guard parent() == expected else { return .parentGone }
    Thread.detachNewThread {
        while true {
            Thread.sleep(forTimeInterval: poll)
            if parent() != expected {
                end()
                return
            }
        }
    }
    return .armed
}

/// The production watch, armed before the version line in every mode. `false`:
/// proxd is already gone — write nothing, ask nothing, exit.
func dieWithProxd() -> Bool {
    let expected = ProcessInfo.processInfo.environment[parentPidEnv].flatMap { pid_t($0) }
    let watch = armParentWatch(expected: expected, poll: parentPoll, parent: { getppid() }) {
        // proxd's spawn makes the helper its group's leader; were it not, the
        // group would be someone else's to end, and only the helper goes.
        // SIGKILL, the signal proxd's own deadline kill sends.
        if getpgrp() == getpid() { killpg(getpgrp(), SIGKILL) }
        _exit(1)
    }
    return watch != .parentGone
}
