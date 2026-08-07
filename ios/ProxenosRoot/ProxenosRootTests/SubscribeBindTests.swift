// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Swift<->Rust byte parity for the subscribe-bind proof-of-possession
// (byzantion/10.4, PRD item H5(b)).
//
// `SubscribeBind` assembles the signed message natively rather than through
// mesh-cert-ffi — a deliberate, argued exception (see its type docs: this is a
// challenge-response with nothing stamped and nothing persisted, and routing it
// through the shim would mean rebuilding the signing XCFramework, which is
// exactly the diff this milestone must not have). The committed Rust golden
// vector is what makes that exception safe: if the two layouts ever diverge,
// these tests fail rather than the entitlement service silently refusing every
// real purchase.
//
// Vectors come from the environment, as everywhere else in this suite:
//
//   PROXENOS_VECTORS_DIR   crates/proxenos-mesh-cert/tests/vectors
//
// From Xcode that is a scheme test-action environment variable. From the
// command line it must ride the .xctestrun — a plain `env VAR=… xcodebuild
// test` does NOT reach the simulator's test process, and neither does the
// TEST_RUNNER_-prefixed form (that one is for UI-test runners). The
// vector-bearing tests then SELF-SKIP rather than fail, so a run that looks
// green can silently have skipped them; check for "skipped" before believing
// the parity is pinned:
//
//   xcodebuild build-for-testing -project ios/ProxenosRoot/ProxenosRoot.xcodeproj \
//     -scheme ProxenosRoot -destination 'platform=iOS Simulator,name=iPhone 17' \
//     -derivedDataPath /tmp/dd
//   /usr/libexec/PlistBuddy -c "Add :TestConfigurations:0:TestTargets:0:\
//   EnvironmentVariables:PROXENOS_VECTORS_DIR string $PWD/crates/proxenos-mesh-cert/tests/vectors" \
//     /tmp/dd/Build/Products/*.xctestrun
//   xcodebuild test-without-building -xctestrun /tmp/dd/Build/Products/*.xctestrun \
//     -destination 'platform=iOS Simulator,name=iPhone 17' -only-testing:ProxenosRootTests

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]

/// The fixture inputs, copied from `format_freeze_table.rs`
/// (`VECTOR_SUBSCRIBE_NONCE` / `VECTOR_SUBSCRIBE_JWS`). Restated here rather
/// than derived: the point is that two independent implementations, given the
/// same inputs, produce the same bytes.
private enum Vector {
    static let nonce = Data((0x81...0xa0).map(UInt8.init))
    static let jws =
        "eyJhbGciOiJFUzI1NiJ9."
        + "eyJvcmlnaW5hbFRyYW5zYWN0aW9uSWQiOiIyMDAwMDAwMDAwMDAwMDAwIn0."
        + "c2lnbmF0dXJl"
}

@Suite("subscribe-bind")
struct SubscribeBindTests {
    /// The layout pin: Swift's assembled message must equal the committed
    /// `subscribe-bind-signing-bytes.bin` byte for byte.
    @Test(.enabled(if: vectorsDir != nil))
    func signingBytesMatchTheRustVector() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(
            contentsOf: dir.appendingPathComponent("subscribe-bind-root-pub.sec1"))
        let expected = try Data(
            contentsOf: dir.appendingPathComponent("subscribe-bind-signing-bytes.bin"))

        let built = try SubscribeBind.signingBytes(
            nonce: Vector.nonce, jws: Vector.jws, rootPubSec1: rootPub)

