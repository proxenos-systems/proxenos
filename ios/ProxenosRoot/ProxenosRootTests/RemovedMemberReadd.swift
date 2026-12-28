// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// A machine that one signed request removes and a later request brings back
// (owed t9/51), and what the phone's key history holds for that: signing
// records what each member gives up, and the review of every later request
// compares each new or changed key with it.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

/// A capability key the certificate crate accepts, from a one-byte seed.
private func key(_ seed: UInt8) -> String {
    try! Curve25519.Signing.PrivateKey(rawRepresentation: Data(repeating: seed, count: 32))
        .publicKey.rawRepresentation.hexString
}

private let seat = fixtureUUID("seat")
private let laptop = fixtureUUID("laptop")
private let seatEndpoint = String(repeating: "5e", count: 32)
private let laptopEndpoint = String(repeating: "ab", count: 32)

/// A phone at epoch 3 whose mesh is a seat and a laptop, and what it signs.
@MainActor
private final class Rig {
    let store: InMemoryBaselineStore
    private let signer = SoftwareSigner()

    init(laptopKey: String?) {
        store = InMemoryBaselineStore(
            baseline: Baseline(
                lastSignedEpoch: 3,
                members: [
                    .init(name: seat, endpointIDHex: seatEndpoint, capabilityPubkeyHex: key(1)),
                    .init(
                        name: laptop, endpointIDHex: laptopEndpoint,
                        capabilityPubkeyHex: laptopKey),
                ],
                signedRequestDigests: [:], petnames: [seat: "studio", laptop: "odin"]))
    }

    /// A request that keeps every member but those named, and adds `new`.
    func request(
        removing removed: [String] = [], adding new: [CeremonyRequest.New] = []
    ) -> CeremonyRequest {
        let baseline = store.baseline!
        return CeremonyRequest(
            version: 5, ceremonyID: "epoch-\(baseline.lastSignedEpoch + 1)",
            installedEpoch: baseline.lastSignedEpoch,
            existing: baseline.members.filter { !removed.contains($0.name) }.map {
                .init(
                    uuid: $0.name, endpointIDHex: $0.endpointIDHex,
                    capabilityPubkeyHex: $0.capabilityPubkeyHex)
            },
            new: new, relays: [])
    }

    func sign(_ request: CeremonyRequest, as uuids: [String] = [], named: [String?]? = nil) throws {
        _ = try CeremonyEngine.sign(
            request: request, signer: signer, store: store, allocatedNewUUIDs: uuids,
            newMemberPetnames: named ?? uuids.map { _ in nil })
    }

    /// The first signing after the record is lost.
    func signAfterLoss(_ request: CeremonyRequest, lastEpoch: UInt64) throws {
        _ = try CeremonyEngine.sign(
            request: request, signer: signer, store: store, confirmedLastSignedEpoch: lastEpoch,
            confirmedLastSignedGrantSeq: 0)
    }

    /// The screen's model with `request` imported.
    func review(_ request: CeremonyRequest) throws -> CeremonyModel {
        let model = CeremonyModel(
            store: store, files: SignedFiles.temporary(),
            root: RootKey(stored: { _ in self.signer }, loadOrCreate: { _ in self.signer }))
        try model.review(request)
        #expect(model.preflightRefusals.isEmpty)
        return model
    }
}

private func back(_ capability: String?, endpoint: String = laptopEndpoint) -> CeremonyRequest.New {
    .init(endpointIDHex: endpoint, capabilityPubkeyHex: capability)
}

