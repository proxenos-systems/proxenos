// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The real banner launcher, with harmless programs instead of osascript:
/// no notification, token or GUI. ParentWatchTests also uses this launcher.
func bannerRows() -> [(String, String?)] {
    var rows: [(String, String?)] = []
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
                : ContinuousClock.now - started > .seconds(3) ? "the wait exceeded three seconds" : nil
        ))
        // Already reaped: another wait must not signal any process.
        banner.wait()
    } else {
        rows.append(("the banner launcher starts sleep", "spawn failed"))
    }
    var abandoned: pid_t = 0
    do {
        let banner = BannerProcess("/bin/sleep", arguments: ["60"])
        abandoned = banner?.processIdentifier ?? 0
    }
    rows.append((
        "dropping a banner ends and reaps its child",
        abandoned != 0 && gone(abandoned) ? nil : "the child survived its owner"
    ))
    if let banner = BannerProcess("/usr/bin/true", arguments: []) {
        banner.wait()
        rows.append(("a completed banner is reaped", gone(banner.processIdentifier) ? nil : "not reaped"))
    } else {
        rows.append(("the banner launcher starts true", "spawn failed"))
    }
    return rows
}
