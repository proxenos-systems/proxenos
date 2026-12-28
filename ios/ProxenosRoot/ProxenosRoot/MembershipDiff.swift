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
///   (endpoint, capability-key) pair equals a REMOVED baseline member's,
///   with no other member named for either key, renders as a re-enrollment
///   beside that removal (seats keep their
///   keys across the transition ceremony, so all its rows read as
///   re-enrollments and an interloper's foreign keys are structurally
///   visible as a loud genuine addition);
/// - **the last holder** (owed t9/51): an endpoint or capability key that
///   a new entry carries, or that a member changes to, names the member that
///   last held it as an endpoint and the one that last held it as a
///   capability key: one in the baseline, else the newest in the key
///   history. A warning, never a refusal;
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
        /// Who held the new endpoint, `uuid` itself for its own old one.
        var holders: [Holder] = []
    }

    enum KeySlot: Equatable {
        case endpoint, capabilityKey
    }

    /// The member that last held a value an entry carries.
    struct Holder: Equatable {
        /// What became of the value: a member gives it up by its removal or by
        /// a change, in this request or in one signed earlier. None keeps it: a
        /// request that gives one value to two members does not decode.
        enum Standing: Equatable {
            case removedHere, changedHere, removedEarlier, changedEarlier
        }
        let uuid: String
        /// The tombstone's name for a member removed earlier; else nil, and
        /// the petname map names it.
        let lastPetname: String?
        let standing: Standing
        /// The slot it held the value in.
        let slot: KeySlot
    }

    /// Why the lack of a named holder proves less than it seems.
    enum RecordGap: Equatable {
        /// This phone has no record, so no member list. A new root has one,
        /// empty, from the start.
        case noMemberList
        /// The key history starts at this epoch.
        case before(UInt64)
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
        /// Who held the new key, `uuid` itself for its own old one.
        var holders: [Holder] = []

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
        /// loud genuine addition, or one whose holders are named below.
        let continuityOfUUID: String?
        /// Who last held the endpoint. Beside `continuityOfUUID` only who held
        /// it as a capability key.
        let endpointHolders: [Holder]
        /// The capability key compared with the one that the last holder of
        /// the endpoint held together with it. nil when neither has a key, and
        /// when the key's own lookup names another member, or this one in the
        /// same role although the two keys differ.
        let keyChange: ReaddKeyChange?
        /// Who last held the capability key, unless the two above say it.
        let capabilityKeyHolders: [Holder]
        /// The live member or tombstone already bearing the proposed
        /// petname — a flag, never a refusal.
        let petnameCollision: PriorBearer?

        var id: Int { index }

        /// The removed member whose endpoint this entry brings back.
        var readd: Holder? {
            guard let holder = endpointHolders.first, holder.slot == .endpoint,
                holder.standing == .removedHere || holder.standing == .removedEarlier
            else { return nil }
            return holder
        }
    }

    let newMembers: [NewRow]
    let removed: [CeremonyRequest.Member]
    let unchanged: [CeremonyRequest.Member]
    let keyChanged: [KeyChange]
    let capabilityKeyChanged: [CapabilityKeyChange]
    let relaysAdded: [CeremonyRequest.Relay]
    let relaysRemoved: [CeremonyRequest.Relay]
    let relayChanged: [RelayChange]
    /// Set when a new or changed key has no named holder and the record
    /// cannot show that there was none.
    let recordGap: RecordGap?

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
        keys: Baseline.KeyHistory?,
        existing: [CeremonyRequest.Existing],
        new: [CeremonyRequest.New],
        requestedRelays: [CeremonyRequest.Relay]
    ) -> MembershipDiff {
        let baseByUUID = Dictionary(
            baseline.map { ($0.name, $0) },
            uniquingKeysWith: { _, last in last })

        // The last holder of each value in each slot: the key history in the
        // order of its signings, then the current members, a later one in the
        // place of an earlier one. In one signing a value has one holder per
        // slot: the order inside a request changes nothing.
        let tombstones = baselineTombstones ?? []
        let retired = Dictionary(
            tombstones.map { ($0.uuid, $0) }, uniquingKeysWith: { _, last in last })
        let staying = Set(existing.map(\.uuid))
        typealias Held = (entry: Baseline.KeyHistory.Entry, isCurrent: Bool)
        var newest: [KeySlot: [String: Held]] = [.endpoint: [:], .capabilityKey: [:]]
        var lastEpoch: [String: UInt64] = [:]
        func hold(_ entry: Baseline.KeyHistory.Entry, isCurrent: Bool) {
            newest[.endpoint]?[entry.endpointIDHex.lowercased()] = (entry, isCurrent)
            if let key = entry.capabilityPubkeyHex?.lowercased() {
                newest[.capabilityKey]?[key] = (entry, isCurrent)
            }
        }
        for entry in keys?.entries ?? [] {
            hold(entry, isCurrent: false)
            lastEpoch[entry.uuid] = entry.epoch
        }
        for member in baseline {
            // No signing took this one away: its epoch is never read.
            hold(
                .init(
                    epoch: 0, uuid: member.name, endpointIDHex: member.endpointIDHex,
                    capabilityPubkeyHex: member.capabilityPubkeyHex), isCurrent: true)
        }
        let gap: RecordGap?
        if let keys {
            gap = keys.sinceEpoch > 1 ? .before(keys.sinceEpoch) : nil
        } else {
            gap = .noMemberList
        }
        var recordGap: RecordGap?
        func lastHolders(
            of value: String, in slot: KeySlot
        ) -> [(holder: Holder, capabilityPubkeyHex: String?)] {
            let value = value.lowercased()
            let slots: [KeySlot] =
                slot == .endpoint ? [.endpoint, .capabilityKey] : [.capabilityKey, .endpoint]
            let found = slots.compactMap {
                slot -> (holder: Holder, capabilityPubkeyHex: String?)? in
                guard let (last, isCurrent) = newest[slot]?[value] else { return nil }
                let tombstone = retired[last.uuid]
                let standing: Holder.Standing
                if !isCurrent {
                    // A removal is a member's last entry: an older one is a change.
                    let left = lastEpoch[last.uuid] == last.epoch
                    standing = tombstone != nil && left ? .removedEarlier : .changedEarlier
                } else {
                    standing = staying.contains(last.uuid) ? .changedHere : .removedHere
                }
                return (
                    Holder(
                        uuid: last.uuid, lastPetname: tombstone?.lastPetname, standing: standing,
                        slot: slot),
                    last.capabilityPubkeyHex
                )
            }
            if found.isEmpty { recordGap = gap }
            return found
        }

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
                        newEndpointIDHex: member.endpointIDHex,
                        holders: lastHolders(of: member.endpointIDHex, in: .endpoint)
                            .map(\.holder)))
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
                        newCapabilityPubkeyHex: newKey,
                        holders: lastHolders(of: newKey, in: .capabilityKey).map(\.holder)))
            }
            if !endpointChanged && !capabilityChanged {
                unchanged.append(prior)
            }
        }
        let removed = baseline.filter { !staying.contains($0.name) }

        // The v4 addition rows: who last held each key the entry carries (12b
        // and t9/51), and the petname-collision flag vs live petnames then
        // tombstones (d17; live wins the naming when both would match).
        let petnames = baselinePetnames ?? [:]
        let newMembers = new.enumerated().map { index, member -> NewRow in
            let endpoint = lastHolders(of: member.endpointIDHex, in: .endpoint)
            var key =
                member.capabilityPubkeyHex.map {
                    lastHolders(of: $0, in: .capabilityKey).map(\.holder)
                } ?? []
            var continuity: String?
            var change: ReaddKeyChange?
            if let last = endpoint.first, last.holder.slot == .endpoint {
                let samePair =
                    last.capabilityPubkeyHex?.lowercased()
                    == member.capabilityPubkeyHex?.lowercased()
                func another(_ holder: Holder) -> Bool { holder.uuid != last.holder.uuid }
                if !key.contains(where: another) {
                    // The same member held the new key too, at another time: its own line says
                    // so, and "added" or "replaced" would contradict it.
                    if samePair || !key.contains(where: { $0.slot == .capabilityKey }) {
                        change = keyChange(
                            from: last.capabilityPubkeyHex, to: member.capabilityPubkeyHex)
                    }
                    if samePair {
                        // The endpoint's line, or the re-enrollment, says this
                        // one; every other holder keeps its own line.
                        key.removeAll {
                            $0.slot == .capabilityKey && $0.standing == last.holder.standing
                        }
                        if last.holder.standing == .removedHere,
                            !endpoint.map(\.holder).contains(where: another)
                        {
                            continuity = last.holder.uuid
                        }
                    }
                }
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
                endpointHolders: endpoint.map(\.holder).filter {
                    continuity == nil || $0.slot != .endpoint
                },
                keyChange: continuity == nil ? change : nil,
                capabilityKeyHolders: key,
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
            relayChanged: relayChanged.sorted { $0.name < $1.name },
            recordGap: recordGap)
    }

    /// How a returning endpoint's capability key compares with the one its
    /// last holder had. nil is no key; two of them have nothing to compare.
    private static func keyChange(from old: String?, to new: String?) -> ReaddKeyChange? {
        switch (old?.lowercased(), new?.lowercased()) {
        case let (old?, new?): return old == new ? .unchanged : .replaced
        case (.some, nil): return .dropped
        case (nil, .some): return .added
        case (nil, nil): return nil
        }
    }
}
