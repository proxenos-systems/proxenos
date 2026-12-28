// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The review's last holders (owed t9/51) against a plain list of every signed
// membership: short random sequences of requests over a few keys, so that the
// same ones come back again and again, in both roles.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private typealias Diff = MembershipDiff
private typealias Holder = MembershipDiff.Holder
private typealias Slot = MembershipDiff.KeySlot

/// The same sequence from the same seed on every run (SplitMix64).
private struct Seeded: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}

private let pool: [String] = (1...6).map { seed in
    try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: seed, count: 32))
        .publicKey.rawRepresentation.hexString
}

extension CeremonyRequest.Member {
    fileprivate func value(_ slot: Slot) -> String? {
        slot == .endpoint ? endpointIDHex : capabilityPubkeyHex
    }
}

/// What a person would find who keeps every signed list and reads them from
/// the newest back: the first list with the value in that role names the
/// holder, and the list after it, or the request, says what became of it.
private struct SignedLists {
    var lists: [[CeremonyRequest.Member]] = []

    func holder(
        of value: String, in slot: Slot, request: CeremonyRequest
    ) -> (uuid: String, standing: Holder.Standing, key: String?)? {
        for (index, list) in lists.enumerated().reversed() {
            guard let member = list.first(where: { $0.value(slot) == value }) else { continue }
            let standing: Holder.Standing
            if index + 1 < lists.count {
                standing =
                    lists[index + 1].contains { $0.name == member.name }
                    ? .changedEarlier : .removedEarlier
            } else if request.existing.contains(where: { $0.uuid == member.name }) {
                standing = .changedHere
            } else {
                standing = .removedHere
            }
            return (member.name, standing, member.capabilityPubkeyHex)
        }
        return nil
    }
}

/// One thing a review says of a value: who held it, in which role, and what
/// became of it there.
private struct Said: Equatable {
    let uuid: String
    let standing: Holder.Standing
    let slot: Slot

    init(_ uuid: String, _ standing: Holder.Standing, _ slot: Slot) {
        (self.uuid, self.standing, self.slot) = (uuid, standing, slot)
    }
    init(_ holder: Holder) { self.init(holder.uuid, holder.standing, holder.slot) }
    init(_ expected: (slot: Slot, found: (uuid: String, standing: Holder.Standing, key: String?))) {
        self.init(expected.found.uuid, expected.found.standing, expected.slot)
    }
}

@MainActor
struct LastHolderSequences {
    /// A random request over the members of `baseline`: some leave, some
    /// change, some come, a third of these with a pair that was signed before.
    /// A member never drops its key, which the app refuses. `turning`: most
    /// members without a key move and take the endpoint they leave as their
    /// key, and an endpoint that had no key beside it comes back with one.
    private static func request(
        _ baseline: Baseline, _ signed: SignedLists, _ random: inout Seeded, turning: Bool
    ) -> CeremonyRequest {
        let earlier = signed.lists.flatMap { $0 }
        func chance(_ percent: Int) -> Bool { Int.random(in: 0..<100, using: &random) < percent }
        func any() -> String { pool.randomElement(using: &random)! }
        var existing: [CeremonyRequest.Existing] = []
        for member in baseline.members where !chance(20) {
            var endpoint = chance(25) ? any() : member.endpointIDHex
            var key = chance(25) ? any() : member.capabilityPubkeyHex
            if turning, member.capabilityPubkeyHex == nil, chance(80) {
                (endpoint, key) = (any(), member.endpointIDHex)
            }
            existing.append(
                .init(uuid: member.name, endpointIDHex: endpoint, capabilityPubkeyHex: key))
        }
        var new: [CeremonyRequest.New] = []
        for _ in 0..<Int.random(in: 0...2, using: &random) {
            if chance(33), let back = earlier.randomElement(using: &random) {
                new.append(
                    .init(
                        endpointIDHex: back.endpointIDHex,
                        capabilityPubkeyHex: back.capabilityPubkeyHex ?? (turning ? any() : nil)))
            } else {
                new.append(
                    .init(endpointIDHex: any(), capabilityPubkeyHex: chance(75) ? any() : nil))
            }
        }
        return .init(
            version: 5, ceremonyID: "epoch-\(baseline.lastSignedEpoch + 1)",
            installedEpoch: baseline.lastSignedEpoch, existing: existing, new: new, relays: [])
    }

