// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

@testable import ProxenosRoot

/// Test-only baseline store — the keychain is device state; the suite
/// drives the same engine against memory. `failNextSave` exercises the
/// persist-before-return guard (a signed snapshot never leaves the device
/// unrecorded).
final class InMemoryBaselineStore: BaselineStore {
    var baseline: Baseline?
    var failNextSave = false
    /// Simulates a present-but-undecodable keychain blob; a successful save
    /// heals it, like the real store's overwrite.
    var corrupt = false
    /// Simulates the decision-16 anchor guard firing (a regressed blob) —
    /// the engine must PROPAGATE this, never map it to the loss path.
    var regressedReason: String?
    /// The anchor exposed to recovery seeding. Defaults to absent, which
    /// preserves the pre-anchor loss-path semantics every engine-routing
    /// test in this file asserts; two-item interaction lives in
    /// `AnchorBackedBaselineStore`.
    var storedAnchor: BaselineAnchor?
    /// Defaults to armed, so every engine-routing test keeps its
    /// pre-witness semantics; restore-shaped states live in
    /// `AnchorBackedBaselineStore`.
    var witnessPresent = true

    init(baseline: Baseline? = nil) {
        self.baseline = baseline
    }

    func recoveryAnchor() -> BaselineAnchor? { storedAnchor }

    func restoreWitnessPresent() -> Bool { witnessPresent }

    func load() throws -> Baseline? {
        if corrupt { throw BaselineStoreError.corrupt }
        if let regressedReason { throw BaselineStoreError.regressed(regressedReason) }
        return baseline
    }

    func save(_ baseline: Baseline) throws {
        if failNextSave {
            failNextSave = false
            throw BaselineStoreError.keychain(-1)
        }
        self.baseline = baseline
        corrupt = false
    }
}
