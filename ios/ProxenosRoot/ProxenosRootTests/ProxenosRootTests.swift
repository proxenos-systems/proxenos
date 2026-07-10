// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The operator-run Swift suite (simulator, software P-256 keys — the
// simulator has no Secure Enclave). Consumes the committed Rust golden
// vectors both directions and PRODUCES the Swift fixture the Rust gate
// test byte-compares and Production-verifies.
//
// Vector/fixture paths come from the environment (pass with the
// TEST_RUNNER_ prefix through xcodebuild):
//   PROXENOS_VECTORS_DIR      crates/proxenos-mesh-cert/tests/vectors
//   PROXENOS_FIXTURE_OUT_DIR  where produceSwiftFixture writes its files

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]
private let fixtureOutDir = ProcessInfo.processInfo.environment["PROXENOS_FIXTURE_OUT_DIR"]

/// The Rust golden-vector inputs
/// (crates/proxenos-mesh-cert/tests/format_freeze_table.rs), mirrored
/// byte-for-byte — cert A of the committed vectors.
private enum RustVector {
    static let endpointA = Data(repeating: 0xA1, count: 32)
    static let deviceA = "vector-device-a"
    static let capabilityA = Data(repeating: 0xC1, count: 32)
    static let notBefore: UInt64 = 1_700_000_000
    static let notAfter: UInt64 = 4_000_000_000
}

struct VectorConformance {
    /// The Rust-produced vector signature verifies via CryptoKit against
    /// the vector public key — the two crypto stacks agree on
    /// (x963 key, message, r||s signature).
    @Test(.enabled(if: vectorsDir != nil))
    func rustVectorSignatureVerifiesViaCryptoKit() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(contentsOf: dir.appendingPathComponent("root-pub.sec1"))
        let payload = try Data(contentsOf: dir.appendingPathComponent("cert-payload.bin"))
        let signature = try Data(contentsOf: dir.appendingPathComponent("cert-sig.bin"))

        let key = try P256.Signing.PublicKey(x963Representation: rootPub)
        let ecdsa = try P256.Signing.ECDSASignature(rawRepresentation: signature)
        #expect(key.isValidSignature(ecdsa, for: payload))
    }

    /// Cross-language byte identity THROUGH the shim: the same inputs the
    /// Rust vector test uses reproduce cert-payload.bin exactly.
    @Test(.enabled(if: vectorsDir != nil))
    func ffiRebuildsTheRustVectorPayloadByteExact() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(contentsOf: dir.appendingPathComponent("root-pub.sec1"))
        let expected = try Data(contentsOf: dir.appendingPathComponent("cert-payload.bin"))

        let rebuilt = try MeshCertFFI.certPayloadBytesSE(
            endpointID: RustVector.endpointA,
            deviceUUID: RustVector.deviceA,
            userID: "operator",
            role: "member",
            chainDepth: 1,
            notBeforeUnix: RustVector.notBefore,
            notAfterUnix: RustVector.notAfter,
            capabilityPubkey: RustVector.capabilityA,
            issuerPublicKeyX963: rootPub)
        #expect(rebuilt == expected)
    }
}

