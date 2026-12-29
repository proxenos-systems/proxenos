// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// A renewal prepared on this phone: the request that a computer would send
/// to renew every certificate, from this phone's own record of what it last
/// signed.
enum Renewal {
    enum Refusal: Error, LocalizedError, Equatable {
        case noMachines, takesOutAll, noMemberList, noRelayList

        var errorDescription: String? {
            switch self {
            case .noMachines:
                return "There are no machines to renew yet."
            case .takesOutAll:
                return "A mesh needs at least one machine, so a renewal can't take out all of "
                    + "them. Tap \"Add a machine\" and choose \"Take it out\" there."
            case .noMemberList:
                return "This phone has no record of your machines, or can't read it, so it "
                    + "can't renew them. Only an all-new request (an identity reset) can sign."
            case .noRelayList:
                return "This phone's record is from before relays, so it can't tell which ones "
                    + "to keep. Import a request from a computer."
            }
        }
    }

    /// Every member and relay on record, and no change to the grants. `without`
    /// names members to leave out: machines that never joined.
    static func request(
        from records: CeremonyEngine.StoredRecords, rootExists: Bool,
        without: Set<String> = []
    ) throws -> CeremonyRequest {
        guard let baseline = records.baseline else {
            let nothingSigned =
                !rootExists && records.record == .absent && records.anchor == nil
            throw nothingSigned ? Refusal.noMachines : .noMemberList
        }
        guard !baseline.members.isEmpty else { throw Refusal.noMachines }
        guard baseline.members.contains(where: { !without.contains($0.name) }) else {
            throw Refusal.takesOutAll
        }
        // Never read as "no relays": the signing would take them all away.
        guard let relays = baseline.relays else { throw Refusal.noRelayList }
        return try prepared(from: baseline, relays: relays, new: [], without: without)
    }

    /// The request that both a renewal and an added machine are.
    static func prepared(
        from baseline: Baseline, relays: [CeremonyRequest.Relay], new: [CeremonyRequest.New],
        without: Set<String>
    ) throws -> CeremonyRequest {
        let request = CeremonyRequest(
            version: CeremonyRequest.supportedVersion,
            ceremonyID: UUID().uuidString.lowercased(),
            installedEpoch: baseline.lastSignedEpoch,
            existing: baseline.members.filter { !without.contains($0.name) }.map {
                .init(
                    uuid: $0.name, endpointIDHex: $0.endpointIDHex,
                    capabilityPubkeyHex: $0.capabilityPubkeyHex)
            },
            new: new, relays: relays, grants: .none)
        // Decoding is the validation: an old record gets a file's checks.
        return try JSONDecoder().decode(
            CeremonyRequest.self, from: JSONEncoder().encode(request))
    }
}
