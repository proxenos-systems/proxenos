// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

extension View {
    /// The beta ring's banner, absent from every build but Beta
    /// (release-readiness, §Rings). Compiled in by the same flag that picks
    /// the beta entitlement origin and product id, so a build cannot show
    /// the banner while talking to production, or the reverse. Attached
    /// outside the navigation stack, so it stays put across pushes, and to
    /// each sheet's root, since a sheet is a separate presentation. The
    /// system file picker (`fileImporter`) is the one screen without it. A
    /// safe-area inset rather than an overlay, so it covers no content.
    func ringBanner() -> some View {
#if PROXENOS_RING_BETA
        safeAreaInset(edge: .top, spacing: 0) {
            BetaRingBanner()
        }
#else
        self
#endif
    }
}

#if PROXENOS_RING_BETA
/// Says which build this is and the one thing a tester would otherwise
/// wonder about: beta purchases are App Store sandbox purchases, so nothing
/// is charged. The wording is the operator's (2026-10-12).
private struct BetaRingBanner: View {
    var body: some View {
        Text("Beta build — purchases here are tests and aren't charged")
            .font(.footnote.weight(.semibold))
            .multilineTextAlignment(.center)
            .foregroundStyle(.black)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 6)
            .padding(.horizontal)
            .background(Color.yellow)
            .accessibilityAddTraits(.isHeader)
    }
}
#endif
