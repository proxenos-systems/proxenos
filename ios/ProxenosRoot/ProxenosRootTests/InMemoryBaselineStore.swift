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

    init(baseline: Baseline? = nil) {
        self.baseline = baseline
    }

    func load() throws -> Baseline? {
        if corrupt { throw BaselineStoreError.corrupt }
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