struct SoftwareKeyFlow {
    /// The whole ceremony flow on a software signer (the Swift twin of the
    /// Rust RawRoot pattern — the se builder driven by a software key).
    /// Authoritative verification is Rust-side; here we check the flow
    /// produces the right shapes, embeds the authority AND every member's
    /// capability key, and advances the baseline.
    @Test func ceremonyEngineRoundTripsOnASoftwareKey() throws {
        let capabilityA = Data(repeating: 0xD4, count: 32)
        let capabilityB = Data(repeating: 0xD5, count: 32)
        let request = CeremonyRequest(
            version: 2,
            ceremonyID: "sim-ceremony-1",
            members: [
                .init(
                    name: "sim-a",
                    endpointIDHex: String(repeating: "11", count: 32),
                    capabilityPubkeyHex: capabilityA.hexString),
                .init(
                    name: "sim-b",
                    endpointIDHex: String(repeating: "22", count: 32),
                    capabilityPubkeyHex: capabilityB.hexString),
            ])
        let signer = SoftwareSigner()
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
        let artifacts = try CeremonyEngine.sign(
            request: request, signer: signer, store: store)

        #expect(artifacts.epoch == 1)
        #expect(artifacts.certCount == 2)
        #expect(artifacts.rootPublicKeyX963.count == 65)
        #expect(artifacts.rootPublicKeyX963.first == 0x04)  // uncompressed SEC1
        #expect(!artifacts.snapshot.isEmpty)
        // The snapshot payload embeds the authority claim byte-equal — and
        // (byzantion/3.3) each cert embeds its member's capability key.
        #expect(artifacts.snapshot.range(of: artifacts.rootPublicKeyX963) != nil)
        #expect(artifacts.snapshot.range(of: capabilityA) != nil)
        #expect(artifacts.snapshot.range(of: capabilityB) != nil)
        // The baseline advanced on sign: epoch, membership (capability keys
        // recorded), replay ledger.
        #expect(store.baseline?.lastSignedEpoch == 1)
        #expect(store.baseline?.members == request.members)
        #expect(store.baseline?.signedRequestDigests[request.canonicalDigest] == 1)
    }

    /// A member without a capability key (unrepresentable via the v2
    /// decode, but constructible in-app) fails the engine BEFORE anything
    /// signs — the baseline never moves.
    @Test func keylessMemberFailsBeforeTheBaselineMoves() {
        let request = CeremonyRequest(
            version: 2,
            ceremonyID: "sim-ceremony-keyless",
            members: [
                .init(name: "sim-a", endpointIDHex: String(repeating: "11", count: 32))
            ])
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 3, members: [], signedRequestDigests: [:]))
        #expect(throws: CeremonyRequestError.missingCapabilityKey("sim-a")) {
            _ = try CeremonyEngine.sign(
                request: request, signer: SoftwareSigner(), store: store)
        }
        #expect(store.baseline?.lastSignedEpoch == 3)
        #expect(store.baseline?.signedRequestDigests.isEmpty == true)
    }

    /// The shim's guards surface as typed errors.
    @Test func guardsSurfaceAsTypedErrors() throws {
        let signer = SoftwareSigner()
        let endpoint = Data(repeating: 0x11, count: 32)

        #expect(throws: MeshCertFFIError.badRootKey) {
            _ = try MeshCertFFI.certPayloadBytesSE(
                endpointID: endpoint,
                deviceUUID: "d",
                userID: "u",
                role: "r",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: RustVector.notAfter,
                capabilityPubkey: Data(),
                issuerPublicKeyX963: Data("not-a-sec1-key".utf8))
        }
        #expect(throws: MeshCertFFIError.unifiedKeySlots) {
            _ = try MeshCertFFI.certPayloadBytesSE(
                endpointID: endpoint,
                deviceUUID: "d",
                userID: "u",
                role: "r",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: RustVector.notAfter,
                capabilityPubkey: endpoint,
                issuerPublicKeyX963: signer.publicKeyX963)
        }
    }
}

/// The Swift fixture inputs — mirrored in the Rust gate test that
/// byte-compares the payload and Production-verifies the committed
/// fixture. Payload bytes are deterministic; the SIGNATURE is not
/// (CryptoKit software signing is randomized, like the SE) — the Rust
/// side checks it by VERIFY, never byte-compare.
private enum SwiftFixture {
    static let endpoint = Data(repeating: 0xE7, count: 32)
    static let device = "swift-fixture-device"
    static let notBefore: UInt64 = 1_700_000_000
    static let notAfter: UInt64 = 4_000_000_000
    /// The capability-key-bearing case (byzantion/3.3): the epoch-4
    /// re-key's cert shape, produced through the shim with a populated
    /// tag-9 slot.
    static let capEndpoint = Data(repeating: 0xE8, count: 32)
    static let capDevice = "swift-fixture-device-cap"
    static let capability = Data(repeating: 0xD3, count: 32)
}

