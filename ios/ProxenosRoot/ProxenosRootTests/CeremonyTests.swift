// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The byzantion/2.3 ceremony matrix (software P-256 keys — the simulator
// has no Secure Enclave): the monotonic-guard table, the diff table, the
// request-version table, and the fingerprint conformance. The epoch>1
// SNAPSHOT BYTES are verified by the production crate via the committed
// fixture (produceSwiftFixture + the Rust default-gate test) — not here.

import Foundation
import Testing

@testable import ProxenosRoot

/// A v2 member: the capability fill defaults to `c` + the endpoint fill's
/// last character, so distinct endpoints get distinct capability keys and a
/// re-cased endpoint fill re-cases its capability the same way.
private func member(
    _ name: String, _ fill: String, cap: String? = nil
) -> CeremonyRequest.Member {
    .init(
        name: name,
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: String(repeating: cap ?? "c\(fill.last!)", count: 32))
}

/// A pre-3.3 member as a stored baseline recorded it: no capability key.
private func legacyMember(_ name: String, _ fill: String) -> CeremonyRequest.Member {
    .init(name: name, endpointIDHex: String(repeating: fill, count: 32))
}

private func request(
    _ members: [CeremonyRequest.Member], id: String = "ceremony-fixed"
) -> CeremonyRequest {
    CeremonyRequest(version: 2, ceremonyID: id, members: members)
}

/// A signer whose presence evaluation fails (the cancelled-Face-ID shape):
/// the engine must fail BEFORE the baseline moves.
private final class CancelledSigner: RootSigner {
    struct Cancelled: Error {}
    private let inner = SoftwareSigner()
    var publicKeyX963: Data { inner.publicKeyX963 }
    func sign(_ message: Data) throws -> Data { throw Cancelled() }
}

struct MonotonicGuard {
    /// The core of "the signer owns epoch monotonicity": whatever the
    /// stored last-signed epoch, one ceremony signs exactly the next one.
    @Test(arguments: [UInt64(0), 1, 41, 999_999])
    func signsExactlyLastSignedPlusOne(lastSigned: UInt64) throws {
        let store = InMemoryBaselineStore(
            baseline: Baseline(
                lastSignedEpoch: lastSigned, members: [], signedRequestDigests: [:]))
        let artifacts = try CeremonyEngine.sign(
            request: request([member("a", "11")]),
            signer: SoftwareSigner(),
            store: store)
        #expect(artifacts.epoch == lastSigned + 1)
        #expect(store.baseline?.lastSignedEpoch == lastSigned + 1)
    }

