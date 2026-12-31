// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The rule for files that a stop of the app left waiting, and the words of
// the refusals beside it.

import Foundation
import Testing

@testable import ProxenosRoot

struct WaitingFilesRule {
    /// The rule itself, over what the records can say.
    @Test func onlyARecordedSigningIsPlaced() throws {
        func decide(_ change: (AnchorBackedBaselineStore) throws -> Void) throws
            -> CeremonyEngine.WaitingFiles
        {
            let store = AnchorBackedBaselineStore.healthy(
                Baseline(lastSignedEpoch: 4, members: [], signedRequestDigests: ["d": 4]))
            try change(store)
            return CeremonyEngine.waitingFiles(
                epoch: 4, requestDigest: "d", records: try .init(in: store))
        }
        func save(_ digests: [String: UInt64], epoch: UInt64 = 4)
            -> (AnchorBackedBaselineStore) throws -> Void
        {
            { store in
                store.anchorData = nil
                try store.save(
                    Baseline(lastSignedEpoch: epoch, members: [], signedRequestDigests: digests))
            }
        }
        #expect(try decide { _ in } == .place)
        #expect(try decide(save(["d": 0])) == .place)
        #expect(try decide(save(["other": 4])) == .remove)
        #expect(try decide(save(["d": 3])) == .remove)
        #expect(try decide(save([:], epoch: 3)) == .remove)
        // No readable record: the anchor's proof, or a wait.
        #expect(try decide { $0.corruptBaselineBlob() } == .place)
        #expect(try decide { $0.baselineData = nil } == .place)
        #expect(
            try decide {
                $0.baselineData = nil
                $0.anchorData = nil
            } == .leave)
        #expect(
            try decide {
                try save(["other": 4])($0)
                $0.corruptBaselineBlob()
            } == .remove)
        #expect(
            try decide {
                try save(["other": 3], epoch: 3)($0)
                $0.corruptBaselineBlob()
            } == .leave)
        #expect(
            CeremonyEngine.waitingFiles(epoch: 4, requestDigest: "d", records: nil) == .leave)
    }
}

struct SigningRefusalCopy {
    private static let noRestore =
        "Do not restore it from a backup: the root key may not survive that."

    @Test func theOtherRefusalsReadWordForWord() {
        #expect(
            presentableDescription(CeremonyError.existingMembersWithoutBaseline)
                == "The request carries existing members but this phone has no baseline to validate them against. There is no trust-the-composer recovery: only an identity reset can sign (every member new — new identities, every grant re-issued). Do not restore this phone from a backup: the root key may not survive that.")
        #expect(
            presentableDescription(CeremonyError.recordsChangedSinceReview)
                == "Nothing was signed. This phone's records have changed since you opened this request, for example by a signing in another window. Import or prepare the request again, and review it as it is now.")
        #expect(
            presentableDescription(CeremonyError.enteredEpochTooLow(epoch: 4))
                == "Nothing was signed. This phone already holds signed files for epoch 4, so the last-signed epoch you entered is too low. Enter the last epoch that this root signed: 4 or higher.")
        #expect(
            presentableDescription(CeremonyError.recordOlderThanFiles(epoch: 4))
                == "Nothing was signed. This phone already holds signed files for epoch 4, but its record of what it signed is older than that. The app cannot put this right. Keep the phone as it is and get help first. Do not restore it from a backup: the root key may not survive that.")
        #expect(
            presentableDescription(CeremonyError.noStoredRoot)
                == "Nothing was signed, and no root was made: this phone's root key was not found. Close the app and open it again. If it then offers to create a root, do not: the mesh does not know a new root. Keep the phone as it is and get help first.")
        #expect(
            RootCopy.unreadableKey
                == "The root's public key could not be read. Close the app and open it again.")
        let regressed = presentableDescription(BaselineStoreError.regressed("R"))
        #expect(regressed.hasSuffix("get help first. " + Self.noRestore))
        #expect(
            presentableDescription(SignedFilesError.waitingFilesLeft)
                == "Nothing was signed now. Files of an earlier signing that was cut short could not be removed. Restart this phone and try again.")
        #expect(
            presentableDescription(SignedFilesError.notListed(epoch: 4))
                == "Epoch 4 was signed, but its files could not be moved to the list of signed artifacts. Close the app and open it again: it tries again at every start.")
        #expect(
            presentableDescription(SignedFilesError.earlierNotListed(epoch: 4))
                == "Nothing was signed now. Epoch 4 was signed earlier, but its files could not be moved to the list of signed artifacts. Close the app and open it again: it tries again at every start.")
    }
}