    private static func diff(_ baseline: Baseline, _ request: CeremonyRequest) -> Diff {
        .compute(
            baseline: baseline.members, baselinePetnames: baseline.petnames,
            baselineTombstones: baseline.tombstones, baselineRelays: baseline.relays,
            keys: baseline.keys, existing: request.existing, new: request.new,
            requestedRelays: request.relays)
    }

    /// Every last holder in either role is named, with what became of it, and
    /// nobody else is; a re-enrollment is one only when nobody else is named;
    /// and what is said of a changed key is true of the pair last held.
    @Test func everyLastHolderIsNamed() throws {
        let seen = try Self.seen(in: 200, seed: 51, turning: false)
        // The sequences reach what they are for.
        for kind in [
            "removedHere", "changedHere", "removedEarlier", "changedEarlier", "two holders",
            "itself", "re-enrollment", "nobody", "key kept", "key changed", "another key holder",
            "key held apart",
        ] {
            #expect(seen[kind, default: 0] >= 20, "\(kind): \(seen)")
        }
    }

    /// The same, with members that turn their endpoint into their key: the
    /// words for an added key stand beside a line that names that key.
    @Test func anAddedKeyIsToldOfThisEndpointOnly() throws {
        let seen = try Self.seen(in: 600, seed: 52, turning: true)
        #expect(seen["no key beside its key", default: 0] >= 20, "\(seen)")
    }

