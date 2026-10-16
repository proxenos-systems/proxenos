// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The real banner launcher, with harmless programs instead of osascript:
/// no notification, token or GUI. ParentWatchTests also uses this launcher.
func bannerRows() -> [(String, String?)] {
    var rows: [(String, String?)] = []
    // Both stop() paths end in a kill and a reap of a `sleep 60`; without the
    // kill, stop()'s blocking waitpid waits out the sleep and the child is
    // gone afterwards all the same, so only the time tells. wait() polls one
    // second before stop(); the other two seconds are scheduling margin for a
    // loaded runner, and 3 s stays far below the 60 s a missing kill costs.
    let reapBound: Duration = .seconds(3)
    if let banner = BannerProcess("/bin/sleep", arguments: ["60"]) {
        let pid = banner.processIdentifier
        rows.append((
            "the banner inherits the helper's process group",
            getpgid(pid) == getpgrp() ? nil : "the banner escaped the helper's group"
        ))
        let started = ContinuousClock.now
        banner.wait()
        rows.append((
            "a stalled banner is killed and reaped at the one-second bound",
            !gone(pid) ? "the banner survived its timeout"
                : ContinuousClock.now - started > reapBound ? "the wait exceeded three seconds" : nil
        ))
        // Already reaped: another wait must not signal any process.
        banner.wait()
    } else {
        rows.append(("the banner launcher starts sleep", "spawn failed"))
    }
    // The drop is stop() alone (deinit), with no poll before it, so the same
    // bound leaves it the whole three seconds of margin. The clock starts
    // before the spawn so the drop is inside it however early ARC releases.
    var abandoned: pid_t = 0
    let dropStarted = ContinuousClock.now
    do {
        let banner = BannerProcess("/bin/sleep", arguments: ["60"])
        abandoned = banner?.processIdentifier ?? 0
    }
    let dropTook = ContinuousClock.now - dropStarted
    rows.append((
        "dropping a banner ends and reaps its child",
        abandoned == 0 ? "spawn failed"
            : !gone(abandoned) ? "the child survived its owner"
            : dropTook > reapBound ? "the drop exceeded three seconds" : nil
    ))
    if let banner = BannerProcess("/usr/bin/true", arguments: []) {
        banner.wait()
        rows.append(("a completed banner is reaped", gone(banner.processIdentifier) ? nil : "not reaped"))
    } else {
        rows.append(("the banner launcher starts true", "spawn failed"))
    }
    return rows
}
