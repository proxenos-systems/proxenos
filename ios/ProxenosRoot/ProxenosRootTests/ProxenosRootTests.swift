// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The Swift suite (simulator, software P-256 keys — the simulator has no
// Secure Enclave; CI's `ios` lane runs it via ios/tools/simulator-tests.sh). Consumes the committed Rust golden
// vectors both directions and PRODUCES the Swift fixture the Rust gate
// test byte-compares and Production-verifies. v3 vectors since gortyn/1.1
// (the mesh-cert format v3 bump: the canonical device-UUID grammar +
// per-type v3 labels; the v1 `swift-*` AND v2 `swift-v2-*` files stay
// committed as the Rust suite's refusal fixtures and are never rewritten
// here).
//
// Vector/fixture paths come from the environment — from Xcode a scheme
// test-action variable; from the CLI they must ride the .xctestrun
// (ios/tools/simulator-tests.sh does it; a plain env or TEST_RUNNER_-prefixed
// form does NOT reach the simulator test process):
//   PROXENOS_VECTORS_DIR      crates/proxenos-mesh-cert/tests/vectors
//   PROXENOS_FIXTURE_OUT_DIR  where produceSwiftFixture writes its files

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]
private let fixtureOutDir = ProcessInfo.processInfo.environment["PROXENOS_FIXTURE_OUT_DIR"]

/// The v3 domain labels (ADRs 0019/0030) — the signing bytes are
/// `LABEL || payload`; the trailing NUL is part of each label. Pinned
/// Rust-side by the freeze table's label/version pins.
private let certDomainLabel = Data("proxenos-device-cert-v3\u{0}".utf8)
private let snapshotDomainLabel = Data("proxenos-membership-snapshot-v3\u{0}".utf8)

/// The Rust golden-vector inputs
/// (crates/proxenos-mesh-cert/tests/format_freeze_table.rs), mirrored
/// byte-for-byte — cert A of the committed v3 vectors (its device is a
/// canonical uuid whose tail echoes the old `vector-device-a` mnemonic).
private enum RustVector {
    static let endpointA = Data(repeating: 0xA1, count: 32)
    static let deviceA = "00000000-0000-4000-8000-00000000ec0a"
    static let capabilityA = fixtureCapabilityPub(0xC1)
    static let notBefore: UInt64 = 1_700_000_000
    static let notAfter: UInt64 = 4_000_000_000
}

/// Derive the fixture capability key whose SEED is `seedByte` repeated 32
/// times — the Swift half of the freeze table's `fixture_capability_pub`.
///
/// These slots used to carry the byte pattern *directly* as the key, which was
/// legal while cert tag 9 was opaque bytes. The weak-key hardening requires an
/// Ed25519 point of exactly prime order, so each old pattern became the SEED.
///
/// Rust derives with `ed25519-dalek` and this derives with CryptoKit; RFC 8032
/// key derivation is fully deterministic, so the two MUST agree. That is not
/// assumed — the byte-identity arms over the shared vectors are what prove it,
/// and they would fail loudly if the stacks ever diverged.
func fixtureCapabilityPub(_ seedByte: UInt8) -> Data {
    let seed = Data(repeating: seedByte, count: 32)
    // `try!`: the input is a fixed 32-byte literal, so this cannot fail, and a
    // fixture helper that returns optional would obscure every call site.
    let key = try! Curve25519.Signing.PrivateKey(rawRepresentation: seed)
    return key.publicKey.rawRepresentation
}

struct VectorConformance {
    /// The Rust-produced v3 vector signature verifies via CryptoKit against
    /// the vector public key — over the LABELED message (the v3 preimage) —
    /// the two crypto stacks agree on (x963 key, message, r||s signature).
    @Test(.enabled(if: vectorsDir != nil))
    func rustVectorSignatureVerifiesViaCryptoKit() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(contentsOf: dir.appendingPathComponent("root-pub.sec1"))
        let payload = try Data(contentsOf: dir.appendingPathComponent("cert-v3-payload.bin"))
        let signature = try Data(contentsOf: dir.appendingPathComponent("cert-v3-sig.bin"))

