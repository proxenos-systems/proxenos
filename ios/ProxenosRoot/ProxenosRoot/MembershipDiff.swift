// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The membership diff the operator approves (byzantion/2.3; v4 as of
/// gortyn/1.1 — ADR 0030): requested membership vs the phone's OWN
/// baseline — never request-supplied context. Pure and UI-independent;
/// keyed by device UUID (a member re-appearing under new keys is a key
/// change, shown as such rather than hidden inside an add/remove pair).
///
/// v4 rows split with the request: `existing` entries diff against the
/// baseline by uuid (unchanged / key change / capability change);
/// baseline members absent from `existing` are REMOVALS; `new` entries
/// are additions carrying two gortyn/1.1 renderings —
///
/// - **key-continuity** (session-B decision 12b): a `new` member whose
///   (endpoint, capability-key) pair equals a REMOVED baseline member's
///   renders as a re-enrollment beside that removal (seats keep their
///   keys across the transition ceremony, so all its rows read as
///   re-enrollments and an interloper's foreign keys are structurally
///   visible as a loud genuine addition);
/// - **the re-add** (owed t9/51): a `new` member on the endpoint of a
///   removed one, without being its re-enrollment, names that member and
///   how the capability key changed, whether this request removes it or
///   one signed earlier did;
/// - **the petname-collision flag** (decision 17): a proposed petname
///   already borne by a live member or a tombstone is FLAGGED naming the
///   prior bearer — never a uniqueness refusal (`odin-old` beside `odin`
///   is legitimate; the proposal stays editable).
///
/// Since byzantion/3.3, members carry a second key slot: capability-key
/// changes are their OWN category, distinct from membership change AND
/// from endpoint-key change. Since byzantion/5.2, relay-ceiling changes
/// are their own categories too (added/removed/changed, keyed by relay
/// name); a `nil` baseline relay set diffs as all-additions.
struct MembershipDiff: Equatable {
    struct KeyChange: Equatable {
        let uuid: String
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
        let uuid: String
        /// nil = the baseline recorded no capability key for this member
        /// (every pre-3.3 baseline): the entry is a key ADDITION, not a
        /// change — presented as such.
        let oldCapabilityPubkeyHex: String?
        let newCapabilityPubkeyHex: String

        var isAddition: Bool { oldCapabilityPubkeyHex == nil }
    }

    /// The prior bearer a colliding petname proposal is flagged with
    /// (decision 17): named by petname + uuid so the row can render the
    /// fragment and confirmation words.
    struct PriorBearer: Equatable {
        let petname: String
        let uuid: String
        let isTombstone: Bool
    }

    /// The removed member whose endpoint a `new` entry brings back.
    struct Readd: Equatable {
        let uuid: String
        /// The tombstone's name for a member removed earlier; nil for one
        /// this request removes, which the petname map still names.
        let lastPetname: String?
        /// Removed by a request signed before this one.
        let removedEarlier: Bool
        let keyChange: ReaddKeyChange
    }

    /// One `new` member's row. The allocated uuid is NOT here — the diff
    /// is pure over the request + baseline; the model allocates at import
    /// and the view renders the allocation beside this row.
    struct NewRow: Equatable, Identifiable {
        let index: Int
        let proposedPetname: String?
        let endpointIDHex: String
        let capabilityPubkeyHex: String?
        /// The removed baseline member whose key pair this entry carries —
        /// the re-enrollment continuity marker. `nil` = foreign keys: a
        /// loud genuine addition, or a re-add (`readd`).
        let continuityOfUUID: String?
        /// Set when only the endpoint is a removed member's, or when the
        /// member was removed earlier. Never beside `continuityOfUUID`.
        let readd: Readd?
        /// The live member or tombstone already bearing the proposed
        /// petname — a flag, never a refusal.
        let petnameCollision: PriorBearer?

        var id: Int { index }
    }

