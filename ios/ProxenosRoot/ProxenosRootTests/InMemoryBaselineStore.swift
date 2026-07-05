// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

import Foundation

@testable import ProxenosRoot

/// Test-only baseline store — the keychain is device state; the suite
/// drives the same engine against memory. `failNextSave` exercises the
/// persist-before-return guard (a signed snapshot never leaves the device
/// unrecorded).
final class InMemoryBaselineStore: BaselineStore {
    var baseline: Baseline?
    var failNextSave = false

    init(baseline: Baseline? = nil) {
        self.baseline = baseline
    }

    func load() throws -> Baseline? {
        baseline
    }

    func save(_ baseline: Baseline) throws {
        if failNextSave {
            failNextSave = false
            throw BaselineStoreError.keychain(-1)
        }
        self.baseline = baseline
    }
}