        let key = try P256.Signing.PublicKey(x963Representation: rootPub)
        let ecdsa = try P256.Signing.ECDSASignature(rawRepresentation: signature)
        #expect(key.isValidSignature(ecdsa, for: certDomainLabel + payload))
        // And NOT over the bare payload — the label is load-bearing.
        #expect(!key.isValidSignature(ecdsa, for: payload))
    }

    /// Cross-language byte identity THROUGH the shim: the same inputs the
    /// Rust vector test uses reproduce LABEL || cert-v3-payload.bin exactly.
    @Test(.enabled(if: vectorsDir != nil))
    func ffiRebuildsTheRustVectorSigningBytesByteExact() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(contentsOf: dir.appendingPathComponent("root-pub.sec1"))
        let expected = try Data(contentsOf: dir.appendingPathComponent("cert-v3-payload.bin"))

        let rebuilt = try MeshCertFFI.certSigningBytesSE(
            endpointID: RustVector.endpointA,
            deviceUUID: RustVector.deviceA,
            userID: "operator",
            role: "member",
            chainDepth: 1,
            notBeforeUnix: RustVector.notBefore,
            notAfterUnix: RustVector.notAfter,
            capabilityPubkey: RustVector.capabilityA,
            issuerPublicKeyX963: rootPub)
        #expect(rebuilt == certDomainLabel + expected)
    }
}

struct SoftwareKeyFlow {
    /// The whole ceremony flow on a software signer (the Swift twin of the
    /// Rust RawRoot pattern — the se builder driven by a software key).
    /// Authoritative verification is Rust-side; here we check the v4 flow
    /// produces the right shapes, embeds the authority, every member's
    /// capability key AND its phone-allocated uuid, the relay ceiling, and
    /// advances the baseline — petnames and ledger included.
    @Test func ceremonyEngineRoundTripsOnASoftwareKey() throws {
        let capabilityA = fixtureCapabilityPub(0xD4)
        let capabilityB = fixtureCapabilityPub(0xD5)
        let uuidA = fixtureUUID("sim-a")
        let uuidB = fixtureUUID("sim-b")
        let relay = CeremonyRequest.Relay(
            name: "fsn1",
            url: "https://fsn1.relay.proxenos.systems",
            region: "eu-fsn1")
        let request = CeremonyRequest(
            version: 4,
            ceremonyID: "sim-ceremony-1",
            installedEpoch: 0,
            existing: [],
            new: [
                .init(
                    endpointIDHex: String(repeating: "11", count: 32),
                    capabilityPubkeyHex: capabilityA.hexString,
                    proposedPetname: "sim-a"),
                .init(
                    endpointIDHex: String(repeating: "22", count: 32),
                    capabilityPubkeyHex: capabilityB.hexString),
            ],
            relays: [relay])
        let signer = SoftwareSigner()
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
        let artifacts = try CeremonyEngine.sign(
            request: request, signer: signer, store: store,
            allocatedNewUUIDs: [uuidA, uuidB])

        #expect(artifacts.epoch == 1)
        #expect(artifacts.certCount == 2)
        #expect(artifacts.allocatedUUIDs == [uuidA, uuidB])
        #expect(artifacts.rootPublicKeyX963.count == 65)
        #expect(artifacts.rootPublicKeyX963.first == 0x04)  // uncompressed SEC1
        #expect(!artifacts.snapshot.isEmpty)
        // The snapshot payload embeds the authority claim byte-equal, each
        // cert its member's capability key AND its allocated device uuid
        // (the wire carries only uuids — ADR 0030), and the relay
        // ceiling's name/url/region strings.
        #expect(artifacts.snapshot.range(of: artifacts.rootPublicKeyX963) != nil)
        #expect(artifacts.snapshot.range(of: capabilityA) != nil)
        #expect(artifacts.snapshot.range(of: capabilityB) != nil)
        #expect(artifacts.snapshot.range(of: Data(uuidA.utf8)) != nil)
        #expect(artifacts.snapshot.range(of: Data(uuidB.utf8)) != nil)
        #expect(artifacts.snapshot.range(of: Data("sim-a".utf8)) == nil)
        #expect(artifacts.snapshot.range(of: Data(relay.url.utf8)) != nil)
        #expect(artifacts.snapshot.range(of: Data("eu-fsn1".utf8)) != nil)
        // The baseline advanced on sign: epoch, membership under the
        // allocated uuids, the petname map (the proposal adopted; the
        // unnamed member absent), replay ledger, and the relay ceiling.
        #expect(store.baseline?.lastSignedEpoch == 1)
        #expect(store.baseline?.members.map(\.name) == [uuidA, uuidB])
        #expect(store.baseline?.petnames == [uuidA: "sim-a"])
        #expect(store.baseline?.signedRequestDigests[request.canonicalDigest] == 1)
        #expect(store.baseline?.relays == [relay])
    }

