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
///
/// Since byzantion/5.2, relay-ceiling changes are their OWN categories too
/// (added/removed/changed, keyed by relay name — the KeyChange idiom): the
/// first relay ceremony must read as "relay authorized: fsn1", never as
/// member churn. A `nil` baseline relay set (pre-phase-5 baseline, relays
/// never recorded) diffs as all-additions.
struct MembershipDiff: Equatable {
    struct KeyChange: Equatable {
        let name: String
        let oldEndpointIDHex: String
        let newEndpointIDHex: String
    }

    /// A relay present in both sets whose url or region moved — keyed by
    /// the stable name, like an endpoint KeyChange (URL rotation under a
    /// name is a ceremony, shown as exactly that).
    struct RelayChange: Equatable {
        let name: String
        let old: CeremonyRequest.Relay
        let new: CeremonyRequest.Relay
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
    let relaysAdded: [CeremonyRequest.Relay]
    let relaysRemoved: [CeremonyRequest.Relay]
    let relayChanged: [RelayChange]

    /// A re-mint with identical membership and ceiling (validity refresh)
    /// has no changes; it is still a legitimate ceremony.
    var hasChanges: Bool {
        !(added.isEmpty && removed.isEmpty && keyChanged.isEmpty
            && capabilityKeyChanged.isEmpty && relaysAdded.isEmpty
            && relaysRemoved.isEmpty && relayChanged.isEmpty)
    }

    static func compute(
        baseline: [CeremonyRequest.Member],
        baselineRelays: [CeremonyRequest.Relay]?,
        requested: [CeremonyRequest.Member],
        requestedRelays: [CeremonyRequest.Relay]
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

        // The relay diff (byzantion/5.2), keyed by the stable name. A nil
        // baseline set = never-recorded (pre-phase-5): every requested
        // relay is an ADDITION and nothing reads as removed — the loud,
        // correct first-v3 shape.
        let priorRelays = baselineRelays ?? []
        let priorByName = Dictionary(
            priorRelays.map { ($0.name, $0) },
            uniquingKeysWith: { _, last in last })
        var relaysAdded: [CeremonyRequest.Relay] = []
        var relayChanged: [RelayChange] = []
        for relay in requestedRelays {
            guard let prior = priorByName[relay.name] else {
                relaysAdded.append(relay)
                continue
            }
            if prior.url != relay.url || (prior.region ?? "") != (relay.region ?? "") {
                relayChanged.append(RelayChange(name: relay.name, old: prior, new: relay))
            }
        }
        let requestedRelayNames = Set(requestedRelays.map(\.name))
        let relaysRemoved = priorRelays.filter { !requestedRelayNames.contains($0.name) }

        return MembershipDiff(
            added: added.sorted { $0.name < $1.name },
            removed: removed.sorted { $0.name < $1.name },
            unchanged: unchanged.sorted { $0.name < $1.name },
            keyChanged: keyChanged.sorted { $0.name < $1.name },
            capabilityKeyChanged: capabilityKeyChanged.sorted { $0.name < $1.name },
            relaysAdded: relaysAdded.sorted { $0.name < $1.name },
            relaysRemoved: relaysRemoved.sorted { $0.name < $1.name },
            relayChanged: relayChanged.sorted { $0.name < $1.name })
    }
}
