// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The replay digest under selective framing (the keyless change): a fully
// keyed request digests exactly as before, so an older build's replay
// ledger still recognizes it; a request with a keyless member folds under
// its own domain with length-prefixed capability slots, which closes the
// ambiguous fold an unframed keyless entry (32 bytes shorter, no marker)
// would allow.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

struct KeylessDigestTests {
    /// A fully keyed request digests byte-for-byte as it did before the
    /// keyless change. The expected hex was produced by the unchanged
    /// CeremonyRequest.swift (blob 474b1c38) at beta-2 23c65fc9.
    @Test func aFullyKeyedRequestDigestsAsBefore() {
        let request = CeremonyRequest(
            version: 5, ceremonyID: "c-historical", installedEpoch: 7,
            existing: [
                .init(
                    uuid: fixtureUUID("dev-a"),
                    endpointIDHex: String(repeating: "11", count: 32),
                    capabilityPubkeyHex: String(repeating: "c1", count: 32))
            ],
            new: [
                .init(
                    endpointIDHex: String(repeating: "22", count: 32),
                    capabilityPubkeyHex: String(repeating: "C2", count: 32),
                    proposedPetname: "relay")
            ],
            relays: [.init(name: "fsn1", url: "https://fsn1.example", region: "eu")])
        #expect(
            request.canonicalDigest
                == "676209c3bfe491d8f55087cbafb0f065ce100d477b9f2b04713b89010acea4bf")
    }

    /// The framed digest, pinned by value, once with the only keyless member
    /// in `existing` and once with it in `new` (the other side keyed): the
    /// P/Q pair below has no `existing` member, so these two hold the
    /// `existing` half of the framing test, both blocks' length-prefixed
    /// slots and the framed domain string. Each expected value was computed
    /// by an independent Python fold of the layout above (domain, ceremony
    /// id, epoch, count-prefixed sorted blocks, the grant tag), written for
    /// this pin and kept with the PR's records; the same script reproduces
    /// aFullyKeyedRequestDigestsAsBefore()'s value, and the Swift digest
    /// equals both.
    @Test(arguments: [
        (true, "1902015ced5b63f0b4a948b22933488118d8f3165aafd15fcd0c5f19f115a037"),
        (false, "8b8ae2d60ce01b74bfe3f025ffdff32628c039bca4a7ecef7055856e3e697301"),
    ])
    func aFramedDigestIsPinnedOnEachSide(keylessExisting: Bool, expected: String) {
        let request = CeremonyRequest(
            version: 5, ceremonyID: keylessExisting ? "c-framed-existing" : "c-framed-new",
            installedEpoch: 7,
            existing: [
                .init(
                    uuid: fixtureUUID("dev-a"),
                    endpointIDHex: String(repeating: "11", count: 32),
                    capabilityPubkeyHex: keylessExisting ? nil : String(repeating: "c1", count: 32))
            ],
            new: [
                .init(
                    endpointIDHex: String(repeating: "22", count: 32),
                    capabilityPubkeyHex: keylessExisting ? String(repeating: "C2", count: 32) : nil,
                    proposedPetname: "relay")
            ],
            relays: [.init(name: "fsn1", url: "https://fsn1.example", region: "eu")])
        #expect(request.canonicalDigest == expected)
    }

    // MARK: - The P/Q pair

    /// N is 24 ASCII bytes; C = BE64(24) || UTF8(N) is 32 bytes, so C read as
    /// a capability slot is also a length-prefixed proposed petname N.
    private static let pairName = "ccaoayyihidztfljcffiqfvi"
    private static func lengthPrefixedKey(_ name: String) -> Data {
        var length = UInt64(name.utf8.count).bigEndian
        var key = withUnsafeBytes(of: &length) { Data($0) }
        key.append(Data(name.utf8))
        return key
    }

    /// The reviewer's family, with valid keys A and E: under the old fold P
    /// and Q have equal digest input; under selective framing they differ.
    private struct Pair {
        let p: CeremonyRequest
        let q: CeremonyRequest
        let c: Data

        init() {
            let a = Curve25519.Signing.PrivateKey().publicKey.rawRepresentation.hexString
            let e = Curve25519.Signing.PrivateKey().publicKey.rawRepresentation.hexString
            c = KeylessDigestTests.lengthPrefixedKey(KeylessDigestTests.pairName)
            let n = KeylessDigestTests.pairName
            p = CeremonyRequest(
                version: 5, ceremonyID: "c-pq", installedEpoch: 0, existing: [],
                new: [
                    .init(endpointIDHex: a, capabilityPubkeyHex: c.hexString, proposedPetname: "a"),
                    .init(endpointIDHex: e, proposedPetname: n),
                ],
                relays: [])
            q = CeremonyRequest(
                version: 5, ceremonyID: "c-pq", installedEpoch: 0, existing: [],
                new: [
                    .init(endpointIDHex: a, proposedPetname: "a"),
                    .init(endpointIDHex: c.hexString, capabilityPubkeyHex: e, proposedPetname: n),
                ],
                relays: [])
        }
    }

    /// Both requests pass the standing decoder, and the fold as it was
    /// before the keyless change gives them identical input, while the
    /// framed digest tells them apart.
    @Test func theFramedDigestSeparatesTheAmbiguousPair() throws {
        let pair = Pair()
        for request in [pair.p, pair.q] {
            let bytes = try JSONEncoder().encode(request)
            #expect(try JSONDecoder().decode(CeremonyRequest.self, from: bytes) == request)
        }
        #expect(Self.legacyMemberFold(pair.p) == Self.legacyMemberFold(pair.q))
        #expect(pair.p.canonicalDigest != pair.q.canonicalDigest)
    }

    /// Check 1: C is a valid capability key by the certificate crate's own
    /// rule (the shim's mint refuses a slot `is_valid_capability_pubkey`
    /// rejects); the reviewer's first N gives a key the crate refuses.
    @Test func theReportedKeyPassesTheCrateAndTheFirstOneDoesNot() throws {
        func mint(_ key: Data) throws {
            _ = try MeshCertFFI.certSigningBytesSE(
                endpointID: Curve25519.Signing.PrivateKey().publicKey.rawRepresentation,
                deviceUUID: fixtureUUID("pq"), userID: "operator", role: "member",
                chainDepth: 1, notBeforeUnix: 0, notAfterUnix: 4_000_000_000,
                capabilityPubkey: key, issuerPublicKeyX963: SoftwareSigner().publicKeyX963)
        }
        try mint(Self.lengthPrefixedKey(Self.pairName))
        #expect(throws: (any Error).self) {
            try mint(Self.lengthPrefixedKey("abcdefghijklmnopqrstuvwx"))
        }
    }

    /// Check 2: P and Q each sign, independently, through the engine.
    @Test func eachOfThePairSignsAlone() throws {
        let pair = Pair()
        for request in [pair.p, pair.q] {
            let store = Self.emptyRecord()
            let artifacts = try CeremonyEngine.sign(
                request: request, signer: SoftwareSigner(), store: store,
                allocatedNewUUIDs: [fixtureUUID("pq-1"), fixtureUUID("pq-2")])
            #expect(artifacts.epoch == 1)
        }
    }

    /// Check 3, the replay: P signed, Q is not taken for a replay of it.
    @Test func signingOneOfThePairDoesNotRefuseTheOther() throws {
        let pair = Pair()
        let store = Self.emptyRecord()
        _ = try CeremonyEngine.sign(
            request: pair.p, signer: SoftwareSigner(), store: store,
            allocatedNewUUIDs: [fixtureUUID("pq-1"), fixtureUUID("pq-2")])
        #expect(
            !CeremonyEngine.preflight(request: pair.q, baseline: store.baseline)
                .contains { $0.contains("already signed") })
        let second = try CeremonyEngine.sign(
            request: pair.q, signer: SoftwareSigner(), store: store,
            allocatedNewUUIDs: [fixtureUUID("pq-3"), fixtureUUID("pq-4")])
        #expect(second.epoch == 2)
    }

    // MARK: - Fixtures

    private static func emptyRecord() -> InMemoryBaselineStore {
        InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
    }

    /// The fold before the keyless change, copied verbatim from
    /// CeremonyRequest.swift at 474b1c38 (:405-441), up to and including the
    /// `new` block. The rest of the digest input (relays, grants) is equal
    /// for P and Q by construction.
    private static func legacyMemberFold(_ request: CeremonyRequest) -> Data {
        func appendLengthPrefixed(_ data: Data, to bytes: inout Data) {
            var length = UInt64(data.count).bigEndian
            withUnsafeBytes(of: &length) { bytes.append(contentsOf: $0) }
            bytes.append(data)
        }
        var bytes = Data("proxenos-ceremony-request-v\(request.version)\u{0}".utf8)
        appendLengthPrefixed(Data(request.ceremonyID.utf8), to: &bytes)
        var epoch = request.installedEpoch.bigEndian
        withUnsafeBytes(of: &epoch) { bytes.append(contentsOf: $0) }

        var count = UInt64(request.existing.count).bigEndian
        withUnsafeBytes(of: &count) { bytes.append(contentsOf: $0) }
        let existingEntries = request.existing
            .map { member -> Data in
                var entry = Data()
                appendLengthPrefixed(Data(member.uuid.utf8), to: &entry)
                entry.append(Data(hexString: member.endpointIDHex.lowercased()) ?? Data())
                entry.append(
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data())
                return entry
            }
            .sorted { $0.lexicographicallyPrecedes($1) }
        for entry in existingEntries {
            bytes.append(entry)
        }

        count = UInt64(request.new.count).bigEndian
        withUnsafeBytes(of: &count) { bytes.append(contentsOf: $0) }
        let newEntries = request.new
            .map { member -> Data in
                var entry = Data()
                appendLengthPrefixed(
                    Data((member.proposedPetname ?? "").utf8), to: &entry)
                entry.append(Data(hexString: member.endpointIDHex.lowercased()) ?? Data())
                entry.append(
                    Data(hexString: member.capabilityPubkeyHex?.lowercased() ?? "") ?? Data())
                return entry
            }
            .sorted { $0.lexicographicallyPrecedes($1) }
        for entry in newEntries {
            bytes.append(entry)
        }
        return bytes
    }
}
