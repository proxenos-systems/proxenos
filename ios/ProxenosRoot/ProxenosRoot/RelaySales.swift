// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

/// Whether this build offers the relay subscription. Off, the app asks the
/// App Store for nothing and shows no price: `SubscriptionView` keeps the
/// ways to connect without a purchase, and the policy links.
///
/// To start selling in production, change `false` to `true` and ship a new
/// version. The same change puts the two collected data types into
/// `Privacy/Production/PrivacyInfo.xcprivacy` (a test compares them), and the
/// privacy answers in App Store Connect change when that version goes live.
/// Never change it back once a version has sold: a person with a
/// running subscription would lose Restore, and the watch that binds their
/// renewals. Ending a sale must hide the purchase button only.
///
/// No test sees the beta value: the suite builds the production app only.
/// Check it by eye when you change these lines.
enum RelaySales {
#if PROXENOS_RING_BETA
    static let offered = true
#else
    static let offered = false
#endif

    /// The page's title, and the main screen's words for it.
    static func pageTitle(offered: Bool) -> String {
        offered ? "Relay subscription" : "Relay options"
    }
}