struct FixtureProduction {
    @Test(.enabled(if: fixtureOutDir != nil))
    func produceSwiftFixture() throws {
        let dir = URL(fileURLWithPath: try #require(fixtureOutDir))
        try FileManager.default.createDirectory(
            at: dir, withIntermediateDirectories: true)

        let signer = SoftwareSigner()
        let payload = try MeshCertFFI.certPayloadBytesSE(
            endpointID: SwiftFixture.endpoint,
            deviceUUID: SwiftFixture.device,
            userID: "operator",
            role: "member",
            chainDepth: 1,
            notBeforeUnix: SwiftFixture.notBefore,
            notAfterUnix: SwiftFixture.notAfter,
            capabilityPubkey: Data(),
            issuerPublicKeyX963: signer.publicKeyX963)
        let signature = try signer.sign(payload)

        // Sanity before anything is committed: CryptoKit itself accepts
        // the triple it just produced.
        let key = try P256.Signing.PublicKey(x963Representation: signer.publicKeyX963)
        let ecdsa = try P256.Signing.ECDSASignature(rawRepresentation: signature)
        #expect(key.isValidSignature(ecdsa, for: payload))

        try payload.write(to: dir.appendingPathComponent("swift-cert-payload.bin"))
        try signature.write(to: dir.appendingPathComponent("swift-cert-sig.bin"))
        try signer.publicKeyX963.write(to: dir.appendingPathComponent("swift-root-pub.sec1"))

        // The epoch-2 snapshot fixture (byzantion/2.3): built from the SAME
        // fixture cert and signer in the SAME invocation, so a regeneration
        // rewrites all four files consistently. The Rust gate test rebuilds
        // the snapshot payload from the committed cert bytes (a pure
        // function of committed files — the randomized cert signature is
        // INSIDE them), byte-compares it, and Production-verifies the
        // whole artifact at epoch 2.
        let cert = try MeshCertFFI.assembleCert(
            payloadBytes: payload, signatureRS64: signature)
        let snapshotPayload = try MeshCertFFI.snapshotPayloadBytes(
            epoch: 2,
            encodedCerts: [cert],
            authorityPublicKeyX963: signer.publicKeyX963)
        let snapshotSignature = try signer.sign(snapshotPayload)
        let snapshot = try MeshCertFFI.assembleSnapshot(
            payloadBytes: snapshotPayload, signatureRS64: snapshotSignature)

        let snapshotEcdsa = try P256.Signing.ECDSASignature(
            rawRepresentation: snapshotSignature)
        #expect(key.isValidSignature(snapshotEcdsa, for: snapshotPayload))

        try snapshot.write(to: dir.appendingPathComponent("swift-snapshot-2.bin"))

        // The capability-key-bearing cert case (byzantion/3.3): built with
        // the SAME signer in the SAME invocation, so a regeneration rewrites
        // all fixture files consistently. The Rust gate test byte-compares
        // the payload (asserting the tag-9 slot carries the fixture key
        // through the shim) and Production-verifies the signature.
        let capPayload = try MeshCertFFI.certPayloadBytesSE(
            endpointID: SwiftFixture.capEndpoint,
            deviceUUID: SwiftFixture.capDevice,
            userID: "operator",
            role: "member",
            chainDepth: 1,
            notBeforeUnix: SwiftFixture.notBefore,
            notAfterUnix: SwiftFixture.notAfter,
            capabilityPubkey: SwiftFixture.capability,
            issuerPublicKeyX963: signer.publicKeyX963)
        let capSignature = try signer.sign(capPayload)
        let capEcdsa = try P256.Signing.ECDSASignature(rawRepresentation: capSignature)
        #expect(key.isValidSignature(capEcdsa, for: capPayload))

        try capPayload.write(to: dir.appendingPathComponent("swift-cert-cap-payload.bin"))
        try capSignature.write(to: dir.appendingPathComponent("swift-cert-cap-sig.bin"))
    }
}
