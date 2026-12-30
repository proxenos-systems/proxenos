// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// LLM Root — the byzantion/1.5 root-provisioning tool: the phone's
/// Secure Enclave is the mesh trust root (ADR 0011); this app mints
/// DeviceCerts + the membership snapshot over the Rust core's external-
/// signer mint API. Not the fleet UI (byzantion/phase-5), not onboarding /
/// recovery UX (future/0035), never a harness (Amendment 04).
@main
struct ProxenosRootApp: App {
    /// One for all windows: on an iPad, a root made in one window opens the
    /// others too.
    private static let ageCheck = AgeCheck()

    var body: some Scene {
        WindowGroup { window }
    }

    /// What each window shows.
    var window: some View {
        AgeGate(check: Self.ageCheck) { ContentView() }
            .ringBanner()
    }
}