    /// The replayed lower request is refused mechanically, naming the epoch
    /// it was signed as — the 2.4 capstone shape: sign A, sign B (a
    /// membership change), replay A. The ledger, not the last digest,
    /// catches it.
    @Test func replayedLowerRequestRefused() throws {
        let requestA = request([member("a", "11"), member("b", "22")])
        let requestB = request([member("a", "11")])
        let signer = SoftwareSigner()
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 1, members: [], signedRequestDigests: [:]))

        #expect(try CeremonyEngine.sign(request: requestA, signer: signer, store: store).epoch == 2)
        #expect(try CeremonyEngine.sign(request: requestB, signer: signer, store: store).epoch == 3)

        #expect(throws: CeremonyError.alreadySigned(epoch: 2)) {
            _ = try CeremonyEngine.sign(request: requestA, signer: signer, store: store)
        }
        // The refusal moved nothing.
        #expect(store.baseline?.lastSignedEpoch == 3)
    }

    /// A byte-shuffled copy of a signed request is the same ceremony: the
    /// canonical digest is member-order-independent.
    @Test func reorderedReplayIsStillRefused() throws {
        let original = request([member("a", "11"), member("b", "22")])
        let shuffled = request([member("b", "22"), member("a", "11")])
        #expect(original.canonicalDigest == shuffled.canonicalDigest)

        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
        _ = try CeremonyEngine.sign(
            request: original, signer: SoftwareSigner(), store: store)
        #expect(throws: CeremonyError.alreadySigned(epoch: 1)) {
            _ = try CeremonyEngine.sign(
                request: shuffled, signer: SoftwareSigner(), store: store)
        }
    }

    /// Different membership, different digest — the ledger never
    /// over-refuses. Since v2, a request differing ONLY in a capability key
    /// is a different ceremony, and the version lives in the digest's
    /// domain prefix so v1 ledger entries can never collide with v2.
    @Test func distinctRequestsHaveDistinctDigests() {
        #expect(
            request([member("a", "11")]).canonicalDigest
                != request([member("a", "12")]).canonicalDigest)
        #expect(
            request([member("a", "11")]).canonicalDigest
                != request([member("b", "11")]).canonicalDigest)
        #expect(
            request([member("a", "11")], id: "one").canonicalDigest
                != request([member("a", "11")], id: "two").canonicalDigest)
        #expect(
            request([member("a", "11", cap: "d1")]).canonicalDigest
                != request([member("a", "11", cap: "d2")]).canonicalDigest)
        let v1Twin = CeremonyRequest(
            version: 1, ceremonyID: "ceremony-fixed", members: [legacyMember("a", "11")])
        #expect(
            v1Twin.canonicalDigest
                != request([legacyMember("a", "11")]).canonicalDigest)
    }

    /// The validity-refresh path: identical membership under a FRESH
    /// ceremony id is a new ceremony (certs expire — a monthly re-mint
    /// with an unchanged fleet must sign), while replaying the old
    /// artifact stays refused.
    @Test func identicalMembershipUnderAFreshIDSigns() throws {
        let members = [member("a", "11"), member("b", "22")]
        let signer = SoftwareSigner()
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))

        let first = try CeremonyEngine.sign(
            request: request(members, id: "ceremony-1"), signer: signer, store: store)
        #expect(first.epoch == 1)

        let refreshed = try CeremonyEngine.sign(
            request: request(members, id: "ceremony-2"), signer: signer, store: store)
        #expect(refreshed.epoch == 2)

        #expect(throws: CeremonyError.alreadySigned(epoch: 1)) {
            _ = try CeremonyEngine.sign(
                request: request(members, id: "ceremony-1"), signer: signer, store: store)
        }
    }

    /// Baseline loss without the manual confirmation: refused, never
    /// guessed.
    @Test func baselineMissingRefusesWithoutConfirmation() {
        let store = InMemoryBaselineStore(baseline: nil)
        #expect(throws: CeremonyError.baselineMissing) {
            _ = try CeremonyEngine.sign(
                request: request([member("a", "11")]),
                signer: SoftwareSigner(),
                store: store)
        }
        #expect(store.baseline == nil)
    }

    /// The loss path with the manual confirmation signs confirmed + 1 and
    /// starts a fresh ledger.
    @Test func confirmedEpochSignsNextAndRebuildsBaseline() throws {
        let store = InMemoryBaselineStore(baseline: nil)
        let req = request([member("a", "11")])
        let artifacts = try CeremonyEngine.sign(
            request: req,
            signer: SoftwareSigner(),
            store: store,
            confirmedLastSignedEpoch: 5)
        #expect(artifacts.epoch == 6)
        #expect(store.baseline?.lastSignedEpoch == 6)
        #expect(store.baseline?.signedRequestDigests == [req.canonicalDigest: 6])
    }

    /// The stored baseline ALWAYS wins: a supplied confirmation can never
    /// roll live records back.
    @Test func storedBaselineWinsOverConfirmation() throws {
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 9, members: [], signedRequestDigests: [:]))
        let artifacts = try CeremonyEngine.sign(
            request: request([member("a", "11")]),
            signer: SoftwareSigner(),
            store: store,
            confirmedLastSignedEpoch: 2)
        #expect(artifacts.epoch == 10)
    }

    /// A cancelled presence evaluation fails before the baseline moves —
    /// a declined Face ID burns nothing.
    @Test func cancelledSignerMovesNothing() {
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 3, members: [], signedRequestDigests: [:]))
        let req = request([member("a", "11")])
        #expect(throws: CancelledSigner.Cancelled.self) {
            _ = try CeremonyEngine.sign(
                request: req, signer: CancelledSigner(), store: store)
        }
        #expect(store.baseline?.lastSignedEpoch == 3)
        #expect(store.baseline?.signedRequestDigests.isEmpty == true)
    }

    /// A failed persist drops the artifacts (throws) and the retry signs
    /// the SAME epoch — a signed snapshot never leaves the device
    /// unrecorded, and only one recorded snapshot exists per epoch.
    @Test func failedPersistDropsArtifactsAndRetriesSameEpoch() throws {
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 7, members: [], signedRequestDigests: [:]))
        store.failNextSave = true
        let req = request([member("a", "11")])
        #expect(throws: BaselineStoreError.keychain(-1)) {
            _ = try CeremonyEngine.sign(
                request: req, signer: SoftwareSigner(), store: store)
        }
        #expect(store.baseline?.lastSignedEpoch == 7)

        let retried = try CeremonyEngine.sign(
            request: req, signer: SoftwareSigner(), store: store)
        #expect(retried.epoch == 8)
        #expect(store.baseline?.lastSignedEpoch == 8)
    }

    /// The corrupt-baseline recovery path (PR #56 review finding): a
    /// present-but-undecodable baseline is LOSS — without the manual
    /// confirmation the ceremony refuses; with it, it signs confirmed + 1
    /// and the save heals the blob. The advertised recovery never
    /// dead-ends.
    @Test func corruptBaselineRecoversViaTheLossPath() throws {
        let store = InMemoryBaselineStore(
            baseline: Baseline(lastSignedEpoch: 3, members: [], signedRequestDigests: [:]))
        store.corrupt = true
        let req = request([member("a", "11")])

        #expect(throws: CeremonyError.baselineMissing) {
            _ = try CeremonyEngine.sign(
                request: req, signer: SoftwareSigner(), store: store)
        }
        #expect(store.corrupt)

        let artifacts = try CeremonyEngine.sign(
            request: req, signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 5)
        #expect(artifacts.epoch == 6)
        #expect(!store.corrupt)
        #expect(try store.load()?.lastSignedEpoch == 6)
    }
}

