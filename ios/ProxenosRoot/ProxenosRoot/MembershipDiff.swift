// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The membership diff the operator approves (byzantion/2.3): requested
/// membership vs the phone's OWN baseline — never request-supplied context.
/// Pure and UI-independent; keyed by member name (a member re-appearing
/// under a new EndpointId is a key change, shown as such rather than hidden
/// inside an add/remove pair).
///
/// Since byzantion/3.3, members carry a second key slot: capability-key
/// additions/changes are their OWN category, distinct from membership
/// change AND from endpoint-key change — the epoch-4 re-key diff must read
/// unmistakably as "keys added", never as churn in the member list.
struct MembershipDiff: Equatable {
    struct KeyChange: Equatable {
        let name: String
        let oldEndpointIDHex: String
        let newEndpointIDHex: String
    }

    struct CapabilityKeyChange: Equatable {
        let name: String
        /// nil = the baseline recorded no capability key for this member
        /// (every pre-3.3 baseline): the entry is a key ADDITION, not a
        /// change — presented as such.
        let oldCapabilityPubkeyHex: String?
        let newCapabilityPubkeyHex: String

        var isAddition: Bool { oldCapabilityPubkeyHex == nil }
    }

    let added: [CeremonyRequest.Member]
    let removed: [CeremonyRequest.Member]
    let unchanged: [CeremonyRequest.Member]
    let keyChanged: [KeyChange]
    let capabilityKeyChanged: [CapabilityKeyChange]

    /// A re-mint with identical membership (validity refresh) has no
    /// changes; it is still a legitimate ceremony.
    var hasChanges: Bool {
        !(added.isEmpty && removed.isEmpty && keyChanged.isEmpty
            && capabilityKeyChanged.isEmpty)
    }

    static func compute(
        baseline: [CeremonyRequest.Member],
        requested: [CeremonyRequest.Member]
    ) -> MembershipDiff {
        let baseByName = Dictionary(
            baseline.map { ($0.name, $0) },
            uniquingKeysWith: { _, last in last })

        var added: [CeremonyRequest.Member] = []
        var unchanged: [CeremonyRequest.Member] = []
        var keyChanged: [KeyChange] = []
        var capabilityKeyChanged: [CapabilityKeyChange] = []
        for member in requested {
            guard let prior = baseByName[member.name] else {
                // A NEW member's capability key arrives as part of the
                // membership addition — never double-counted as a key event.
                added.append(member)
                continue
            }
            let endpointChanged =
                prior.endpointIDHex.lowercased() != member.endpointIDHex.lowercased()
            if endpointChanged {
                keyChanged.append(
                    KeyChange(
                        name: member.name,
                        oldEndpointIDHex: prior.endpointIDHex,
                        newEndpointIDHex: member.endpointIDHex))
            }
            // A capability event needs a NEW key that differs from the
            // recorded one; a request member without one (unrepresentable
            // via the v2 decode) never fabricates a change.
            let capabilityChanged =
                member.capabilityPubkeyHex != nil
                && prior.capabilityPubkeyHex?.lowercased()
                    != member.capabilityPubkeyHex?.lowercased()
            if capabilityChanged, let newKey = member.capabilityPubkeyHex {
                capabilityKeyChanged.append(
                    CapabilityKeyChange(
                        name: member.name,
                        oldCapabilityPubkeyHex: prior.capabilityPubkeyHex,
                        newCapabilityPubkeyHex: newKey))
            }
            if !endpointChanged && !capabilityChanged {
                unchanged.append(member)
            }
        }
        let requestedNames = Set(requested.map(\.name))
        let removed = baseline.filter { !requestedNames.contains($0.name) }

        return MembershipDiff(
            added: added.sorted { $0.name < $1.name },
            removed: removed.sorted { $0.name < $1.name },
            unchanged: unchanged.sorted { $0.name < $1.name },
            keyChanged: keyChanged.sorted { $0.name < $1.name },
            capabilityKeyChanged: capabilityKeyChanged.sorted { $0.name < $1.name })
    }
}