        #expect(built == expected)
    }

    /// And the stronger form: the committed Rust signature verifies, through
    /// CryptoKit, over the bytes THIS implementation built. Equal bytes and a
    /// verifying signature are different claims — the second is the one the
    /// entitlement service actually makes.
    @Test(.enabled(if: vectorsDir != nil))
    func theRustSignatureVerifiesOverSwiftAssembledBytes() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(
            contentsOf: dir.appendingPathComponent("subscribe-bind-root-pub.sec1"))
        let signature = try Data(
            contentsOf: dir.appendingPathComponent("subscribe-bind-sig.bin"))

        let built = try SubscribeBind.signingBytes(
            nonce: Vector.nonce, jws: Vector.jws, rootPubSec1: rootPub)

        let key = try P256.Signing.PublicKey(x963Representation: rootPub)
        let parsed = try P256.Signing.ECDSASignature(rawRepresentation: signature)
        #expect(key.isValidSignature(parsed, for: built))
    }

    /// The label is normative and append-only-versioned: a v2 is a NEW
    /// constant, never an edit. The trailing NUL is part of it.
    @Test
    func theDomainLabelIsPinned() {
        #expect(SubscribeBind.domainLabel == Data("proxenos-subscribe-bind-v1\u{0}".utf8))
        #expect(SubscribeBind.domainLabel.last == 0)
        #expect(SubscribeBind.nonceLength == 32)
        #expect(SubscribeBind.rootKeyLength == 65)
    }

    /// Each of the three components must actually move the signed bytes —
    /// otherwise the corresponding substitution attack is live. This mirrors
    /// the Rust `every_component_changes_the_signed_bytes` table.
    @Test
    func everyComponentChangesTheSignedBytes() throws {
        let root = Data([0x04] + Array(repeating: 0xab, count: 64))
        let base = try SubscribeBind.signingBytes(
            nonce: Vector.nonce, jws: Vector.jws, rootPubSec1: root)

        // A different nonce — the replay defence.
        var otherNonce = Vector.nonce
        otherNonce[otherNonce.startIndex] ^= 0x01
        #expect(
            try SubscribeBind.signingBytes(
                nonce: otherNonce, jws: Vector.jws, rootPubSec1: root) != base)

        // A different transaction — harvesting a proof for JWS A and
        // presenting transaction B.
        #expect(
            try SubscribeBind.signingBytes(
                nonce: Vector.nonce, jws: Vector.jws + "x", rootPubSec1: root) != base)

        // A different mesh — re-presenting a valid proof under someone else's
        // root key.
        var otherRoot = root
        otherRoot[otherRoot.index(before: otherRoot.endIndex)] ^= 0x01
        #expect(
            try SubscribeBind.signingBytes(
                nonce: Vector.nonce, jws: Vector.jws, rootPubSec1: otherRoot) != base)
    }

    /// Both width guards are caught BEFORE any signature exists — a builder
    /// must never emit bytes that can only ever fail to verify. The 33-byte
    /// case is the interesting one: a compressed key is a perfectly valid
    /// point that hashes to a DIFFERENT root_pub_hash.
    @Test
    func widthGuardsRefuseBeforeSigning() {
        let goodRoot = Data([0x04] + Array(repeating: 0xab, count: 64))
        #expect(throws: SubscribeBind.Failure.self) {
            try SubscribeBind.signingBytes(
                nonce: Data(repeating: 0x11, count: 31), jws: Vector.jws,
                rootPubSec1: goodRoot)
        }
        #expect(throws: SubscribeBind.Failure.self) {
            try SubscribeBind.signingBytes(
                nonce: Vector.nonce, jws: Vector.jws,
                rootPubSec1: Data([0x02] + Array(repeating: 0xab, count: 32)))
        }
    }

    /// The proof helper drives the app's ordinary `RootSigner` — nothing about
    /// custody or the signing surface changes to produce it. Driven here on the
    /// suite's software signer, exactly as the ceremony tests do.
    @Test
    func theProofVerifiesUnderTheSignersOwnKey() throws {
        let signer = SoftwareSigner()
        let nonce = Vector.nonce
        let proof = try SubscribeBind.proof(nonce: nonce, jws: Vector.jws, signer: signer)

        #expect(proof.rootPubSec1 == signer.publicKeyX963)
        #expect(proof.signatureRS64.count == 64)

        let message = try SubscribeBind.signingBytes(
            nonce: nonce, jws: Vector.jws, rootPubSec1: proof.rootPubSec1)
        let key = try P256.Signing.PublicKey(x963Representation: proof.rootPubSec1)
        let parsed = try P256.Signing.ECDSASignature(rawRepresentation: proof.signatureRS64)
        #expect(key.isValidSignature(parsed, for: message))
    }
}