    private static func seen(
        in sequences: Int, seed: UInt64, turning: Bool
    ) throws -> [String: Int] {
        var random = Seeded(state: seed)
        var seen: [String: Int] = [:]
        for sequence in 0..<sequences {
            let store = InMemoryBaselineStore(
                baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
            let signer = SoftwareSigner()
            var signed = SignedLists()
            var steps = 0
            for _ in 0..<60 where steps < 7 {
                let baseline = store.baseline!
                let made = Self.request(baseline, signed, &random, turning: turning)
                // The file's own rules refuse a value given to two members.
                guard let bytes = try? JSONEncoder().encode(made),
                    let request = try? JSONDecoder().decode(CeremonyRequest.self, from: bytes)
                else { continue }
                steps += 1
                let diff = Self.diff(baseline, request)
                try Self.check(diff, signed, request, "\(sequence).\(steps)", &seen)
                let reversed = CeremonyRequest(
                    version: 5, ceremonyID: request.ceremonyID,
                    installedEpoch: request.installedEpoch,
                    existing: request.existing.reversed(), new: request.new.reversed(),
                    relays: [])
                try Self.check(
                    Self.diff(baseline, reversed), signed, reversed,
                    "\(sequence).\(steps) reversed", &seen)
                _ = try CeremonyEngine.sign(request: request, signer: signer, store: store)
                signed.lists.append(store.baseline!.members)
            }
        }
        return seen
    }

    private static func check(
        _ diff: Diff, _ signed: SignedLists, _ request: CeremonyRequest, _ at: String,
        _ seen: inout [String: Int]
    ) throws {
        typealias Found = (uuid: String, standing: Holder.Standing, key: String?)
        func expected(_ value: String, _ slot: Slot) -> [(slot: Slot, found: Found)] {
            let slots: [Slot] =
                slot == .endpoint ? [.endpoint, .capabilityKey] : [.capabilityKey, .endpoint]
            return slots.compactMap { role in
                signed.holder(of: value, in: role, request: request).map { (role, $0) }
            }
        }
        func same(_ holders: [Holder], _ expected: [(slot: Slot, found: Found)]) -> Bool {
            holders.map(\.uuid) == expected.map(\.found.uuid)
                && holders.map(\.standing) == expected.map(\.found.standing)
                && holders.map(\.slot) == expected.map(\.slot)
        }
        func count(_ expected: [(slot: Slot, found: Found)], of uuid: String?) {
            for (_, found) in expected { seen["\(found.standing)", default: 0] += 1 }
            if expected.count == 2 { seen["two holders", default: 0] += 1 }
            if expected.isEmpty { seen["nobody", default: 0] += 1 }
            if expected.contains(where: { $0.found.uuid == uuid }) { seen["itself", default: 0] += 1 }
        }
        for change in diff.keyChanged {
            let expected = expected(change.newEndpointIDHex, .endpoint)
            #expect(same(change.holders, expected), "\(at) endpoint of \(change.uuid)")
            count(expected, of: change.uuid)
        }
        for change in diff.capabilityKeyChanged {
            let expected = expected(change.newCapabilityPubkeyHex, .capabilityKey)
            #expect(same(change.holders, expected), "\(at) key of \(change.uuid)")
            count(expected, of: change.uuid)
        }
        #expect(diff.newMembers.count == request.new.count)
        for row in diff.newMembers {
            let endpoint = expected(row.endpointIDHex, .endpoint)
            let key = row.capabilityPubkeyHex.map { expected($0, .capabilityKey) } ?? []
            count(endpoint, of: nil)
            count(key, of: nil)
            let last = endpoint.first.flatMap { $0.slot == .endpoint ? $0.found : nil }
            let samePair = last != nil && last!.key == row.capabilityPubkeyHex
            let others = Set((endpoint + key).map(\.found.uuid)).subtracting([last?.uuid])
            let otherKeyHolder = key.contains { $0.found.uuid != last?.uuid }
            // The endpoint's last holder had this very key too, but not with
            // the endpoint when it gave that up.
            let heldApart =
                !samePair && key.contains { $0.slot == .capabilityKey && $0.found.uuid == last?.uuid }

            let returns = samePair && last!.standing == .removedHere && others.isEmpty
            #expect(row.continuityOfUUID == (returns ? last!.uuid : nil), "\(at) heading")
            let left = last?.standing == .removedHere || last?.standing == .removedEarlier
            #expect(row.readd?.uuid == (left && !returns ? last?.uuid : nil), "\(at) re-add")

            // Everything the row says, in its lines or in the words "same keys"
            // and "key unchanged", is what the lists say: all of it, and once.
            var saidEndpoint = row.endpointHolders.map(Said.init)
            var saidKey = row.capabilityKeyHolders.map(Said.init)
            if let uuid = row.continuityOfUUID {
                saidEndpoint.insert(.init(uuid, .removedHere, .endpoint), at: 0)
                if row.capabilityPubkeyHex != nil {
                    saidKey.insert(.init(uuid, .removedHere, .capabilityKey), at: 0)
                }
            } else if row.keyChange == .unchanged, let first = row.endpointHolders.first {
                saidKey.insert(.init(first.uuid, first.standing, .capabilityKey), at: 0)
            }
            #expect(saidEndpoint == endpoint.map(Said.init), "\(at) new endpoint")
            // One member's key can have a line of its own beside "key unchanged":
            // the pair is an older one, and the member kept the key for longer.
            if row.keyChange == .unchanged, saidKey.first != key.first.map(Said.init) {
                saidKey.removeFirst()
                seen["key kept for longer", default: 0] += 1
            }
            #expect(saidKey == key.map(Said.init), "\(at) new key")

            let change: ReaddKeyChange?
            switch (last?.key, row.capabilityPubkeyHex) {
            case _ where last == nil || returns || otherKeyHolder || heldApart: change = nil
            case (nil, nil): change = nil
            case (nil, .some): change = .added
            case (.some, nil): change = .dropped
            case (let old?, let new?): change = old == new ? .unchanged : .replaced
            }
            #expect(row.keyChange == change, "\(at) key change")
            if returns { seen["re-enrollment", default: 0] += 1 }
            if change == .unchanged { seen["key kept", default: 0] += 1 }
            if change != nil, change != .unchanged { seen["key changed", default: 0] += 1 }
            if last != nil, otherKeyHolder { seen["another key holder", default: 0] += 1 }
            if heldApart { seen["key held apart", default: 0] += 1 }

            // What the lines say of a member without a key is said of its time
            // with this endpoint, and is true of every signed list: it can have
            // taken a key since, this endpoint itself too.
            let lines =
                row.endpointHolders.map {
                    NewMemberCopy.holderLine(
                        $0.uuid, $0, in: .endpoint, key: $0.slot == .endpoint ? row.keyChange : nil)
                }
                + row.capabilityKeyHolders.map {
                    NewMemberCopy.holderLine($0.uuid, $0, in: .capabilityKey)
                }
            for line in lines where line.contains("held no capability key") {
                #expect(line.contains("held no capability key with this endpoint."), "\(at) \(line)")
                let member = try #require(last?.uuid)
                #expect(
                    !signed.lists.joined().contains {
                        $0.name == member && $0.endpointIDHex == row.endpointIDHex
                            && $0.capabilityPubkeyHex != nil
                    }, "\(at) \(line)")
                if (row.endpointHolders + row.capabilityKeyHolders).contains(where: {
                    $0.uuid == member && $0.slot == .capabilityKey
                }) {
                    seen["no key beside its key", default: 0] += 1
                }
            }
        }
        // The history covers every signing here.
        #expect(diff.recordGap == nil, "\(at) gap")
    }
}