struct DiffTable {
    @Test func mixedDiff() {
        let baseline = [member("keep", "11"), member("drop", "22"), member("rekey", "33")]
        let requested = [member("keep", "11"), member("rekey", "44"), member("new", "55")]
        let diff = MembershipDiff.compute(baseline: baseline, requested: requested)

        #expect(diff.added == [member("new", "55")])
        #expect(diff.removed == [member("drop", "22")])
        #expect(diff.unchanged == [member("keep", "11")])
        #expect(
            diff.keyChanged == [
                .init(
                    name: "rekey",
                    oldEndpointIDHex: String(repeating: "33", count: 32),
                    newEndpointIDHex: String(repeating: "44", count: 32))
            ])
        // The helper derives the capability fill from the endpoint fill, so
        // the re-keyed endpoint also re-keys the capability — one member,
        // two distinct key events, neither hidden in the other.
        #expect(
            diff.capabilityKeyChanged == [
                .init(
                    name: "rekey",
                    oldCapabilityPubkeyHex: String(repeating: "c3", count: 32),
                    newCapabilityPubkeyHex: String(repeating: "c4", count: 32))
            ])
        #expect(diff.hasChanges)
    }

    /// The loss-path diff: everything is an addition — removals and
    /// changes are invisible, which is exactly why the loss path warns.
    @Test func emptyBaselineShowsAllAdded() {
        let requested = [member("a", "11"), member("b", "22")]
        let diff = MembershipDiff.compute(baseline: [], requested: requested)
        #expect(diff.added == requested)
        #expect(diff.removed.isEmpty && diff.unchanged.isEmpty && diff.keyChanged.isEmpty)
        // The new members' capability keys arrive as part of the addition —
        // never double-counted as key events.
        #expect(diff.capabilityKeyChanged.isEmpty)
    }

    /// Identical membership is a legitimate validity-refresh re-mint, not
    /// a change.
    @Test func identicalMembershipHasNoChanges() {
        let members = [member("a", "11"), member("b", "22")]
        let diff = MembershipDiff.compute(baseline: members, requested: members)
        #expect(!diff.hasChanges)
        #expect(diff.unchanged == members.sorted { $0.name < $1.name })
    }

    /// Endpoint AND capability hex compare case-insensitively — a
    /// re-serialized request must not fake a key change. (The helper
    /// re-cases the capability fill alongside the endpoint fill.)
    @Test func endpointHexCaseDoesNotFakeAKeyChange() {
        let diff = MembershipDiff.compute(
            baseline: [member("a", "aa")],
            requested: [member("a", "AA")])
        #expect(!diff.hasChanges)
        #expect(diff.unchanged.count == 1)
    }

    /// THE epoch-4 shape (byzantion/3.3): a keyless baseline re-keyed under
    /// identical membership + one new seat. Every standing member is a
    /// capability-key ADDITION — distinctly, never remove+re-add churn, and
    /// never "unchanged"; the new seat is a membership addition only.
    @Test func epoch4RekeyShowsKeyAdditionsDistinctFromMembershipChange() {
        let baseline = [
            legacyMember("mac", "11"), legacyMember("odin", "22"),
            legacyMember("frigg", "33"),
        ]
        let requested = [
            member("mac", "11"), member("odin", "22"), member("frigg", "33"),
            member("stray", "44"),
        ]
        let diff = MembershipDiff.compute(baseline: baseline, requested: requested)

        #expect(diff.added == [member("stray", "44")])
        #expect(diff.removed.isEmpty)
        #expect(diff.keyChanged.isEmpty)
        #expect(diff.unchanged.isEmpty)
        #expect(diff.capabilityKeyChanged.count == 3)
        #expect(diff.capabilityKeyChanged.allSatisfy { $0.isAddition })
        #expect(diff.capabilityKeyChanged.map(\.name) == ["frigg", "mac", "odin"])
        #expect(diff.hasChanges)
    }

    /// A capability ROTATION (a recorded key replaced) is a change, not an
    /// addition — the presentation distinguishes them.
    @Test func capabilityRotationIsAChangeNotAnAddition() {
        let diff = MembershipDiff.compute(
            baseline: [member("a", "11", cap: "d1")],
            requested: [member("a", "11", cap: "d2")])
        #expect(
            diff.capabilityKeyChanged == [
                .init(
                    name: "a",
                    oldCapabilityPubkeyHex: String(repeating: "d1", count: 32),
                    newCapabilityPubkeyHex: String(repeating: "d2", count: 32))
            ])
        #expect(diff.capabilityKeyChanged.allSatisfy { !$0.isAddition })
        #expect(diff.unchanged.isEmpty && diff.keyChanged.isEmpty)
    }

    /// A member changing BOTH keys appears in both key lists — each list
    /// describes one slot; neither swallows the other.
    @Test func bothKeysChangedAppearsInBothLists() {
        let diff = MembershipDiff.compute(
            baseline: [member("a", "11", cap: "d1")],
            requested: [member("a", "22", cap: "d2")])
        #expect(diff.keyChanged.count == 1)
        #expect(diff.capabilityKeyChanged.count == 1)
        #expect(diff.added.isEmpty && diff.removed.isEmpty && diff.unchanged.isEmpty)
    }
}