    let newMembers: [NewRow]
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
        !(newMembers.isEmpty && removed.isEmpty && keyChanged.isEmpty
            && capabilityKeyChanged.isEmpty && relaysAdded.isEmpty
            && relaysRemoved.isEmpty && relayChanged.isEmpty)
    }

    static func compute(
        baseline: [CeremonyRequest.Member],
        baselinePetnames: [String: String]?,
        baselineTombstones: [Baseline.Tombstone]?,
        baselineRelays: [CeremonyRequest.Relay]?,
        existing: [CeremonyRequest.Existing],
        new: [CeremonyRequest.New],
        requestedRelays: [CeremonyRequest.Relay]
    ) -> MembershipDiff {
        let baseByUUID = Dictionary(
            baseline.map { ($0.name, $0) },
            uniquingKeysWith: { _, last in last })

        var unchanged: [CeremonyRequest.Member] = []
        var keyChanged: [KeyChange] = []
        var capabilityKeyChanged: [CapabilityKeyChange] = []
        for member in existing {
            // An existing entry not in the baseline is an engine REFUSAL
            // (surfaced by preflight, sign disabled) — never a diff row it
            // could hide inside.
            guard let prior = baseByUUID[member.uuid] else { continue }
            let endpointChanged =
                prior.endpointIDHex.lowercased() != member.endpointIDHex.lowercased()
            if endpointChanged {
                keyChanged.append(
                    KeyChange(
                        uuid: member.uuid,
                        oldEndpointIDHex: prior.endpointIDHex,
                        newEndpointIDHex: member.endpointIDHex))
            }
            let capabilityChanged =
                member.capabilityPubkeyHex != nil
                && prior.capabilityPubkeyHex?.lowercased()
                    != member.capabilityPubkeyHex?.lowercased()
            if capabilityChanged, let newKey = member.capabilityPubkeyHex {
                capabilityKeyChanged.append(
                    CapabilityKeyChange(
                        uuid: member.uuid,
                        oldCapabilityPubkeyHex: prior.capabilityPubkeyHex,
                        newCapabilityPubkeyHex: newKey))
            }
            if !endpointChanged && !capabilityChanged {
                unchanged.append(prior)
            }
        }
        let carriedUUIDs = Set(existing.map(\.uuid))
        let removed = baseline.filter { !carriedUUIDs.contains($0.name) }

        // The v4 addition rows: the removed member whose endpoint the entry
        // carries (12b and t9/51), and the petname-collision flag vs live
        // petnames then tombstones (d17; live wins the naming when both
        // would match).
        let petnames = baselinePetnames ?? [:]
        let tombstones = baselineTombstones ?? []
        let newMembers = new.enumerated().map { index, member -> NewRow in
            let endpoint = member.endpointIDHex.lowercased()
            var continuity: String?
            var readd: Readd?
            if let prior = removed.first(where: {
                $0.endpointIDHex.lowercased() == endpoint
            }) {
                let change = keyChange(
                    from: prior.capabilityPubkeyHex, to: member.capabilityPubkeyHex)
                if change == .unchanged {
                    continuity = prior.name
                } else {
                    readd = Readd(
                        uuid: prior.name, lastPetname: nil, removedEarlier: false,
                        keyChange: change)
                }
            } else if let prior = tombstones.last(where: {
                // The last one: a machine can be removed more than once, and
                // the key changed from what it held at its last removal.
                $0.endpointIDHex?.lowercased() == endpoint
            }) {
                readd = Readd(
                    uuid: prior.uuid, lastPetname: prior.lastPetname, removedEarlier: true,
                    keyChange: keyChange(
                        from: prior.capabilityPubkeyHex, to: member.capabilityPubkeyHex))
            }
            var collision: PriorBearer?
            if let proposed = member.proposedPetname {
                if let live = petnames.first(where: { $0.value == proposed }) {
                    collision = PriorBearer(
                        petname: live.value, uuid: live.key, isTombstone: false)
                } else if let tombstone = tombstones.first(where: {
                    $0.lastPetname == proposed
                }) {
                    collision = PriorBearer(
                        petname: proposed, uuid: tombstone.uuid, isTombstone: true)
                }
            }
            return NewRow(
                index: index,
                proposedPetname: member.proposedPetname,
                endpointIDHex: member.endpointIDHex,
                capabilityPubkeyHex: member.capabilityPubkeyHex,
                continuityOfUUID: continuity,
                readd: readd,
                petnameCollision: collision)
        }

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
            newMembers: newMembers,
            removed: removed.sorted { $0.name < $1.name },
            unchanged: unchanged.sorted { $0.name < $1.name },
            keyChanged: keyChanged.sorted { $0.uuid < $1.uuid },
            capabilityKeyChanged: capabilityKeyChanged.sorted { $0.uuid < $1.uuid },
            relaysAdded: relaysAdded.sorted { $0.name < $1.name },
            relaysRemoved: relaysRemoved.sorted { $0.name < $1.name },
            relayChanged: relayChanged.sorted { $0.name < $1.name })
    }

    /// How a returning endpoint's capability key compares with the one the
    /// removed member held. nil is no key.
    private static func keyChange(from old: String?, to new: String?) -> ReaddKeyChange {
        switch (old?.lowercased(), new?.lowercased()) {
        case let (old?, new?): return old == new ? .unchanged : .replaced
        case (.some, nil): return .dropped
        case (nil, .some): return .added
        case (nil, nil): return .unchanged
        }
    }
}