    /// A member without a capability key signs (the keyless change): the
    /// engine mints it with an empty slot and the record stores no key,
    /// as absent, never as the empty string.
    @Test func aKeylessNewMemberSignsAndTheRecordStoresNoKey() throws {
        let request = CeremonyRequest(
            version: 4,
            ceremonyID: "sim-ceremony-keyless",
            installedEpoch: 3,
            existing: [],
            new: [
                .init(
                    endpointIDHex: String(repeating: "11", count: 32),
                    proposedPetname: "sim-a")
            ],
            relays: [])
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 3, members: [], signedRequestDigests: [:]))
        _ = try CeremonyEngine.sign(
            request: request, signer: SoftwareSigner(), store: store,
            allocatedNewUUIDs: [fixtureUUID("sim-a")])
        #expect(store.baseline?.lastSignedEpoch == 4)
        let member = try #require(store.baseline?.members.first)
        #expect(member.name == fixtureUUID("sim-a"))
        #expect(member.capabilityPubkeyHex == nil)
    }

    /// The shim's guards surface as typed errors — including the two
    /// byzantion/5.2 additions (a malformed relay entry; the label check is
    /// exercised in the shim's own tests, unreachable through these
    /// wrappers).
    @Test func guardsSurfaceAsTypedErrors() throws {
        let signer = SoftwareSigner()
        let endpoint = Data(repeating: 0x11, count: 32)

        #expect(throws: MeshCertFFIError.badRootKey) {
            _ = try MeshCertFFI.certSigningBytesSE(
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
            _ = try MeshCertFFI.certSigningBytesSE(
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
        #expect(throws: MeshCertFFIError.invalidRelayEntry) {
            _ = try MeshCertFFI.snapshotSigningBytes(
                epoch: 1,
                encodedCerts: [],
                relays: [FFIRelay(name: "bad", url: "http://plain.example.com", region: "")],
                authorityPublicKeyX963: signer.publicKeyX963)
        }
        // The format-v3 grammar at the shim's mint site (gortyn/1.1):
        // a name-shaped device_uuid refuses with its OWN code — like the
        // arms above, unreachable from an imported request (the v4 decode
        // pre-validates) but named, never .shimInternal.
        #expect(throws: MeshCertFFIError.nonCanonicalDeviceUUID) {
            _ = try MeshCertFFI.certSigningBytesSE(
                endpointID: endpoint,
                deviceUUID: "odin-dev",
                userID: "operator",
                role: "member",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: RustVector.notAfter,
                // A REAL key, so this arm varies only the uuid: the
                // weak-key guard below sits earlier in the mint, and a
                // filler pattern here would make the arm observe it instead.
                capabilityPubkey: fixtureCapabilityPub(0xD1),
                issuerPublicKeyX963: signer.publicKeyX963)
        }
        // The weak-capability-key guard (gortyn/1.1). UNLIKE its siblings this
        // one IS reachable from an imported request: the v4 decode checks only
        // that the slot is 32 bytes, and the confirmation words render a low-
        // or mixed-order key exactly like a sound one. The phone mints THROUGH
        // this shim, so this refusal is the only thing standing between a
        // composer-supplied forgeable key and a root signature over it.
        var identityPoint = Data(repeating: 0, count: 32)
        identityPoint[0] = 1
        for slot in [
            identityPoint,                    // order 1 — forgeable with no key
            Data(repeating: 0, count: 32),    // decompresses to order 4
            Data(repeating: 0xFF, count: 32), // right length, not on the curve
            Data(repeating: 0xAB, count: 16), // wrong length
        ] {
            #expect(throws: MeshCertFFIError.weakCapabilityKey) {
                _ = try MeshCertFFI.certSigningBytesSE(
                    endpointID: endpoint,
                    deviceUUID: RustVector.deviceA,
                    userID: "operator",
                    role: "member",
                    chainDepth: 1,
                    notBeforeUnix: 0,
                    notAfterUnix: RustVector.notAfter,
                    capabilityPubkey: slot,
                    issuerPublicKeyX963: signer.publicKeyX963)
            }
        }
    }
}

