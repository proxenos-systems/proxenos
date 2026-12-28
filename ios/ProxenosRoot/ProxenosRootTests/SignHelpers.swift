// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

@testable import ProxenosRoot

extension SignedFiles {
    /// Folders of a test's own, which nothing else uses.
    static func temporary() -> SignedFiles {
        let base = FileManager.default.temporaryDirectory
            .appendingPathComponent("signed-\(UUID().uuidString)", isDirectory: true)
        return SignedFiles(
            listed: base.appendingPathComponent("listed", isDirectory: true),
            waiting: base.appendingPathComponent("waiting", isDirectory: true))
    }
}

extension CeremonyModel {
    /// The review of a request from a file, as an import opens it.
    func review(_ request: CeremonyRequest) throws { try review(request, from: .file) }
}

extension CeremonyEngine {
    /// A signing whose review is up to date, into folders of its own: for the
    /// tests of everything but those two.
    static func sign(
        request: CeremonyRequest,
        signer: RootSigner,
        store: BaselineStore,
        confirmedLastSignedEpoch: UInt64? = nil,
        confirmedLastSignedGrantSeq: UInt64? = nil,
        confirmedInstalledEpoch: UInt64? = nil,
        confirmedInstalledGrantSeq: UInt64? = nil,
        revokeAllAcknowledged: Bool = false,
        allocatedNewUUIDs: [String]? = nil,
        newMemberPetnames: [String?]? = nil,
        now: Date = Date(),
        validitySeconds: UInt64 = defaultValiditySeconds
    ) throws -> Artifacts {
        try sign(
            request: request, signer: signer, store: store,
            reviewed: StoredRecords(in: store), files: .temporary(),
            confirmedLastSignedEpoch: confirmedLastSignedEpoch,
            confirmedLastSignedGrantSeq: confirmedLastSignedGrantSeq,
            confirmedInstalledEpoch: confirmedInstalledEpoch,
            confirmedInstalledGrantSeq: confirmedInstalledGrantSeq,
            revokeAllAcknowledged: revokeAllAcknowledged,
            allocatedNewUUIDs: allocatedNewUUIDs,
            newMemberPetnames: newMemberPetnames,
            now: now, validitySeconds: validitySeconds)
    }
}
