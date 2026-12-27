// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The stored records as earlier builds wrote them. A phone keeps them across
// an update, so every build must read them, and write them back the same.

import Foundation
import Testing

@testable import ProxenosRoot

struct StoredRecordFormat {
    /// Written by the app at 13a632b096d7 from made-up data, keys sorted.
    private static let record = #"""
        {"grants":{"lastIssuedAtUnix":1800000000,"lastSignedSeq":3,"records":[{"binding":{"sshAdmission":{"dialerDeviceUUIDs":["00000000-0000-4000-8000-736561742d62"],"targetServices":["ssh"]}},"expiresAtUnix":1800003600,"grantClass":"ssh-admission","grantID":"adm","humanInLoop":false,"notBeforeUnix":1800000000,"seatDeviceUUID":"00000000-0000-4000-8000-736561742d61","subjectUser":"123e4567-e89b-12d3-a456-426614174000","useCount":5},{"binding":{"inferenceEgress":{"anyRequestClass":true,"providerScopes":[{"anyEndpointHost":false,"anyModel":false,"endpointHost":"h.example","models":["m"],"provider":"p"}],"requestClasses":[]}},"expiresAtUnix":1800003600,"grantClass":"inference-egress","grantID":"inf","humanInLoop":true,"notBeforeUnix":1800000000,"seatDeviceUUID":"00000000-0000-4000-8000-736561742d61","subjectUser":"123e4567-e89b-12d3-a456-426614174000"},{"binding":{"sshSigning":{"allowSelfRequester":true,"allowUnboundDestination":false,"anyDestination":true,"anyUser":false,"destHostkeyFingerprints":[],"keyFingerprints":["SHA256:k"],"kinds":["userauth"],"requesterDeviceUUIDs":[],"sshsigNamespaces":["git"],"users":["u"]}},"expiresAtUnix":1800003600,"grantClass":"ssh-signing","grantID":"sig","humanInLoop":false,"notBeforeUnix":1800000000,"seatDeviceUUID":"00000000-0000-4000-8000-736561742d61","subjectUser":"123e4567-e89b-12d3-a456-426614174000"}],"refreshIntervalSecs":604800,"revokedIDs":{"was":2}},"knownUserIDs":{"123e4567-e89b-12d3-a456-426614174000":"1"},"lastSignedEpoch":5,"members":[{"capability_pubkey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","endpoint_id":"1111111111111111111111111111111111111111111111111111111111111111","name":"00000000-0000-4000-8000-736561742d61"},{"endpoint_id":"2222222222222222222222222222222222222222222222222222222222222222","name":"00000000-0000-4000-8000-736561742d62"}],"petnames":{"00000000-0000-4000-8000-736561742d61":"odin"},"relays":[{"name":"fsn1","region":"eu","url":"https:\/\/fsn1.relay.example"},{"name":"lan","url":"https:\/\/lan.relay.example"}],"signedRequestDigests":{"d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1":4,"d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2":5},"tombstones":[{"lastPetname":"old","uuid":"00000000-0000-4000-8000-676f6e652d31"},{"uuid":"00000000-0000-4000-8000-676f6e652d32"}]}
        """#
    private static let anchor = #"""
        {"lastSignedEpoch":5,"lastSignedGrantSeq":3,"signedRequestDigestKeys":["d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1","d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2"],"tombstoneUUIDs":["00000000-0000-4000-8000-676f6e652d32","00000000-0000-4000-8000-676f6e652d31"]}
        """#

    private static let user = "123e4567-e89b-12d3-a456-426614174000"
    private static func hex(_ fill: String) -> String { String(repeating: fill, count: 32) }
    private static func grant(
        _ id: String, _ binding: GrantBaselineRecord.Binding, _ grantClass: String,
        useCount: UInt32? = nil, humanInLoop: Bool = false
    ) -> GrantBaselineRecord {
        .init(
            grantID: id, subjectUser: user, seatDeviceUUID: fixtureUUID("seat-a"),
            grantClass: grantClass, binding: binding, notBeforeUnix: 1_800_000_000,
            expiresAtUnix: 1_800_003_600, useCount: useCount, humanInLoop: humanInLoop)
    }

    private static let expected = Baseline(
        lastSignedEpoch: 5,
        members: [
            .init(
                name: fixtureUUID("seat-a"), endpointIDHex: hex("11"),
                capabilityPubkeyHex: hex("aa")),
            .init(name: fixtureUUID("seat-b"), endpointIDHex: hex("22")),
        ],
        signedRequestDigests: [hex("d1"): 4, hex("d2"): 5],
        relays: [
            .init(name: "fsn1", url: "https://fsn1.relay.example", region: "eu"),
            .init(name: "lan", url: "https://lan.relay.example"),
        ],
        petnames: [fixtureUUID("seat-a"): "odin"],
        tombstones: [
            .init(uuid: fixtureUUID("gone-1"), lastPetname: "old"),
            .init(uuid: fixtureUUID("gone-2"), lastPetname: nil),
        ],
        grants: GrantPlaneBaseline(
            lastSignedSeq: 3,
            records: [
                grant(
                    "adm",
                    .sshAdmission(
                        dialerDeviceUUIDs: [fixtureUUID("seat-b")], targetServices: ["ssh"]),
                    "ssh-admission", useCount: 5),
                grant(
                    "inf",
                    .inferenceEgress(
                        providerScopes: [
                            .init(
                                provider: "p", anyEndpointHost: false,
                                endpointHost: "h.example", anyModel: false, models: ["m"])
                        ], anyRequestClass: true, requestClasses: []),
                    "inference-egress", humanInLoop: true),
                grant(
                    "sig",
                    .sshSigning(
                        allowSelfRequester: true, requesterDeviceUUIDs: [],
                        keyFingerprints: ["SHA256:k"], kinds: ["userauth"], anyUser: false,
                        users: ["u"], anyDestination: true, destHostkeyFingerprints: [],
                        allowUnboundDestination: false, sshsigNamespaces: ["git"]),
                    "ssh-signing"),
            ],
            refreshIntervalSecs: 604_800, lastIssuedAtUnix: 1_800_000_000,
            rebuiltFromAnchorAtSeq: nil, revokedIDs: ["was": 2]),
        knownUserIDs: [user: "1"])

    @Test func anEarlierBuildsRecordsAreReadAndWrittenBackTheSame() throws {
        let store = AnchorBackedBaselineStore()
        store.baselineData = Data(Self.record.utf8)
        store.anchorData = Data(Self.anchor.utf8)
        let loaded = try #require(try store.load())
        #expect(loaded == Self.expected)
        let anchor = try #require(store.recoveryAnchor())
        #expect(anchor == BaselineAnchor.empty.advanced(by: Self.expected))

        try store.save(loaded)
        #expect(try store.load() == Self.expected)
        #expect(store.recoveryAnchor() == anchor)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        #expect(try encoder.encode(loaded) == Data(Self.record.utf8))
    }

    /// Two tombstones as a signing writes them since t9/51, keys sorted: a
    /// member that held a key, and one that held none.
    private static let tombstones = #"""
        [{"capabilityPubkeyHex":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","endpointIDHex":"3333333333333333333333333333333333333333333333333333333333333333","lastPetname":"old","uuid":"00000000-0000-4000-8000-676f6e652d31"},{"endpointIDHex":"4444444444444444444444444444444444444444444444444444444444444444","uuid":"00000000-0000-4000-8000-676f6e652d32"}]
        """#

    /// The names a tombstone's endpoint and key are stored under stay as
    /// they are: a phone that updates must find them again.
    @Test func aTombstonesEndpointAndKeyKeepTheirStoredNames() throws {
        let expected: [Baseline.Tombstone] = [
            .init(
                uuid: fixtureUUID("gone-1"), lastPetname: "old", endpointIDHex: Self.hex("33"),
                capabilityPubkeyHex: Self.hex("aa")),
            .init(uuid: fixtureUUID("gone-2"), lastPetname: nil, endpointIDHex: Self.hex("44")),
        ]
        let bytes = Data(Self.tombstones.utf8)
        #expect(try JSONDecoder().decode([Baseline.Tombstone].self, from: bytes) == expected)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        #expect(try encoder.encode(expected) == bytes)
    }
}