/// The Swift fixture inputs — mirrored in the Rust gate test that
/// byte-compares the payload (label stripped) and Production-verifies the
/// committed fixture. Payload bytes are deterministic; the SIGNATURE is not
/// (CryptoKit software signing is randomized, like the SE) — the Rust side
/// checks it by VERIFY, never byte-compare.
private enum SwiftFixture {
    static let endpoint = Data(repeating: 0xE7, count: 32)
    /// Canonical device uuids (the v3 grammar) — the tails spell "swift"
    /// and "swiftc" in ASCII hex; the pre-v3 fixtures were the name-shaped
    /// "swift-fixture-device(-cap)".
    static let device = "00000000-0000-4000-8000-007377696674"
    static let notBefore: UInt64 = 1_700_000_000
    static let notAfter: UInt64 = 4_000_000_000
    /// The capability-key-bearing case: a populated tag-9 slot through
    /// the shim.
    static let capEndpoint = Data(repeating: 0xE8, count: 32)
    static let capDevice = "00000000-0000-4000-8000-737769667463"
    static let capability = fixtureCapabilityPub(0xD3)
    /// The fixture snapshot's relay entry — the relay columns crossing the
    /// REAL shim slice on-simulator is part of what the fixture pins.
    static let relay = FFIRelay(
        name: "fsn1",
        url: "https://fsn1.relay.proxenos.systems",
        region: "eu-fsn1")
}

