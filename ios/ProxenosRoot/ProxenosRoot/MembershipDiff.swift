// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

import Foundation

/// The membership diff the operator approves (byzantion/2.3): requested
/// membership vs the phone's OWN baseline — never request-supplied context.
/// Pure and UI-independent; keyed by member name (a member re-appearing
/// under a new EndpointId is a key change, shown as such rather than hidden
/// inside an add/remove pair).
struct MembershipDiff: Equatable {
    struct KeyChange: Equatable {
        let name: String
        let oldEndpointIDHex: String
        let newEndpointIDHex: String
    }

    let added: [CeremonyRequest.Member]
    let removed: [CeremonyRequest.Member]
    let unchanged: [CeremonyRequest.Member]
    let keyChanged: [KeyChange]

    /// A re-mint with identical membership (validity refresh) has no
    /// changes; it is still a legitimate ceremony.
    var hasChanges: Bool {
        !(added.isEmpty && removed.isEmpty && keyChanged.isEmpty)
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
        for member in requested {
            guard let prior = baseByName[member.name] else {
                added.append(member)
                continue
            }
            if prior.endpointIDHex.lowercased() == member.endpointIDHex.lowercased() {
                unchanged.append(member)
            } else {
                keyChanged.append(
                    KeyChange(
                        name: member.name,
                        oldEndpointIDHex: prior.endpointIDHex,
                        newEndpointIDHex: member.endpointIDHex))
            }
        }
        let requestedNames = Set(requested.map(\.name))
        let removed = baseline.filter { !requestedNames.contains($0.name) }

        return MembershipDiff(
            added: added.sorted { $0.name < $1.name },
            removed: removed.sorted { $0.name < $1.name },
            unchanged: unchanged.sorted { $0.name < $1.name },
            keyChanged: keyChanged.sorted { $0.name < $1.name })
    }
}