@MainActor
struct RemovedMemberReadd {
    /// Signing records what a removed member held, and what one that changes
    /// its endpoint or key held before; a renewal and a first key record
    /// nothing. The tombstone holds the uuid and the name.
    @Test func signingRecordsWhatMembersGiveUp() throws {
        let rig = Rig(laptopKey: nil)
        func sign(_ endpoint: String, _ capability: String?) throws {
            var request = rig.request()
            request = CeremonyRequest(
                version: 5, ceremonyID: request.ceremonyID,
                installedEpoch: request.installedEpoch,
                existing: request.existing.map {
                    $0.uuid == laptop
                        ? .init(
                            uuid: laptop, endpointIDHex: endpoint, capabilityPubkeyHex: capability)
                        : $0
                }, new: [], relays: [])
            try rig.sign(request)
        }
        let other = String(repeating: "cd", count: 32)
        try sign(laptopEndpoint, nil)
        try sign(laptopEndpoint, key(2))
        #expect(rig.store.baseline?.keyHistory == .init(sinceEpoch: 4, entries: []))
        try sign(laptopEndpoint.uppercased(), key(2).uppercased())
        #expect(rig.store.baseline?.keyHistory?.entries == [])
        try sign(other, key(2))
        try sign(other, key(3))
        try rig.sign(rig.request(removing: [laptop]))
        #expect(
            rig.store.baseline?.keyHistory?.entries == [
                .init(
                    epoch: 7, uuid: laptop, endpointIDHex: laptopEndpoint,
                    capabilityPubkeyHex: key(2)),
                .init(epoch: 8, uuid: laptop, endpointIDHex: other, capabilityPubkeyHex: key(2)),
                .init(epoch: 9, uuid: laptop, endpointIDHex: other, capabilityPubkeyHex: key(3)),
            ])
        #expect(rig.store.baseline?.tombstones == [.init(uuid: laptop, lastPetname: "odin")])
    }

    /// One removal signed, then a request that brings the endpoint back: the
    /// row and the detail name the removed member and how the key changes,
    /// and the review says to check with the sender. The endpoint or the key
    /// in upper case is still the same one.
    @Test(arguments: [
        (key(2), nil, " · key dropped",
         " That member held a capability key; this one holds none, so the key is dropped."),
        (key(2), key(3), " · key replaced",
         " That member held a different capability key, so the key is replaced."),
        (nil, key(3), " · key added",
         " That member held no capability key with this endpoint. This machine holds one, so a "
            + "key is added."),
        (key(2), key(2).uppercased(), " · key unchanged", " Its capability key has not changed."),
        // Neither has a key, so there is nothing to compare.
        (nil, nil, "", ""),
    ] as [(String?, String?, String, String)])
    func aMachineRemovedEarlierIsNamed(
        held: String?, now: String?, short: String, full: String
    ) throws {
        let rig = Rig(laptopKey: held)
        try rig.sign(rig.request(removing: [laptop]))
        let model = try rig.review(
            rig.request(adding: [back(now, endpoint: laptopEndpoint.uppercased())]))

        let row = try #require(model.diff?.newMembers.first)
        let readd = try #require(row.readd)
        #expect(row.continuityOfUUID == nil)
        #expect(readd.uuid == laptop)
        #expect(readd.standing == .removedEarlier)
        #expect(model.displayName(readd) == "odin")
        #expect(
            ApprovalShortCopy.holderLine("odin", readd, in: .endpoint, key: row.keyChange)
                == "Same endpoint as odin, removed earlier\(short)")

        let change = ApprovalChange.newMember(row)
        #expect(change.checkWithSender)
        let detail = try #require(ChangeDetail(change, model: model))
        #expect(detail.action == "Re-add machine · endpoint matches odin")
        #expect(
            detail.explanations.prefix(2) == [
                "Re-added machine — endpoint matches a removed member",
                "Same endpoint as odin (…\(laptop.suffix(12))), which an earlier request "
                    + "removed.\(full)",
            ])
    }

    /// Removed twice with another key each time: the endpoint is told of its
    /// last holder, under that one's name. The older key names its own holder,
    /// and then nothing is said of a change.
    @Test func theLastRemovalCounts() throws {
        let rig = Rig(laptopKey: key(2))
        let second = fixtureUUID("second")
        try rig.sign(rig.request(removing: [laptop]))
        try rig.sign(rig.request(adding: [back(key(3))]), as: [second], named: ["thor"])
        try rig.sign(rig.request(removing: [second]))
        func row(_ capability: String) throws -> MembershipDiff.NewRow? {
            try rig.review(rig.request(adding: [back(capability)])).diff?.newMembers.first
        }
        let same = try #require(try row(key(3)))
        #expect(same.readd?.uuid == second)
        #expect(same.readd?.lastPetname == "thor")
        #expect(same.keyChange == .unchanged)
        #expect(try row(key(4))?.keyChange == .replaced)
        let older = try #require(try row(key(2)))
        #expect(older.readd?.uuid == second && older.keyChange == nil)
        #expect(older.capabilityKeyHolders.map(\.uuid) == [laptop])
    }

    /// A machine removed earlier, back since, and removed again by the very
    /// request that re-adds it: this request's removal is the one compared,
    /// so its own keys read as a re-enrollment.
    @Test func thisRequestsRemovalWins() throws {
        let rig = Rig(laptopKey: key(2))
        let second = fixtureUUID("second")
        try rig.sign(rig.request(removing: [laptop]))
        try rig.sign(rig.request(adding: [back(key(3))]), as: [second])

        let same = try #require(
            try rig.review(rig.request(removing: [second], adding: [back(key(3))]))
                .diff?.newMembers.first)
        #expect(same.continuityOfUUID == second)
        #expect(same.readd == nil)

        let dropped = try #require(
            try rig.review(rig.request(removing: [second], adding: [back(nil)]))
                .diff?.newMembers.first)
        #expect(dropped.continuityOfUUID == nil)
        #expect(
            dropped.readd
                == .init(
                    uuid: second, lastPetname: nil, standing: .removedHere, slot: .endpoint))
        #expect(dropped.keyChange == .dropped)
        #expect(!ApprovalChange.newMember(dropped).checkWithSender)
    }

    /// Once the machine is approved back it is a member like any other:
    /// later requests that keep it, alone or beside a new machine, warn of
    /// nothing.
    @Test func aMachineApprovedBackBringsNoFurtherWarning() throws {
        let rig = Rig(laptopKey: key(2))
        let second = fixtureUUID("second")
        try rig.sign(rig.request(removing: [laptop]))
        try rig.sign(rig.request(adding: [back(key(3))]), as: [second])

        let renewal = try rig.review(rig.request())
        #expect(renewal.diff?.hasChanges == false)
        #expect(ApprovalChange.list(renewal.diff, renewal.grantDiff).isEmpty)

        let other = String(repeating: "cd", count: 32)
        let adding = try rig.review(rig.request(adding: [back(key(4), endpoint: other)]))
        let changes = ApprovalChange.list(adding.diff, adding.grantDiff)
        #expect(changes.map(\.checkWithSender) == [false])
        #expect(adding.diff?.newMembers.first?.readd == nil)
    }

    /// A record with no key history, or one that starts late, names nobody it
    /// does not hold, and says from which epoch on it holds them. After the
    /// signing that starts it the epoch stays the same. A phone that signed
    /// its mesh from epoch 1 on says nothing.
    @Test func whatIsNotRecordedIsNotClaimed() throws {
        let rig = Rig(laptopKey: key(2))
        let full = "Keys that members gave up before epoch 4 are not in this phone's record, "
            + "so one of those would not be named here."
        func check(_ endpoint: String, _ expected: String?) throws {
            let model = try rig.review(rig.request(adding: [back(key(5), endpoint: endpoint)]))
            let row = try #require(model.diff?.newMembers.first)
            #expect(row.endpointHolders.isEmpty && row.capabilityKeyHolders.isEmpty)
            let detail = try #require(ChangeDetail(.newMember(row), model: model))
            #expect(
                detail.explanations == ["New machine — keys match no current member", expected]
                    .compactMap { $0 })
            #expect(
                model.diff?.recordGap.map(ApprovalShortCopy.gapLine)
                    == expected.map { _ in "Keys given up before epoch 4 are not on record" })
        }
        try check(String(repeating: "cd", count: 32), full)
        // A renewal compares no key, so it says nothing.
        #expect(try rig.review(rig.request()).diff?.recordGap == nil)
        try rig.sign(rig.request(removing: [laptop]))
        try check(String(repeating: "cd", count: 32), full)
        rig.store.baseline?.keyHistory = .init(sinceEpoch: 1, entries: [])
        try check(laptopEndpoint, nil)
    }

    /// A new root's record is empty from the start, so nothing is missing.
    @Test func aFirstRequestMissesNothing() throws {
        let rig = Rig(laptopKey: nil)
        rig.store.baseline = .init(lastSignedEpoch: 0, members: [], signedRequestDigests: [:])
        let model = try rig.review(rig.request(adding: [back(key(2))]))
        let row = try #require(model.diff?.newMembers.first)
        #expect(model.diff?.recordGap == nil)
        #expect(
            try #require(ChangeDetail(.newMember(row), model: model)).explanations
                == ["New machine — keys match no current member"])
    }

    /// With the records lost, the review does not say that a new machine's
    /// keys match no member: it has none to compare with.
    @Test(arguments: [true, false])
    func aLostRecordComparesNothing(anchorSurvives: Bool) throws {
        let rig = Rig(laptopKey: key(2))
        if anchorSurvives { rig.store.storedAnchor = .init(
            lastSignedEpoch: 3, signedRequestDigestKeys: [], tombstoneUUIDs: [laptop]) }
        rig.store.baseline = nil
        let request = CeremonyRequest(
            version: 5, ceremonyID: "reset", installedEpoch: 3, existing: [],
            new: [back(key(2))], relays: [])
        let model = try rig.review(request)
        let row = try #require(model.diff?.newMembers.first)
        #expect(model.diff?.recordGap == .noMemberList)
        #expect(
            try #require(ChangeDetail(.newMember(row), model: model)).explanations == [
                "New machine — this phone has no member list to compare its keys with"
            ])
    }

    /// The signing after a loss knows no member it leaves out, so the history
    /// starts with the next one, and the reviews say so.
    @Test(arguments: [true, false])
    func theHistoryStartsAfterTheRebuild(anchorSurvives: Bool) throws {
        let rig = Rig(laptopKey: key(2))
        if anchorSurvives { rig.store.storedAnchor = .init(
            lastSignedEpoch: 3, signedRequestDigestKeys: [], tombstoneUUIDs: []) }
        rig.store.baseline = nil
        let request = CeremonyRequest(
            version: 5, ceremonyID: "reset", installedEpoch: 3, existing: [],
            new: [back(key(1), endpoint: seatEndpoint)], relays: [])
        try rig.signAfterLoss(request, lastEpoch: 3)
        #expect(rig.store.baseline?.keyHistory == .init(sinceEpoch: 5, entries: []))
        #expect(
            try rig.review(rig.request(adding: [back(key(2))])).diff?.recordGap == .before(5))
        try rig.sign(rig.request(adding: [back(key(4))]), as: [fixtureUUID("second")])
        #expect(rig.store.baseline?.keyHistory == .init(sinceEpoch: 5, entries: []))
    }

    /// The last epoch there is has no next one: the signing is recorded all
    /// the same, and what it records is history, not a current member.
    @Test func theLastEpochIsRecorded() throws {
        let rig = Rig(laptopKey: key(2))
        rig.store.baseline = nil
        try rig.signAfterLoss(
            CeremonyRequest(
                version: 5, ceremonyID: "last", installedEpoch: 0, existing: [],
                new: [back(key(2))], relays: []), lastEpoch: .max - 1)
        #expect(rig.store.baseline?.lastSignedEpoch == .max)
        #expect(rig.store.baseline?.keyHistory == .init(sinceEpoch: .max, entries: []))

        let kept = Rig(laptopKey: key(2))
        kept.store.baseline?.lastSignedEpoch = .max - 1
        try kept.sign(kept.request(removing: [laptop]))
        let baseline = try #require(kept.store.baseline)
        let diff = MembershipDiff.compute(
            baseline: baseline.members, baselinePetnames: baseline.petnames,
            baselineTombstones: baseline.tombstones, baselineRelays: baseline.relays,
            keys: baseline.keys, existing: [], new: [back(key(2))], requestedRelays: [])
        #expect(diff.newMembers.first?.readd?.standing == .removedEarlier)
    }

    /// A phone whose first epoch is still to come has lost nothing.
    @Test func aConfirmedStartMissesNothing() throws {
        let rig = Rig(laptopKey: nil)
        rig.store.baseline = nil
        let request = CeremonyRequest(
            version: 5, ceremonyID: "first", installedEpoch: 0, existing: [],
            new: [back(key(2))], relays: [])
        try rig.signAfterLoss(request, lastEpoch: 0)
        #expect(rig.store.baseline?.keyHistory == .whole)
    }

    /// One change of both keys is one entry with the old pair, and an endpoint
    /// that changes together with a first key is one without a key.
    @Test(arguments: [key(2), nil])
    func aChangeOfBothIsOneEntry(held: String?) throws {
        let rig = Rig(laptopKey: held)
        let request = rig.request()
        try rig.sign(
            CeremonyRequest(
                version: 5, ceremonyID: "both", installedEpoch: 3,
                existing: request.existing.map {
                    $0.uuid == laptop
                        ? .init(
                            uuid: laptop, endpointIDHex: String(repeating: "cd", count: 32),
                            capabilityPubkeyHex: key(3))
                        : $0
                }, new: [], relays: []))
        #expect(
            rig.store.baseline?.keyHistory?.entries == [
                .init(
                    epoch: 4, uuid: laptop, endpointIDHex: laptopEndpoint,
                    capabilityPubkeyHex: held)
            ])
    }

    /// Two removed members of one name: a request with the endpoint of one and
    /// the key of the other shows on the row which is which.
    @Test func twoMembersOfOneNameAreToldApart() throws {
        let rig = Rig(laptopKey: key(2))
        let second = fixtureUUID("second")
        try rig.sign(rig.request(removing: [laptop]))
        let other = String(repeating: "cd", count: 32)
        try rig.sign(
            rig.request(adding: [back(key(3), endpoint: other)]), as: [second], named: ["odin"])
        try rig.sign(rig.request(removing: [second]))
        let model = try rig.review(rig.request(adding: [back(key(3))]))
        let row = try #require(model.diff?.newMembers.first)
        #expect(
            (row.endpointHolders + row.capabilityKeyHolders).map { model.displayName($0) }
                == [laptop, second].map { "odin (…\($0.suffix(12)))" })
    }

    /// A re-enrollment shows the end of the id when another member bears or
    /// bore the name, and only then.
    @Test(arguments: [("thor", ""), ("odin", " (…\(laptop.suffix(12)))")])
    func aReEnrollmentSaysWhichOfOneName(other: String, end: String) throws {
        let rig = Rig(laptopKey: key(2))
        try rig.sign(
            rig.request(adding: [back(key(3), endpoint: String(repeating: "cd", count: 32))]),
            as: [fixtureUUID("second")], named: [other])
        let model = try rig.review(rig.request(removing: [laptop], adding: [back(key(2))]))
        let row = try #require(model.diff?.newMembers.first)
        #expect(row.continuityOfUUID == laptop)
        let detail = try #require(ChangeDetail(.newMember(row), model: model))
        #expect(detail.action == "Re-enroll odin\(end) · same keys, new identity")
        #expect(
            detail.explanations == ["Re-enrollment of odin\(end) — same keys, fresh identity"])
    }

    /// Two members from before the ids, whose names end alike: each is named
    /// whole, removed here or earlier.
    @Test(arguments: [false, true])
    func aNameFromBeforeTheIDsStandsWhole(earlier: Bool) throws {
        let rig = Rig(laptopKey: key(2))
        let (east, west) = ("east-workstation1", "west-workstation1")
        let other = String(repeating: "cd", count: 32)
        rig.store.baseline?.members += [
            .init(name: east, endpointIDHex: other, capabilityPubkeyHex: key(3)),
            .init(
                name: west, endpointIDHex: String(repeating: "ef", count: 32),
                capabilityPubkeyHex: key(4)),
        ]
        if earlier { try rig.sign(rig.request(removing: [east, west])) }
        let model = try rig.review(
            rig.request(removing: [east, west], adding: [back(key(4), endpoint: other)]))
        let row = try #require(model.diff?.newMembers.first)
        #expect(
            (row.endpointHolders + row.capabilityKeyHolders).map {
                model.displayName($0, withID: true)
            } == [east, west])
    }

    /// With no name recorded, the end of the member's id stands in.
    @Test func anUnnamedMachineIsNamedByItsID() throws {
        let rig = Rig(laptopKey: key(2))
        rig.store.baseline?.petnames = [seat: "studio"]
        try rig.sign(rig.request(removing: [laptop]))
        let model = try rig.review(rig.request(adding: [back(nil)]))
        let readd = try #require(model.diff?.newMembers.first?.readd)
        #expect(model.displayName(readd) == "…\(laptop.suffix(12))")
    }
}