struct FixtureProduction {
    @Test(.enabled(if: fixtureOutDir != nil))
    func produceSwiftFixture() throws {
        let dir = URL(fileURLWithPath: try #require(fixtureOutDir))
        try FileManager.default.createDirectory(
            at: dir, withIntermediateDirectories: true)

        let signer = SoftwareSigner()
        let signingBytes = try MeshCertFFI.certSigningBytesSE(
            endpointID: SwiftFixture.endpoint,
            deviceUUID: SwiftFixture.device,
            userID: "operator",
            role: "member",
            chainDepth: 1,
            notBeforeUnix: SwiftFixture.notBefore,
            notAfterUnix: SwiftFixture.notAfter,
            capabilityPubkey: Data(),
            issuerPublicKeyX963: signer.publicKeyX963)
        let signature = try signer.sign(signingBytes)

        // Sanity before anything is committed: CryptoKit itself accepts
        // the triple it just produced (over the labeled message).
        let key = try P256.Signing.PublicKey(x963Representation: signer.publicKeyX963)
        let ecdsa = try P256.Signing.ECDSASignature(rawRepresentation: signature)
        #expect(key.isValidSignature(ecdsa, for: signingBytes))

        // The committed files carry the SIGNING BYTES verbatim (what the
        // shim returned and the signer signed); the Rust arm strips the
        // label for the payload compare — Swift stays marshaling-dumb.
        try signingBytes.write(
            to: dir.appendingPathComponent("swift-v3-cert-signing-bytes.bin"))
        try signature.write(to: dir.appendingPathComponent("swift-v3-cert-sig.bin"))
        try signer.publicKeyX963.write(
            to: dir.appendingPathComponent("swift-v3-root-pub.sec1"))

        // The epoch-2 snapshot fixture, RELAY-BEARING (byzantion/5.2): built
        // from the SAME fixture cert and signer in the SAME invocation, so a
        // regeneration rewrites all files consistently. The Rust gate test
        // rebuilds the snapshot signing bytes from the committed cert bytes
        // (a pure function of committed files — the randomized cert
        // signature is INSIDE them), byte-compares, and Production-verifies
        // the whole artifact at epoch 2 with the ceiling intact.
        let cert = try MeshCertFFI.assembleCertFromSigningBytes(
            signingBytes: signingBytes, signatureRS64: signature)
        let snapshotSigningBytes = try MeshCertFFI.snapshotSigningBytes(
            epoch: 2,
            encodedCerts: [cert],
            relays: [SwiftFixture.relay],
            authorityPublicKeyX963: signer.publicKeyX963)
        let snapshotSignature = try signer.sign(snapshotSigningBytes)
        let snapshot = try MeshCertFFI.assembleSnapshotFromSigningBytes(
            signingBytes: snapshotSigningBytes, signatureRS64: snapshotSignature)

        let snapshotEcdsa = try P256.Signing.ECDSASignature(
            rawRepresentation: snapshotSignature)
        #expect(key.isValidSignature(snapshotEcdsa, for: snapshotSigningBytes))

        try snapshot.write(to: dir.appendingPathComponent("swift-v3-snapshot-2.bin"))

        // The capability-key-bearing cert case: built with the SAME signer
        // in the SAME invocation. The Rust gate test byte-compares the
        // payload (asserting the tag-9 slot carries the fixture key through
        // the shim) and Production-verifies the signature.
        let capSigningBytes = try MeshCertFFI.certSigningBytesSE(
            endpointID: SwiftFixture.capEndpoint,
            deviceUUID: SwiftFixture.capDevice,
            userID: "operator",
            role: "member",
            chainDepth: 1,
            notBeforeUnix: SwiftFixture.notBefore,
            notAfterUnix: SwiftFixture.notAfter,
            capabilityPubkey: SwiftFixture.capability,
            issuerPublicKeyX963: signer.publicKeyX963)
        let capSignature = try signer.sign(capSigningBytes)
        let capEcdsa = try P256.Signing.ECDSASignature(rawRepresentation: capSignature)
        #expect(key.isValidSignature(capEcdsa, for: capSigningBytes))

        try capSigningBytes.write(
            to: dir.appendingPathComponent("swift-v3-cert-cap-signing-bytes.bin"))
        try capSignature.write(
            to: dir.appendingPathComponent("swift-v3-cert-cap-sig.bin"))

        // The grant plane's fixture (Chunk E): the three acceptance-stem
        // records rebuilt from the SHARED GrantVector literals through the
        // FFI — so each record payload inside the set byte-matches the
        // committed grant-*-v1-payload.bin — signed by the SAME signer in
        // the SAME invocation (swift-v3-root-pub.sec1 is this set's
        // authority key), assembled into a set at the manifest's seq /
        // issue instant / cadence. NO scope: it is inexpressible on the
        // phone ABI (one set per fleet), which is exactly what the Rust
        // gate asserts. Record order is the ENGINE's canonical byte-sort
        // by grant id — "…inference-egress" < "…ssh-admission" <
        // "…ssh-signing" — not the A3 set's class order. The committed
        // trio: signing bytes verbatim (marshaling-dumb, the cert idiom) +
        // signature + the assembled artifact a seat would install.
        var encodedRecords: [Data] = []
        for (grantClass, recordSigningBytes) in [
            (UInt32(3), try GrantVector.egressSigningBytes()),
            (1, try GrantVector.admissionSigningBytes()),
            (2, try GrantVector.signingSigningBytes()),
        ] {
            let recordSignature = try signer.sign(recordSigningBytes)
            let recordEcdsa = try P256.Signing.ECDSASignature(
                rawRepresentation: recordSignature)
            #expect(key.isValidSignature(recordEcdsa, for: recordSigningBytes))
            encodedRecords.append(
                try MeshCertFFI.assembleGrantRecord(
                    grantClass: grantClass,
                    signingBytes: recordSigningBytes,
                    signatureRS64: recordSignature))
        }
        let setSigningBytes = try MeshCertFFI.grantSetSigningBytes(
            seq: GrantVector.setSeq,
            issuedAtUnix: GrantVector.setIssuedAt,
            refreshIntervalSecs: GrantVector.setRefreshSecs,
            encodedRecords: encodedRecords,
            rootPublicKeyX963: signer.publicKeyX963)
        let setSignature = try signer.sign(setSigningBytes)
        let setEcdsa = try P256.Signing.ECDSASignature(rawRepresentation: setSignature)
        #expect(key.isValidSignature(setEcdsa, for: setSigningBytes))
        let grantSet = try MeshCertFFI.assembleGrantSet(
            signingBytes: setSigningBytes, signatureRS64: setSignature)

        try setSigningBytes.write(
            to: dir.appendingPathComponent("swift-grant-v1-set-signing-bytes.bin"))
        try setSignature.write(
            to: dir.appendingPathComponent("swift-grant-v1-set-sig.bin"))
        try grantSet.write(to: dir.appendingPathComponent("swift-grant-v1-set.bin"))
    }
}
