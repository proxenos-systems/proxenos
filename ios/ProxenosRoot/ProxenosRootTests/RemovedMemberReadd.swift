// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// A machine that one signed request removes and a later request brings back
// (owed t9/51). Signing keeps the removed member's endpoint and capability
// key on its tombstone; the review of every later request compares each new
// entry with them.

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
    /// Signing a removal keeps what the member held: its endpoint and key, or
    /// its endpoint alone when it had no key.
    @Test(arguments: [key(2), nil] as [String?])
    func signingKeepsWhatARemovedMemberHeld(held: String?) throws {
        let rig = Rig(laptopKey: held)
        try rig.sign(rig.request(removing: [laptop]))
        #expect(
            rig.store.baseline?.tombstones == [
                .init(
                    uuid: laptop, lastPetname: "odin", endpointIDHex: laptopEndpoint,
                    capabilityPubkeyHex: held)
            ])
    }

    /// One removal signed, then a request that brings the endpoint back: the
    /// row and the detail name the removed member and how the key changes,
    /// and the review says to check with the sender. No case for the
    /// endpoint's or the key's letter case is another machine.
    @Test(arguments: [
        (key(2), nil, "key dropped",
         "That member held a capability key; this one holds none, so the key is dropped."),
        (key(2), key(3), "key replaced",
         "That member held a different capability key, so the key is replaced."),
        (nil, key(3), "key added",
         "That member held no capability key; this one holds one, so a key is added."),
        (key(2), key(2).uppercased(), "key unchanged", "Its capability key has not changed."),
        (nil, nil, "key unchanged", "Its capability key has not changed."),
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
        #expect(readd.removedEarlier)
        #expect(model.displayName(readd) == "odin")
        #expect(
            ApprovalShortCopy.readdLine("odin", readd)
                == "Same endpoint as odin, removed earlier · \(short)")

        let change = ApprovalChange.newMember(row)
        #expect(change.checkWithSender)
        let detail = try #require(ChangeDetail(change, model: model))
        #expect(detail.action == "Re-add machine · endpoint matches odin")
        #expect(
            detail.explanations.prefix(2) == [
                "Re-added machine — endpoint matches a removed member",
                "Same endpoint as odin, which an earlier request removed. \(full)",
            ])
    }

    /// Removed twice with another key each time: the key is compared with
    /// what the machine held last, under its last name.
    @Test func theLastRemovalCounts() throws {
        let rig = Rig(laptopKey: key(2))
        let second = fixtureUUID("second")
        try rig.sign(rig.request(removing: [laptop]))
        try rig.sign(rig.request(adding: [back(key(3))]), as: [second], named: ["thor"])
        try rig.sign(rig.request(removing: [second]))
        func readd(_ capability: String) throws -> MembershipDiff.Readd? {
            try rig.review(rig.request(adding: [back(capability)])).diff?.newMembers.first?.readd
        }
        let same = try #require(try readd(key(3)))
        #expect(same.uuid == second)
        #expect(same.lastPetname == "thor")
        #expect(same.keyChange == .unchanged)
        #expect(try readd(key(2))?.keyChange == .replaced)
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
                == .init(uuid: second, lastPetname: nil, removedEarlier: false, keyChange: .dropped))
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

    /// A tombstone from a build that kept no endpoint warns of nothing, for
    /// any new machine, and a new endpoint matches no tombstone that has one.
    @Test func whatIsNotRecordedIsNotClaimed() throws {
        let rig = Rig(laptopKey: key(2))
        try rig.sign(rig.request(removing: [laptop]))
        let other = try rig.review(
            rig.request(adding: [back(key(2), endpoint: String(repeating: "cd", count: 32))]))
        #expect(other.diff?.newMembers.first?.readd == nil)

        rig.store.baseline?.tombstones = [.init(uuid: laptop, lastPetname: "odin")]
        for capability in [key(2), key(3), nil] {
            let row = try #require(
                try rig.review(rig.request(adding: [back(capability)])).diff?.newMembers.first)
            #expect(row.readd == nil)
            #expect(row.continuityOfUUID == nil)
        }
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
