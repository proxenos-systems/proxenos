// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation
import Testing

@testable import ProxenosRoot

struct SigningRefusalCopy {
    private static let noRestore =
        "Do not restore it from a backup: the root key may not survive that."

    @Test func theOtherRefusalsReadWordForWord() {
        #expect(
            presentableDescription(CeremonyError.existingMembersWithoutBaseline)
                == "The request carries existing members but this phone has no baseline to validate them against. There is no trust-the-composer recovery: only an identity reset can sign (every member new — new identities, every grant re-issued). Do not restore this phone from a backup: the root key may not survive that.")
        let regressed = presentableDescription(BaselineStoreError.regressed("R"))
        #expect(regressed.hasSuffix("get help first. " + Self.noRestore))
    }
}
