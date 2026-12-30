// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The relay that Proxenos runs for this build's ring, and the coordinator on
/// it. Both are public and built in, so nobody types or compares them.
///
/// The production build has none while it offers no relay access
/// (`RelaySales`): that relay lets no mesh in without it. The app opens no
/// connection to the address: it signs it. `assert-bounded-egress.sh` pins the
/// address and the arm of the ring block that holds it.
///
/// A build knows one coordinator id. If the relay is ever rebuilt with another
/// key, a new build has to come first.
struct ProxenosRelay: Equatable {
    let relay: CeremonyRequest.Relay
    let coordinatorIDHex: String

#if PROXENOS_RING_BETA
    static let offered: ProxenosRelay? = ProxenosRelay(
        relay: .init(
            name: "usw1-1", url: "https://usw1-1.relay.beta.proxenos.systems", region: "us-west"),
        coordinatorIDHex: "7b430383ad6895d193f66ac4db41475e51c36ddd946819f8a93cc1f44b34823b")
#else
    static let offered: ProxenosRelay? = nil
#endif
}

extension ProxenosRelay {
    enum Refusal: Error, LocalizedError, Equatable {
        case noRoot, noMemberList, noRelayList, inTheMesh
        case nameTaken(String)

        var errorDescription: String? {
            switch self {
            case .noRoot: return RelayCopy.noRoot
            case .noMemberList: return RelayCopy.noMemberList
            case .noRelayList: return Renewal.Refusal.noRelayList.errorDescription
            case .inTheMesh: return RelayCopy.inTheMesh
            case .nameTaken(let name): return RelayCopy.nameTaken(name)
            }
        }
    }

    /// Whether `record` holds the relay and its coordinator. One without the
    /// other is of no use to a machine.
    func isIn(_ record: Baseline?) -> Bool {
        guard let record else { return false }
        return holdsRelay(record.relays ?? []) && holdsCoordinator(record.members)
    }

    /// Whether the list that `request` makes holds both.
    func isIn(_ request: CeremonyRequest) -> Bool {
        holdsRelay(request.relays)
            && (request.existing.contains {
                isCoordinator($0.endpointIDHex, capabilityKey: $0.capabilityPubkeyHex)
            }
                || request.new.contains {
                    isCoordinator($0.endpointIDHex, capabilityKey: $0.capabilityPubkeyHex)
                })
    }

    private func holdsRelay(_ relays: [CeremonyRequest.Relay]) -> Bool {
        relays.contains { $0.isAt(relay.url) }
    }

    private func holdsCoordinator(_ members: [CeremonyRequest.Member]) -> Bool {
        members.contains { isCoordinator($0.endpointIDHex, capabilityKey: $0.capabilityPubkeyHex) }
    }

    /// A member with this id and a capability key would be a machine.
    func isCoordinator(_ endpointIDHex: String, capabilityKey: String?) -> Bool {
        endpointIDHex.lowercased() == coordinatorIDHex && (capabilityKey ?? "").isEmpty
    }

    /// The record as it stands, with what it lacks of the relay and its
    /// coordinator. It works on a new root too: then the coordinator is the
    /// first member. `without` as in a renewal.
    func request(
        from records: CeremonyEngine.StoredRecords, rootExists: Bool,
        without: Set<String> = []
    ) throws -> CeremonyRequest {
        guard rootExists else { throw Refusal.noRoot }
        guard let baseline = records.baseline else { throw Refusal.noMemberList }
        guard let relays = baseline.relaysToKeep else { throw Refusal.noRelayList }
        guard !isIn(baseline) else { throw Refusal.inTheMesh }
        let hasRelay = holdsRelay(relays)
        guard hasRelay || !relays.contains(where: { $0.name == relay.name }) else {
            throw Refusal.nameTaken(relay.name)
        }
        let coordinator = CeremonyRequest.New(
            endpointIDHex: coordinatorIDHex, capabilityPubkeyHex: nil,
            proposedPetname: RelayCopy.coordinatorName)
        return try Renewal.prepared(
            from: baseline, relays: hasRelay ? relays : relays + [relay],
            new: holdsCoordinator(baseline.members) ? [] : [coordinator], without: without)
    }
}

extension Baseline {
    /// The relays that the next list keeps, or `nil` when the record cannot tell.
    /// A new root has no list of relays because it has signed nothing. Any other
    /// record without one is from before relays.
    var relaysToKeep: [CeremonyRequest.Relay]? {
        relays ?? (lastSignedEpoch == 0 && members.isEmpty ? [] : nil)
    }
}
