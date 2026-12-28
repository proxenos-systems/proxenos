// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// A renewal prepared on this phone: the request that a computer would send
/// to renew every certificate, from this phone's own record of what it last
/// signed.
enum Renewal {
    enum Refusal: Error, LocalizedError, Equatable {
        case noMachines, noMemberList, noRelayList

        var errorDescription: String? {
            switch self {
            case .noMachines:
                return "There are no machines to renew yet."
            case .noMemberList:
                return "This phone has no record of your machines, or can't read it, so it "
                    + "can't renew them. Only an all-new request (an identity reset) can sign."
            case .noRelayList:
                return "This phone's record is from before relays, so it can't tell which ones "
                    + "to keep. Import a request from a computer."
            }
        }
    }

    /// Every member and relay on record, and no change to the grants.
    static func request(
        from records: CeremonyEngine.StoredRecords, rootExists: Bool
    ) throws -> CeremonyRequest {
        guard let baseline = records.baseline else {
            let nothingSigned =
                !rootExists && records.record == .absent && records.anchor == nil
            throw nothingSigned ? Refusal.noMachines : .noMemberList
        }
        guard !baseline.members.isEmpty else { throw Refusal.noMachines }
        // Never read as "no relays": the signing would take them all away.
        guard let relays = baseline.relays else { throw Refusal.noRelayList }
        let request = CeremonyRequest(
            version: CeremonyRequest.supportedVersion,
            ceremonyID: UUID().uuidString.lowercased(),
            installedEpoch: baseline.lastSignedEpoch,
            existing: baseline.members.map {
                .init(
                    uuid: $0.name, endpointIDHex: $0.endpointIDHex,
                    capabilityPubkeyHex: $0.capabilityPubkeyHex)
            },
            new: [], relays: relays, grants: .none)
        // Decoding is the validation: an old record gets a file's checks.
        return try JSONDecoder().decode(
            CeremonyRequest.self, from: JSONEncoder().encode(request))
    }
}
