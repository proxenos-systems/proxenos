// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation
import Testing

@testable import ProxenosRoot

/// The words of the refusals, whole: a person acts on them.
struct SigningStateCopy {
    @Test func aFloorRefusalSaysWhatToCompareAndNeverToRestore() {
        #expect(
            presentableDescription(CeremonyError.epochBehindFleet(signing: 6, installed: 8))
                == "Nothing was signed. The mesh's installed epoch was given as 8, but this phone would sign epoch 6 next. The number may be wrong, or the request may be meant for another mesh. If you entered a number on this screen yourself, check that one first. Compare it with the Fleet pane of a machine you trust in this phone's mesh. If that shows a lower number, ask for a new request. If it shows 8 or a higher number, this phone's records are older than the mesh: keep the phone as it is and get help first. Do not restore it from a backup: the root key may not survive that.")
        #expect(
            presentableDescription(CeremonyError.grantSeqBehindFleet(signing: 3, installed: 5))
                == "Nothing was signed. The mesh's installed grant-set sequence was given as 5, but this phone would sign grant set 3 next. The number may be wrong, or the request may be meant for another mesh. If you entered a number on this screen yourself, check that one first. Compare it with the Grants pane of a machine you trust in this phone's mesh. If that shows a lower number, ask for a new request. If it shows 5 or a higher number, this phone's records are older than the mesh: keep the phone as it is and get help first. Do not restore it from a backup: the root key may not survive that.")
    }
}