struct RequestVersionTable {
    private func decode(_ json: String) throws -> CeremonyRequest {
        try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
    }

    /// A well-formed v2 member as JSON: distinct 32-byte endpoint and
    /// capability keys.
    private static func memberJSON(
        _ name: String, endpoint: String, capability: String
    ) -> String {
        #"{"name": ""# + name + #"", "endpoint_id": ""# + String(repeating: endpoint, count: 32)
            + #"", "capability_pubkey": ""# + String(repeating: capability, count: 32) + #""}"#
    }

    private static let goodMember = memberJSON("a", endpoint: "11", capability: "c1")

    @Test func version2Parses() throws {
        let parsed = try decode(
            #"{"version": 2, "ceremony_id": "c-1", "members": ["# + Self.goodMember + "]}")
        #expect(parsed.version == 2)
        #expect(parsed.ceremonyID == "c-1")
        #expect(parsed.members.count == 1)
        #expect(try parsed.members[0].capabilityPubkey() == Data(repeating: 0xC1, count: 32))
    }

    /// Versioned from birth: absent and unknown versions are rejected — and
    /// version 1 is now among the unknowns (byzantion/3.3: the v1 decoder
    /// dropped unknown fields silently, so requiring capability keys HAD to
    /// arrive as a version bump; the refusal names the required version).
    /// The v2 capability-key rules pre-validate on-phone what mint enforces.
    @Test func rejectionTable() {
        let m = Self.goodMember
        let cid = #""ceremony_id": "c-1", "#
        let v1Member =
            #"{"name": "a", "endpoint_id": ""# + String(repeating: "11", count: 32) + #""}"#
        let cases: [(json: String, expected: CeremonyRequestError)] = [
            (#"{"# + cid + #""members": ["# + m + "]}", .unversioned),
            (
                #"{"version": 1, "# + cid + #""members": ["# + v1Member + "]}",
                .unsupportedVersion(1)
            ),
            (#"{"version": 3, "# + cid + #""members": ["# + m + "]}", .unsupportedVersion(3)),
            (#"{"version": 0, "# + cid + #""members": ["# + m + "]}", .unsupportedVersion(0)),
            (#"{"version": 2, "members": ["# + m + "]}", .missingCeremonyID),
            (
                #"{"version": 2, "ceremony_id": "", "members": ["# + m + "]}",
                .missingCeremonyID
            ),
            (#"{"version": 2, "# + cid + #""members": []}"#, .empty),
            (
                #"{"version": 2, "# + cid
                    + #""members": [{"name": "a", "endpoint_id": "beef", "#
                    + #""capability_pubkey": ""# + String(repeating: "c1", count: 32)
                    + #""}]}"#,
                .badEndpointID("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["#
                    + Self.memberJSON("", endpoint: "11", capability: "c1") + "]}",
                .badName
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["# + m + ", "
                    + Self.memberJSON("a", endpoint: "22", capability: "c2") + "]}",
                .duplicateName("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["# + m + ", "
                    + Self.memberJSON("b", endpoint: "11", capability: "c2") + "]}",
                .duplicateEndpointID("b")
            ),
            // The capability-key rules, one refusal per rule: absent, empty,
            // malformed (non-hex, wrong length), endpoint-unified (case-
            // insensitively), duplicated across members.
            (
                #"{"version": 2, "# + cid + #""members": ["# + v1Member + "]}",
                .missingCapabilityKey("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": [{"name": "a", "endpoint_id": ""#
                    + String(repeating: "11", count: 32) + #"", "capability_pubkey": ""}]}"#,
                .missingCapabilityKey("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": [{"name": "a", "endpoint_id": ""#
                    + String(repeating: "11", count: 32)
                    + #"", "capability_pubkey": "beef"}]}"#,
                .badCapabilityKey("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["#
                    + Self.memberJSON("a", endpoint: "11", capability: "zz") + "]}",
                .badCapabilityKey("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["#
                    + Self.memberJSON("a", endpoint: "11", capability: "11") + "]}",
                .capabilityEqualsEndpoint("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["#
                    + Self.memberJSON("a", endpoint: "aa", capability: "AA") + "]}",
                .capabilityEqualsEndpoint("a")
            ),
            (
                #"{"version": 2, "# + cid + #""members": ["# + m + ", "
                    + Self.memberJSON("b", endpoint: "22", capability: "c1") + "]}",
                .duplicateCapabilityKey("b")
            ),
        ]
        for (json, expected) in cases {
            #expect(throws: expected) { _ = try decode(json) }
        }
    }

    /// The wrong-version refusal NAMES the required version — the operator
    /// holding a stale composer learns what to regenerate, not just "no".
    @Test func versionRefusalNamesTheRequiredVersion() {
        let text = presentableDescription(CeremonyRequestError.unsupportedVersion(1))
        #expect(text.contains("version 1"))
        #expect(text.contains("understands version 2"))
    }
}

/// The additive on-phone baseline growth (byzantion/3.3): a pre-3.3 stored
/// baseline — members without capability keys — still decodes; the field
/// arrives nil and the next signed baseline records it.
struct BaselineCompat {
    @Test func legacyBaselineDecodesWithNilCapabilityKeys() throws {
        let legacy = #"{"lastSignedEpoch": 3, "members": [{"name": "mac", "endpoint_id": ""#
            + String(repeating: "11", count: 32)
            + #""}], "signedRequestDigests": {"abc": 2}}"#
        let baseline = try JSONDecoder().decode(Baseline.self, from: Data(legacy.utf8))
        #expect(baseline.lastSignedEpoch == 3)
        #expect(baseline.members == [legacyMember("mac", "11")])
        #expect(baseline.members[0].capabilityPubkeyHex == nil)
        #expect(baseline.signedRequestDigests == ["abc": 2])
    }

    /// Round-trip: a baseline whose members carry capability keys encodes
    /// and decodes them (the post-epoch-4 stored shape).
    @Test func keyedBaselineRoundTrips() throws {
        let baseline = Baseline(
            lastSignedEpoch: 4,
            members: [member("mac", "11")],
            signedRequestDigests: [:])
        let decoded = try JSONDecoder().decode(
            Baseline.self, from: JSONEncoder().encode(baseline))
        #expect(decoded == baseline)
        #expect(
            decoded.members[0].capabilityPubkeyHex == String(repeating: "c1", count: 32))
    }
}

struct FingerprintConformance {
    /// The pinned cross-tool check: RootFingerprint.short over the FIXED
    /// Rust vector key must equal the runbook's shell recipe —
    ///   shasum -a 256 root-pub.sec1 | cut -c1-16
    /// — grouped in fours. The pinned value was computed by that recipe.
    @Test(.enabled(if: vectorsDir != nil))
    func shortFingerprintMatchesTheShellRecipe() throws {
        let dir = URL(fileURLWithPath: try #require(vectorsDir))
        let rootPub = try Data(contentsOf: dir.appendingPathComponent("root-pub.sec1"))
        #expect(RootFingerprint.short(x963: rootPub) == "4269 8894 31e3 1319")
    }

    @Test func qrPayloadIsTheFullKeyHex() {
        let key = Data((0..<65).map { UInt8($0) })
        let payload = RootFingerprint.qrPayload(x963: key)
        #expect(payload.count == 130)
        #expect(payload == key.hexString)
    }
}

/// The byzantion/2.4 run-surfaced presentation fix: the live replay refusal
/// alerted "alreadySigned(epoch: 2)" — the bare enum case — because the
/// model's catch sites rendered String(describing:), leaving every designed
/// LocalizedError message unreachable.
struct ErrorPresentation {
    @Test func designedMessagesReachTheAlert() {
        let text = presentableDescription(CeremonyError.alreadySigned(epoch: 2))
        #expect(text.contains("already signed as epoch 2"))
        #expect(!text.contains("alreadySigned("))
    }

    @Test func foreignErrorsKeepTheirRawDetail() {
        struct Opaque: Error {}
        #expect(presentableDescription(Opaque()).contains("Opaque"))
    }
}

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]
