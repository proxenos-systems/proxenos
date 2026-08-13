// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// A baseline store double that models BOTH keychain items — the baseline blob
// and the decision-16 high-water anchor — and routes them through the REAL
// pure guards (`KeychainBaselineStore.decodeGuarded` and
// `BaselineAnchor.advanced(by:)`).
//
// `InMemoryBaselineStore` deliberately models neither: its `corrupt` is a bool
// a save heals, and its `regressedReason` is set by hand. That is fine for
// asserting how the ENGINE routes each error, which is what it was built for,
// but it makes a whole class of defect unobservable — anything arising from
// the INTERACTION of the two stored items across a save/reload cycle. The
// corrupt-recovery brick is exactly that class: the recovery writes a baseline
// the anchor then permanently rejects, and no single-item double can see it.

import Foundation

@testable import ProxenosRoot

/// Both keychain items, as bytes, guarded exactly as the real store guards
/// them. Storing BYTES rather than a decoded `Baseline` is the point: it is
/// what lets a test express "present but undecodable" as the real thing —
/// a blob — instead of as a flag.
final class AnchorBackedBaselineStore: BaselineStore {
    /// The `ceremony-baseline` item. `nil` = absent.
    var baselineData: Data?
    /// The `ceremony-baseline-anchor` item. `nil` = absent (the guard's
    /// memory is gone; the real store treats that as weakening the guard,
    /// never as blocking the load).
    var anchorData: Data?
    /// The `ceremony-restore-witness` item — the one item that is never
    /// in a backup, so simulating a same-device restore means rolling
    /// `baselineData`/`anchorData` back together while setting THIS to
    /// `nil`. `save()` re-arms it, like the real store.
    var witnessData: Data?

    init(baseline: Baseline? = nil, anchor: BaselineAnchor? = nil) {
        self.baselineData = baseline.flatMap { try? JSONEncoder().encode($0) }
        self.anchorData = anchor.flatMap { try? JSONEncoder().encode($0) }
    }

    /// Seed the pair the way a healthy phone reaches a given state: save it,
    /// so the anchor is derived rather than asserted.
    static func healthy(_ baseline: Baseline) -> AnchorBackedBaselineStore {
        let store = AnchorBackedBaselineStore()
        try? store.save(baseline)
        return store
    }

    /// Replace the baseline blob with bytes that do not decode, leaving the
    /// anchor intact — the shape a partial keychain corruption takes.
    func corruptBaselineBlob() {
        baselineData = Data("{ not a baseline".utf8)
    }

    var anchor: BaselineAnchor? {
        anchorData.flatMap { try? JSONDecoder().decode(BaselineAnchor.self, from: $0) }
    }

    func recoveryAnchor() -> BaselineAnchor? { anchor }

    func restoreWitnessPresent() -> Bool { witnessData != nil }

    func load() throws -> Baseline? {
        guard let baselineData else { return nil }
        return try KeychainBaselineStore.decodeGuarded(
            baselineData: baselineData, anchorData: anchorData)
    }

    func save(_ baseline: Baseline) throws {
        baselineData = try JSONEncoder().encode(baseline)
        let current = anchor ?? .empty
        anchorData = try JSONEncoder().encode(current.advanced(by: baseline))
        witnessData = Data("witness-v1".utf8)
    }
}
