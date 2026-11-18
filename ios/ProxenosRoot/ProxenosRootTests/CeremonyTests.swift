// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The ceremony matrix (byzantion/2.3; v4 as of gortyn/1.1 — software P-256
// keys, the simulator has no Secure Enclave): the monotonic-guard table
// (now with the ADR 0030 epoch floor + identity rules), the store guard
// (decision 16), the diff table (key-continuity + the petname-collision
// flag), the request-version table, and the fingerprint conformance. The
// epoch>1 SNAPSHOT BYTES are verified by the production crate via the
// committed fixture (produceSwiftFixture + the Rust gate test) — not here.

import CryptoKit
import Foundation
import ProxenosMeshCertFFI
import Testing

@testable import ProxenosRoot

/// A canonical fixture uuid — a synthetic patterned literal whose tail
/// spells the mnemonic in ASCII hex (the pre-v4 fixtures were the bare
/// names); real allocation is the phone's CSPRNG.
func fixtureUUID(_ mnemonic: String) -> String {
    let hex = mnemonic.utf8.map { String(format: "%02x", $0) }.joined()
    precondition(hex.count <= 12, "mnemonic too long for the tail")
    let tail = String(repeating: "0", count: 12 - hex.count) + hex
    return "00000000-0000-4000-8000-" + tail
}

/// The capability key a `fill` stands for, as lowercase hex.
///
/// These fixtures used to spell the key as the fill repeated to 32 bytes,
/// which was legal while cert tag 9 was opaque bytes. The weak-key hardening
/// requires an Ed25519 point of exactly prime order, so the fill is now the
/// SEED and this returns the derived `[s]B` — every mint in this suite goes
/// through the FFI, which refuses anything else.
///
/// Derivation is from the LOWERCASED fill, so a re-cased fill still names the
/// same key (hex case is not identity); distinct fills still give distinct
/// keys, and the same fill always gives the same key.
private func fixtureCapabilityHex(_ fill: String) -> String {
    let unit = Array(fill.lowercased().utf8)
    var seed = Data()
    while seed.count < 32 { seed.append(unit[seed.count % unit.count]) }
    // `try!`: the seed is always exactly 32 bytes by construction.
    let key = try! Curve25519.Signing.PrivateKey(rawRepresentation: seed)
    return key.publicKey.rawRepresentation.map { String(format: "%02x", $0) }.joined()
}

/// A v4 `existing` member: the capability fill defaults to `c` + the
/// endpoint fill's last character, so distinct endpoints get distinct
/// capability keys and a re-cased endpoint fill names the same capability
/// key.
private func existing(
    _ mnemonic: String, _ fill: String, cap: String? = nil
) -> CeremonyRequest.Existing {
    .init(
        uuid: fixtureUUID(mnemonic),
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: fixtureCapabilityHex(cap ?? "c\(fill.last!)"))
}

/// The same member as the BASELINE records it (the signed-set shape;
/// `name` holds the uuid).
private func member(
    _ mnemonic: String, _ fill: String, cap: String? = nil
) -> CeremonyRequest.Member {
    .init(
        name: fixtureUUID(mnemonic),
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: fixtureCapabilityHex(cap ?? "c\(fill.last!)"))
}

/// A NAME-era baseline member (the pre-v4 stored shape — `name` is the
/// operator-typed name, possibly without a capability key).
private func legacyMember(
    _ name: String, _ fill: String, cap: String? = nil
) -> CeremonyRequest.Member {
    .init(
        name: name,
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: cap.map(fixtureCapabilityHex))
}

/// A v4 `new` member.
private func newMember(
    _ fill: String, cap: String? = nil, petname: String? = nil
) -> CeremonyRequest.New {
    .init(
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: fixtureCapabilityHex(cap ?? "c\(fill.last!)"),
        proposedPetname: petname)
}

/// A canonical relay entry — the fsn1 shape by default.
private func relay(
    _ name: String = "fsn1",
    url: String? = nil,
    region: String? = "eu-fsn1"
) -> CeremonyRequest.Relay {
    .init(
        name: name,
        url: url ?? "https://\(name).relay.proxenos.systems",
        region: region)
}

private func request(
    existing existingMembers: [CeremonyRequest.Existing] = [],
    new newMembers: [CeremonyRequest.New] = [],
    id: String = "ceremony-fixed",
    installedEpoch: UInt64 = 0,
    relays: [CeremonyRequest.Relay] = []
) -> CeremonyRequest {
    CeremonyRequest(
        version: 4, ceremonyID: id, installedEpoch: installedEpoch,
        existing: existingMembers, new: newMembers, relays: relays)
}

private func baseline(
    epoch: UInt64,
    members: [CeremonyRequest.Member] = [],
    digests: [String: UInt64] = [:],
    petnames: [String: String]? = nil,
    tombstones: [Baseline.Tombstone]? = nil
) -> Baseline {
    Baseline(
        lastSignedEpoch: epoch, members: members, signedRequestDigests: digests,
        petnames: petnames, tombstones: tombstones)
}

/// Deterministic uuids for supplied-allocation tests.
private let allocA = fixtureUUID("a10c-a")
private let allocB = fixtureUUID("a10c-b")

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
    /// stored last-signed epoch, one ceremony signs exactly the next one
    /// (`installed_epoch` here equals the stored epoch — the healthy-fleet
    /// shape, floor satisfied at the boundary).
    @Test(arguments: [UInt64(0), 1, 41, 999_999])
    func signsExactlyLastSignedPlusOne(lastSigned: UInt64) throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: lastSigned))
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], installedEpoch: lastSigned),
            signer: SoftwareSigner(),
            store: store)
        #expect(artifacts.epoch == lastSigned + 1)
        #expect(store.baseline?.lastSignedEpoch == lastSigned + 1)
    }

    /// THE ANTI-ROLLBACK FLOOR (ADR 0030 d5/d11): a phone whose records
    /// are BEHIND the fleet's installed epoch refuses — never skips ahead
    /// (a skipped-ahead epoch would still sign from stale members and a
    /// stale tombstone set). The boundary discriminates: signing epoch ==
    /// installed refuses; installed == last-signed passes.
    @Test func epochFloorRefusesWhenBehindTheFleet() throws {
        let signer = SoftwareSigner()
        // Behind by three: refuse, naming both epochs.
        var store = InMemoryBaselineStore(baseline: baseline(epoch: 5))
        #expect(throws: CeremonyError.epochBehindFleet(signing: 6, installed: 8)) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 8),
                signer: signer, store: store)
        }
        #expect(store.baseline?.lastSignedEpoch == 5, "the refusal moved nothing")

        // The exact boundary: signing 6 against installed 6 still refuses…
        store = InMemoryBaselineStore(baseline: baseline(epoch: 5))
        #expect(throws: CeremonyError.epochBehindFleet(signing: 6, installed: 6)) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 6),
                signer: signer, store: store)
        }

        // …and installed == last-signed (the healthy fleet) signs.
        store = InMemoryBaselineStore(baseline: baseline(epoch: 5))
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], installedEpoch: 5),
            signer: signer, store: store)
        #expect(artifacts.epoch == 6)
    }

    /// The floor applies on the LOSS PATH too: a confirmed epoch behind
    /// the fleet's installed epoch refuses — the operator's confirmation
    /// is itself stale.
    @Test func epochFloorAppliesOnTheLossPath() throws {
        let store = InMemoryBaselineStore(baseline: nil)
        #expect(throws: CeremonyError.epochBehindFleet(signing: 6, installed: 8)) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 8),
                signer: SoftwareSigner(), store: store,
                confirmedLastSignedEpoch: 5, confirmedLastSignedGrantSeq: 0)
        }
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], installedEpoch: 5),
            signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 5, confirmedLastSignedGrantSeq: 0)
        #expect(artifacts.epoch == 6)
    }

    /// ADR 0030 decision 9: no trust-the-composer recovery. With no
    /// baseline (or a corrupt one), a request carrying `existing` members
    /// refuses — only the all-new identity-reset shape signs from a
    /// confirmed epoch.
    @Test func lossPathRefusesExistingMembers() {
        let missing = InMemoryBaselineStore(baseline: nil)
        #expect(throws: CeremonyError.existingMembersWithoutBaseline) {
            _ = try CeremonyEngine.sign(
                request: request(existing: [existing("dev-a", "11")], installedEpoch: 0),
                signer: SoftwareSigner(), store: missing,
                confirmedLastSignedEpoch: 5)
        }
        let corrupt = InMemoryBaselineStore(baseline: baseline(epoch: 3))
        corrupt.corrupt = true
        #expect(throws: CeremonyError.existingMembersWithoutBaseline) {
            _ = try CeremonyEngine.sign(
                request: request(existing: [existing("dev-a", "11")], installedEpoch: 0),
                signer: SoftwareSigner(), store: corrupt,
                confirmedLastSignedEpoch: 5)
        }
    }

    /// An `existing` entry must name a CURRENT baseline member; an
    /// unknown identity refuses by name.
    @Test func existingMustBeInTheBaseline() {
        let store = InMemoryBaselineStore(
            baseline: baseline(epoch: 3, members: [member("dev-a", "11")]))
        #expect(throws: CeremonyError.existingNotInBaseline(fixtureUUID("dev-b"))) {
            _ = try CeremonyEngine.sign(
                request: request(
                    existing: [existing("dev-a", "11"), existing("dev-b", "22")],
                    installedEpoch: 3),
                signer: SoftwareSigner(), store: store)
        }
    }

    /// A TOMBSTONED identity presented as `existing` refuses by name —
    /// G5's revival, detected on this phone rather than merely forbidden.
    @Test func tombstonedIdentityRefusesByName() {
        let store = InMemoryBaselineStore(
            baseline: baseline(
                epoch: 3, members: [member("dev-a", "11")],
                tombstones: [.init(uuid: fixtureUUID("dev-b"), lastPetname: "odin")]))
        #expect(throws: CeremonyError.identityTombstoned(fixtureUUID("dev-b"))) {
            _ = try CeremonyEngine.sign(
                request: request(
                    existing: [existing("dev-a", "11"), existing("dev-b", "22")],
                    installedEpoch: 3),
                signer: SoftwareSigner(), store: store)
        }
    }

    /// Supplied (import-time) allocations bind exactly; the backstop
    /// refuses a collision with the baseline ∪ tombstones — loudly, never
    /// a silent re-draw — and a non-canonical or miscounted supply
    /// refuses too.
    @Test func suppliedAllocationsBindAndTheBackstopRefuses() throws {
        let tombstoned = fixtureUUID("dev-t")
        let store = InMemoryBaselineStore(
            baseline: baseline(
                epoch: 0, members: [member("dev-a", "11")],
                tombstones: [.init(uuid: tombstoned, lastPetname: nil)]))
        let req = request(
            existing: [existing("dev-a", "11")], new: [newMember("22")],
            installedEpoch: 0)

        let artifacts = try CeremonyEngine.sign(
            request: req, signer: SoftwareSigner(), store: store,
            allocatedNewUUIDs: [allocA])
        #expect(artifacts.allocatedUUIDs == [allocA])
        #expect(store.baseline?.members.map(\.name).contains(allocA) == true)

        // Collision with a tombstone refuses (fresh store per arm).
        let store2 = InMemoryBaselineStore(
            baseline: baseline(
                epoch: 0, members: [member("dev-a", "11")],
                tombstones: [.init(uuid: tombstoned, lastPetname: nil)]))
        #expect(throws: DeviceIdentity.AllocationError.collision(tombstoned)) {
            _ = try CeremonyEngine.sign(
                request: req, signer: SoftwareSigner(), store: store2,
                allocatedNewUUIDs: [tombstoned])
        }
        #expect(throws: CeremonyError.allocatedNotCanonical("odin-dev")) {
            _ = try CeremonyEngine.sign(
                request: req, signer: SoftwareSigner(), store: store2,
                allocatedNewUUIDs: ["odin-dev"])
        }
        #expect(throws: CeremonyError.allocationMismatch(expected: 1, got: 2)) {
            _ = try CeremonyEngine.sign(
                request: req, signer: SoftwareSigner(), store: store2,
                allocatedNewUUIDs: [allocA, allocB])
        }
    }

    /// Without a supplied allocation the engine allocates: canonical,
    /// distinct, recorded in the signed membership.
    @Test func engineAllocatesWhenNotSupplied() throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 0))
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11"), newMember("22")], installedEpoch: 0),
            signer: SoftwareSigner(), store: store)
        #expect(artifacts.allocatedUUIDs.count == 2)
        #expect(artifacts.allocatedUUIDs.allSatisfy(DeviceIdentity.isCanonicalDeviceUUID))
        #expect(artifacts.allocatedUUIDs[0] != artifacts.allocatedUUIDs[1])
        #expect(
            Set(store.baseline?.members.map(\.name) ?? [])
                == Set(artifacts.allocatedUUIDs))
    }

    /// Petnames (edited or proposed) land in the map keyed by the
    /// allocated identity; an edited value is re-bounded at accept — the
    /// authoritative check of the composer-side rule.
    @Test func petnamesLandInTheMapAndAreRebounded() throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 0))
        _ = try CeremonyEngine.sign(
            request: request(
                new: [newMember("11", petname: "proposal"), newMember("22")],
                installedEpoch: 0),
            signer: SoftwareSigner(), store: store,
            allocatedNewUUIDs: [allocA, allocB],
            newMemberPetnames: ["edited", nil])
        #expect(store.baseline?.petnames?[allocA] == "edited")
        #expect(store.baseline?.petnames?[allocB] == nil)

        let store2 = InMemoryBaselineStore(baseline: baseline(epoch: 0))
        #expect(throws: CeremonyRequestError.self) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 0),
                signer: SoftwareSigner(), store: store2,
                allocatedNewUUIDs: [allocA],
                newMemberPetnames: [String(repeating: "x", count: 65)])
        }
        #expect(store2.baseline?.lastSignedEpoch == 0, "the refusal moved nothing")
    }

    /// Removed members TOMBSTONE with their last petname: a mapped
    /// petname moves onto the tombstone; a name-era identifier records
    /// ITSELF (it was the human handle — the transition shape); an
    /// unmapped canonical identity records none. The petname map drops
    /// the removed entries.
    @Test func removedMembersTombstoneWithTheirLastPetname() throws {
        let store = InMemoryBaselineStore(
            baseline: baseline(
                epoch: 4,
                members: [
                    member("dev-a", "11"), member("dev-b", "22"),
                    legacyMember("mac", "33", cap: "c3"),
                ],
                petnames: [fixtureUUID("dev-a"): "alpha", fixtureUUID("dev-b"): "bravo"]))
        _ = try CeremonyEngine.sign(
            request: request(existing: [existing("dev-a", "11")], installedEpoch: 4),
            signer: SoftwareSigner(), store: store)
        let tombstones = store.baseline?.tombstones ?? []
        #expect(
            tombstones.contains(
                .init(uuid: fixtureUUID("dev-b"), lastPetname: "bravo")))
        #expect(tombstones.contains(.init(uuid: "mac", lastPetname: "mac")))
        #expect(store.baseline?.petnames == [fixtureUUID("dev-a"): "alpha"])
    }

    /// The replayed lower request is refused mechanically, naming the epoch
    /// it was signed as — the 2.4 capstone shape: sign A, sign B (a
    /// membership change), replay A. The ledger, not the last digest,
    /// catches it.
    @Test func replayedLowerRequestRefused() throws {
        let requestA = request(
            new: [newMember("11"), newMember("22")], id: "ceremony-a", installedEpoch: 1)
        let requestB = request(new: [newMember("11")], id: "ceremony-b", installedEpoch: 1)
        let signer = SoftwareSigner()
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 1))

        #expect(
            try CeremonyEngine.sign(request: requestA, signer: signer, store: store).epoch
                == 2)
        #expect(
            try CeremonyEngine.sign(request: requestB, signer: signer, store: store).epoch
                == 3)

        #expect(throws: CeremonyError.alreadySigned(epoch: 2)) {
            _ = try CeremonyEngine.sign(request: requestA, signer: signer, store: store)
        }
        // The refusal moved nothing.
        #expect(store.baseline?.lastSignedEpoch == 3)
    }

    /// A byte-shuffled copy of a signed request is the same ceremony: the
    /// canonical digest is member-order-independent (both arrays).
    @Test func reorderedReplayIsStillRefused() throws {
        let original = request(
            existing: [existing("dev-a", "11"), existing("dev-b", "22")],
            new: [newMember("33"), newMember("44")],
            installedEpoch: 0)
        let shuffled = request(
            existing: [existing("dev-b", "22"), existing("dev-a", "11")],
            new: [newMember("44"), newMember("33")],
            installedEpoch: 0)
        #expect(original.canonicalDigest == shuffled.canonicalDigest)

        let allNew = request(new: [newMember("11"), newMember("22")], installedEpoch: 0)
        let allNewShuffled = request(
            new: [newMember("22"), newMember("11")], installedEpoch: 0)
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 0))
        _ = try CeremonyEngine.sign(
            request: allNew, signer: SoftwareSigner(), store: store)
        #expect(throws: CeremonyError.alreadySigned(epoch: 1)) {
            _ = try CeremonyEngine.sign(
                request: allNewShuffled, signer: SoftwareSigner(), store: store)
        }
    }

    /// Different content, different digest — the ledger never
    /// over-refuses. v4 deltas that make a DIFFERENT ceremony: the id,
    /// either key of any member, a proposed petname, the REQUIRED
    /// installed_epoch, the relay ceiling, and WHICH ARRAY a member sits
    /// in. The version lives in the domain prefix, so v1–v3 ledger
    /// entries can never collide with v4.
    @Test func distinctRequestsHaveDistinctDigests() {
        let base = request(new: [newMember("11")], installedEpoch: 3)
        #expect(
            base.canonicalDigest
                != request(new: [newMember("12")], installedEpoch: 3).canonicalDigest)
        #expect(
            base.canonicalDigest
                != request(new: [newMember("11")], id: "two", installedEpoch: 3)
                .canonicalDigest)
        #expect(
            base.canonicalDigest
                != request(new: [newMember("11", cap: "d2")], installedEpoch: 3)
                .canonicalDigest)
        #expect(
            base.canonicalDigest
                != request(new: [newMember("11", petname: "odin")], installedEpoch: 3)
                .canonicalDigest)
        // The floor folds: two requests differing ONLY in installed_epoch
        // are different ceremonies (a replayed file cannot ride a fresher
        // floor).
        #expect(
            base.canonicalDigest
                != request(new: [newMember("11")], installedEpoch: 4).canonicalDigest)
        // Which ARRAY a member's keys sit in is digest-relevant: existing
        // dev-a vs new with the same keys differ.
        #expect(
            request(existing: [existing("dev-a", "11")], installedEpoch: 3).canonicalDigest
                != request(new: [newMember("11", cap: "c1")], installedEpoch: 3)
                .canonicalDigest)
        // Relays: presence, url, and region all fold; order does not.
        #expect(
            base.canonicalDigest
                != request(new: [newMember("11")], installedEpoch: 3, relays: [relay()])
                .canonicalDigest)
        #expect(
            request(new: [newMember("11")], installedEpoch: 3, relays: [relay()])
                .canonicalDigest
                != request(
                    new: [newMember("11")], installedEpoch: 3,
                    relays: [relay(url: "https://fsn1.example.com")]
                ).canonicalDigest)
        #expect(
            request(
                new: [newMember("11")], installedEpoch: 3,
                relays: [relay("fsn1"), relay("hel1")]
            ).canonicalDigest
                == request(
                    new: [newMember("11")], installedEpoch: 3,
                    relays: [relay("hel1"), relay("fsn1")]
                ).canonicalDigest)
        // Version-prefix separation vs v1–v3 twins of the same content.
        for version in [1, 2, 3] {
            let twin = CeremonyRequest(
                version: version, ceremonyID: "ceremony-fixed", installedEpoch: 3,
                existing: [], new: [newMember("11")], relays: [])
            #expect(twin.canonicalDigest != base.canonicalDigest)
        }
    }

    /// The signed ceiling lands in the baseline (byzantion/5.2): the next
    /// diff compares against what THIS phone last signed, relays included.
    @Test func relayCeilingPersistsIntoTheBaseline() throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 0))
        let ceiling = [relay()]
        _ = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], installedEpoch: 0, relays: ceiling),
            signer: SoftwareSigner(),
            store: store)
        #expect(store.baseline?.relays == ceiling)

        // A LAN-only ceremony records the EMPTY set — distinguishable from
        // the pre-phase-5 nil (never-recorded).
        _ = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "ceremony-2", installedEpoch: 1),
            signer: SoftwareSigner(),
            store: store)
        #expect(store.baseline?.relays == [])
    }

    /// The validity-refresh path: identical membership under a FRESH
    /// ceremony id is a new ceremony (certs expire — a monthly re-mint
    /// with an unchanged fleet must sign), while replaying the old
    /// artifact stays refused. Post-v4 the refresh carries the members as
    /// `existing` (their identities persist).
    @Test func identicalMembershipUnderAFreshIDSigns() throws {
        let signer = SoftwareSigner()
        let store = InMemoryBaselineStore(
            baseline: baseline(
                epoch: 0, members: [member("dev-a", "11"), member("dev-b", "22")]))
        let members = [existing("dev-a", "11"), existing("dev-b", "22")]

        let first = try CeremonyEngine.sign(
            request: request(existing: members, id: "ceremony-1", installedEpoch: 0),
            signer: signer, store: store)
        #expect(first.epoch == 1)

        let refreshed = try CeremonyEngine.sign(
            request: request(existing: members, id: "ceremony-2", installedEpoch: 1),
            signer: signer, store: store)
        #expect(refreshed.epoch == 2)

        #expect(throws: CeremonyError.alreadySigned(epoch: 1)) {
            _ = try CeremonyEngine.sign(
                request: request(existing: members, id: "ceremony-1", installedEpoch: 0),
                signer: signer, store: store)
        }
    }

    /// Baseline loss without the manual confirmation: refused, never
    /// guessed.
    @Test func baselineMissingRefusesWithoutConfirmation() {
        let store = InMemoryBaselineStore(baseline: nil)
        #expect(throws: CeremonyError.baselineMissing) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 0),
                signer: SoftwareSigner(),
                store: store)
        }
        #expect(store.baseline == nil)
    }

    /// The loss path with BOTH manual counter confirmations signs epoch + 1
    /// and starts a fresh ledger without resetting the grant counter.
    @Test func confirmedEpochSignsNextAndRebuildsBaseline() throws {
        let store = InMemoryBaselineStore(baseline: nil)
        let req = request(new: [newMember("11")], installedEpoch: 5)
        let artifacts = try CeremonyEngine.sign(
            request: req,
            signer: SoftwareSigner(),
            store: store,
            confirmedLastSignedEpoch: 5, confirmedLastSignedGrantSeq: 0)
        #expect(artifacts.epoch == 6)
        #expect(store.baseline?.lastSignedEpoch == 6)
        #expect(store.baseline?.signedRequestDigests == [req.canonicalDigest: 6])
    }

    /// The stored baseline ALWAYS wins: a supplied confirmation can never
    /// roll live records back.
    @Test func storedBaselineWinsOverConfirmation() throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 9))
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], installedEpoch: 9),
            signer: SoftwareSigner(),
            store: store,
            confirmedLastSignedEpoch: 2)
        #expect(artifacts.epoch == 10)
    }

    /// A cancelled presence evaluation fails before the baseline moves —
    /// a declined Face ID burns nothing.
    @Test func cancelledSignerMovesNothing() {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 3))
        #expect(throws: CancelledSigner.Cancelled.self) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 3),
                signer: CancelledSigner(), store: store)
        }
        #expect(store.baseline?.lastSignedEpoch == 3)
        #expect(store.baseline?.signedRequestDigests.isEmpty == true)
    }

    /// A failed persist drops the artifacts (throws) and the retry signs
    /// the SAME epoch — a signed snapshot never leaves the device
    /// unrecorded, and only one recorded snapshot exists per epoch.
    @Test func failedPersistDropsArtifactsAndRetriesSameEpoch() throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 7))
        store.failNextSave = true
        let req = request(new: [newMember("11")], installedEpoch: 7)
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
    /// dead-ends. (A REGRESSED baseline is NOT loss — see StoreGuard.)
    @Test func corruptBaselineRecoversViaTheLossPath() throws {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 3))
        store.corrupt = true
        let req = request(new: [newMember("11")], installedEpoch: 5)

        #expect(throws: CeremonyError.baselineMissing) {
            _ = try CeremonyEngine.sign(
                request: req, signer: SoftwareSigner(), store: store)
        }
        #expect(store.corrupt)

        let artifacts = try CeremonyEngine.sign(
            request: req, signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 5, confirmedLastSignedGrantSeq: 0)
        #expect(artifacts.epoch == 6)
        #expect(!store.corrupt)
        #expect(try store.load()?.lastSignedEpoch == 6)
    }
}

/// The decision-16 store guard: the monotonic quantities a legitimate
/// baseline can never take backwards, each proved to fire INDEPENDENTLY,
/// plus the load path's routing (corrupt vs regressed vs ok) through the
/// factored `decodeGuarded` seam the keychain store calls.
struct StoreGuard {
    private func anchor(
        epoch: UInt64 = 0, digests: Set<String> = [], tombstones: Set<String> = []
    ) -> BaselineAnchor {
        BaselineAnchor(
            lastSignedEpoch: epoch, signedRequestDigestKeys: digests,
            tombstoneUUIDs: tombstones)
    }

    @Test func epochRegressionRefusesIndependently() {
        let anchor = anchor(epoch: 5)
        #expect(anchor.regression(of: baseline(epoch: 4))?.contains("epoch") == true)
        #expect(anchor.regression(of: baseline(epoch: 5)) == nil)
        #expect(anchor.regression(of: baseline(epoch: 6)) == nil)
    }

    @Test func ledgerShrinkAndSubstitutionRefuseIndependently() {
        let anchor = anchor(epoch: 0, digests: ["a", "b"])
        // Shrunken: an entry lost.
        #expect(
            anchor.regression(of: baseline(epoch: 0, digests: ["a": 1]))?
                .contains("replay") == true)
        // SUBSTITUTED at the same size: still a loss of "b" — full sets,
        // not counts, so a swapped ledger that re-arms a specific replay
        // trips too.
        #expect(
            anchor.regression(of: baseline(epoch: 0, digests: ["a": 1, "c": 2]))?
                .contains("replay") == true)
        // Superset: fine.
        #expect(
            anchor.regression(
                of: baseline(epoch: 0, digests: ["a": 1, "b": 2, "c": 3])) == nil)
    }

    @Test func tombstoneShrinkRefusesIndependently() {
        let anchor = anchor(epoch: 0, tombstones: [fixtureUUID("dev-t")])
        #expect(
            anchor.regression(of: baseline(epoch: 0))?.contains("tombstone") == true)
        #expect(
            anchor.regression(
                of: baseline(
                    epoch: 0,
                    tombstones: [.init(uuid: fixtureUUID("dev-t"), lastPetname: nil)]))
                == nil)
    }

    @Test func advancedIsAMonotonicUnion() {
        let advanced = anchor(epoch: 5, digests: ["a"], tombstones: ["t"])
            .advanced(
                by: baseline(
                    epoch: 4, digests: ["b": 4],
                    tombstones: [.init(uuid: "u", lastPetname: nil)]))
        #expect(advanced.lastSignedEpoch == 5)
        #expect(advanced.signedRequestDigestKeys == ["a", "b"])
        #expect(advanced.tombstoneUUIDs == ["t", "u"])
    }

    /// The load path's routing: undecodable → corrupt (the loss path);
    /// decodable-but-backwards → regressed (the LOUD identity event —
    /// never mapped to loss); an undecodable ANCHOR never blocks the
    /// baseline; ok → the baseline.
    @Test func loadPathRoutesCorruptAndRegressedDistinctly() throws {
        let good = baseline(epoch: 5)
        let goodData = try JSONEncoder().encode(good)
        let anchorAhead = try JSONEncoder().encode(anchor(epoch: 9))
        let anchorBehind = try JSONEncoder().encode(anchor(epoch: 3))

        #expect(throws: BaselineStoreError.corrupt) {
            _ = try KeychainBaselineStore.decodeGuarded(
                baselineData: Data("not json".utf8), anchorData: nil)
        }
        #expect {
            _ = try KeychainBaselineStore.decodeGuarded(
                baselineData: goodData, anchorData: anchorAhead)
        } throws: { error in
            guard case BaselineStoreError.regressed = error else { return false }
            return true
        }
        #expect(
            try KeychainBaselineStore.decodeGuarded(
                baselineData: goodData, anchorData: anchorBehind) == good)
        #expect(
            try KeychainBaselineStore.decodeGuarded(
                baselineData: goodData, anchorData: Data("junk".utf8)) == good)
        #expect(
            try KeychainBaselineStore.decodeGuarded(
                baselineData: goodData, anchorData: nil) == good)
    }

    /// The engine REFUSES on a regressed store — regression is never
    /// mapped to the loss path the way corruption is (a present-but-
    /// backwards baseline must not become signable via a typed epoch).
    @Test func engineRefusesARegressedStoreLoudly() {
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 3))
        store.regressedReason = "test regression"
        #expect(throws: BaselineStoreError.regressed("test regression")) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], installedEpoch: 0),
                signer: SoftwareSigner(), store: store,
                confirmedLastSignedEpoch: 9)
        }
        #expect(store.baseline?.lastSignedEpoch == 3)
    }
}

struct DiffTable {
    @Test func mixedDiff() {
        let base = [member("keep", "11"), member("drop", "22"), member("rekey", "33")]
        let diff = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [],
            existing: [existing("keep", "11"), existing("rekey", "44")],
            new: [newMember("55", petname: "fresh")],
            requestedRelays: [])

        #expect(diff.newMembers.count == 1)
        #expect(diff.newMembers[0].proposedPetname == "fresh")
        #expect(diff.newMembers[0].continuityOfUUID == nil)
        #expect(diff.removed == [member("drop", "22")])
        #expect(diff.unchanged == [member("keep", "11")])
        #expect(
            diff.keyChanged == [
                .init(
                    uuid: fixtureUUID("rekey"),
                    oldEndpointIDHex: String(repeating: "33", count: 32),
                    newEndpointIDHex: String(repeating: "44", count: 32))
            ])
        // The helper derives the capability fill from the endpoint fill, so
        // the re-keyed endpoint also re-keys the capability — one member,
        // two distinct key events, neither hidden in the other.
        #expect(
            diff.capabilityKeyChanged == [
                .init(
                    uuid: fixtureUUID("rekey"),
                    oldCapabilityPubkeyHex: fixtureCapabilityHex("c3"),
                    newCapabilityPubkeyHex: fixtureCapabilityHex("c4"))
            ])
        #expect(diff.hasChanges)
    }

    /// The loss-path diff: everything is an addition — removals and
    /// changes are invisible, which is exactly why the loss path warns.
    @Test func emptyBaselineShowsAllNew() {
        let diff = MembershipDiff.compute(
            baseline: [], baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [],
            existing: [], new: [newMember("11"), newMember("22")],
            requestedRelays: [])
        #expect(diff.newMembers.count == 2)
        #expect(diff.newMembers.allSatisfy { $0.continuityOfUUID == nil })
        #expect(diff.removed.isEmpty && diff.unchanged.isEmpty && diff.keyChanged.isEmpty)
        #expect(diff.capabilityKeyChanged.isEmpty)
    }

    /// Identical membership is a legitimate validity-refresh re-mint, not
    /// a change.
    @Test func identicalMembershipHasNoChanges() {
        let base = [member("dev-a", "11"), member("dev-b", "22")]
        let diff = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [],
            existing: [existing("dev-a", "11"), existing("dev-b", "22")], new: [],
            requestedRelays: [])
        #expect(!diff.hasChanges)
        #expect(diff.unchanged == base.sorted { $0.name < $1.name })
    }

    /// Endpoint AND capability hex compare case-insensitively — a
    /// re-serialized request must not fake a key change.
    @Test func endpointHexCaseDoesNotFakeAKeyChange() {
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "aa")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: [],
            existing: [existing("dev-a", "AA")], new: [],
            requestedRelays: [])
        #expect(!diff.hasChanges)
        #expect(diff.unchanged.count == 1)
    }

    /// A capability-less stored member (the pre-3.3 baseline shape)
    /// re-presented WITH a key is a capability ADDITION — distinctly,
    /// never remove+re-add churn, never "unchanged".
    @Test func capabilityAdditionIsDistinctFromMembershipChange() {
        let base = [
            CeremonyRequest.Member(
                name: fixtureUUID("dev-a"),
                endpointIDHex: String(repeating: "11", count: 32))
        ]
        let diff = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [],
            existing: [existing("dev-a", "11")], new: [],
            requestedRelays: [])
        #expect(diff.removed.isEmpty && diff.keyChanged.isEmpty && diff.unchanged.isEmpty)
        #expect(diff.capabilityKeyChanged.count == 1)
        #expect(diff.capabilityKeyChanged.allSatisfy { $0.isAddition })
        #expect(diff.hasChanges)
    }

    /// A capability ROTATION (a recorded key replaced) is a change, not an
    /// addition — the presentation distinguishes them.
    @Test func capabilityRotationIsAChangeNotAnAddition() {
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "11", cap: "d1")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: [],
            existing: [existing("dev-a", "11", cap: "d2")], new: [],
            requestedRelays: [])
        #expect(
            diff.capabilityKeyChanged == [
                .init(
                    uuid: fixtureUUID("dev-a"),
                    oldCapabilityPubkeyHex: fixtureCapabilityHex("d1"),
                    newCapabilityPubkeyHex: fixtureCapabilityHex("d2"))
            ])
        #expect(diff.capabilityKeyChanged.allSatisfy { !$0.isAddition })
        #expect(diff.unchanged.isEmpty && diff.keyChanged.isEmpty)
    }

    /// A member changing BOTH keys appears in both key lists — each list
    /// describes one slot; neither swallows the other.
    @Test func bothKeysChangedAppearsInBothLists() {
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "11", cap: "d1")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: [],
            existing: [existing("dev-a", "22", cap: "d2")], new: [],
            requestedRelays: [])
        #expect(diff.keyChanged.count == 1)
        #expect(diff.capabilityKeyChanged.count == 1)
        #expect(diff.newMembers.isEmpty && diff.removed.isEmpty && diff.unchanged.isEmpty)
    }

    /// KEY-CONTINUITY (session-B decision 12b) — THE transition shape: a
    /// `new` member carrying a REMOVED baseline member's exact key pair
    /// renders as a re-enrollment of that member; foreign keys render as
    /// a loud genuine addition. Seats keep their keys across the
    /// transition, so all its rows read as re-enrollments and an
    /// interloper is structurally visible.
    @Test func keyContinuityMarksReenrollmentsAndForeignKeys() {
        let base = [
            legacyMember("mac", "11", cap: "c1"), legacyMember("odin", "22", cap: "c2"),
        ]
        let diff = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [],
            existing: [],
            new: [
                newMember("11", petname: "mac"),  // mac's keys — re-enrollment
                newMember("22", petname: "odin"),  // odin's keys — re-enrollment
                newMember("99", petname: "sneaky"),  // foreign keys — LOUD
            ],
            requestedRelays: [])
        #expect(diff.removed.count == 2)
        #expect(diff.newMembers[0].continuityOfUUID == "mac")
        #expect(diff.newMembers[1].continuityOfUUID == "odin")
        #expect(diff.newMembers[2].continuityOfUUID == nil)
        // And the transition raises NO petname-collision flags: the
        // pre-transition baseline has no petname map and no tombstones.
        #expect(diff.newMembers.allSatisfy { $0.petnameCollision == nil })
    }

    /// THE PETNAME-COLLISION FLAG (decision 17): a proposal already borne
    /// by a live member or a tombstone is FLAGGED naming the prior bearer
    /// — never refused; a non-colliding sibling name (`odin-old` beside
    /// `odin`) raises nothing.
    @Test func petnameCollisionFlagsThePriorBearerOnly() {
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "11")],
            baselinePetnames: [fixtureUUID("dev-a"): "odin"],
            baselineTombstones: [.init(uuid: fixtureUUID("dev-t"), lastPetname: "frigg")],
            baselineRelays: [],
            existing: [existing("dev-a", "11")],
            new: [
                newMember("22", petname: "odin"),  // live collision
                newMember("33", petname: "frigg"),  // tombstone collision
                newMember("44", petname: "odin-old"),  // legitimate sibling
                newMember("55"),  // no proposal at all
            ],
            requestedRelays: [])
        #expect(
            diff.newMembers[0].petnameCollision
                == .init(petname: "odin", uuid: fixtureUUID("dev-a"), isTombstone: false))
        #expect(
            diff.newMembers[1].petnameCollision
                == .init(petname: "frigg", uuid: fixtureUUID("dev-t"), isTombstone: true))
        #expect(diff.newMembers[2].petnameCollision == nil)
        #expect(diff.newMembers[3].petnameCollision == nil)
    }

    /// The relay categories (byzantion/5.2): add/remove/change are their
    /// OWN rows, keyed by name — member rows are untouched by relay churn,
    /// and hasChanges includes every relay category.
    @Test func relayDiffCategoriesAreDistinctFromMemberRows() {
        let base = [member("dev-a", "11")]
        let carried = [existing("dev-a", "11")]
        let diff = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [relay("fsn1"), relay("hel1"), relay("old")],
            existing: carried, new: [],
            requestedRelays: [
                relay("fsn1", region: "eu-central"),  // region moved
                relay("hel1"),  // unchanged
                relay("new1"),  // added
                // "old" omitted — removed
            ])
        #expect(diff.newMembers.isEmpty && diff.removed.isEmpty && diff.keyChanged.isEmpty)
        #expect(diff.unchanged == base)
        #expect(diff.relaysAdded == [relay("new1")])
        #expect(diff.relaysRemoved == [relay("old")])
        #expect(diff.relayChanged.count == 1)
        #expect(diff.relayChanged[0].name == "fsn1")
        #expect(diff.relayChanged[0].new.region == "eu-central")
        #expect(diff.hasChanges)

        // A relays-only ceremony HAS changes even with identical members.
        let relaysOnly = MembershipDiff.compute(
            baseline: base, baselinePetnames: nil, baselineTombstones: nil,
            baselineRelays: [],
            existing: carried, new: [],
            requestedRelays: [relay()])
        #expect(relaysOnly.hasChanges)
        #expect(relaysOnly.relaysAdded == [relay()])
    }

    /// A URL rotation under a stable name is a CHANGE keyed by that name —
    /// never remove+re-add churn (the KeyChange idiom for relays).
    @Test func relayURLRotationIsAChangeNotChurn() {
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "11")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: [relay("fsn1")],
            existing: [existing("dev-a", "11")], new: [],
            requestedRelays: [relay("fsn1", url: "https://fsn1.other.example.com")])
        #expect(diff.relaysAdded.isEmpty && diff.relaysRemoved.isEmpty)
        #expect(diff.relayChanged.count == 1)
        #expect(diff.relayChanged[0].old == relay("fsn1"))
        #expect(diff.relayChanged[0].new.url == "https://fsn1.other.example.com")
    }

    /// A pre-phase-5 baseline (relays never recorded, nil) diffs every
    /// requested relay as an ADDITION — correct and loud, never "unchanged"
    /// — and shows no phantom removals.
    @Test func nilBaselineRelaysShowAllAdditions() {
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "11")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: nil,
            existing: [existing("dev-a", "11")], new: [],
            requestedRelays: [relay()])
        #expect(diff.relaysAdded == [relay()])
        #expect(diff.relaysRemoved.isEmpty && diff.relayChanged.isEmpty)
        #expect(diff.hasChanges)

        // nil baseline + the explicit LAN-only request: no relay rows at
        // all (the banner is the UI's job); membership alone decides
        // hasChanges.
        let lanOnly = MembershipDiff.compute(
            baseline: [member("dev-a", "11")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: nil,
            existing: [existing("dev-a", "11")], new: [],
            requestedRelays: [])
        #expect(!lanOnly.hasChanges)
    }

    /// An identical ceiling (order-insensitively keyed by name) is not a
    /// change: the validity-refresh re-mint stays changeless under v4.
    @Test func identicalCeilingHasNoRelayChanges() {
        let ceiling = [relay("fsn1"), relay("hel1", region: nil)]
        let diff = MembershipDiff.compute(
            baseline: [member("dev-a", "11")], baselinePetnames: nil,
            baselineTombstones: nil, baselineRelays: ceiling,
            existing: [existing("dev-a", "11")], new: [],
            requestedRelays: [relay("hel1", region: nil), relay("fsn1")])
        #expect(!diff.hasChanges)
    }
}

struct RequestVersionTable {
    private func decode(_ json: String) throws -> CeremonyRequest {
        try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
    }

    private static let uuidA = fixtureUUID("dev-a")
    private static let uuidB = fixtureUUID("dev-b")

    /// A well-formed `existing` member as JSON.
    private static func existingJSON(
        _ uuid: String, endpoint: String, capability: String
    ) -> String {
        #"{"uuid": ""# + uuid + #"", "endpoint_id": ""#
            + String(repeating: endpoint, count: 32)
            + #"", "capability_pubkey": ""# + String(repeating: capability, count: 32)
            + #""}"#
    }

    /// A well-formed `new` member as JSON.
    private static func newJSON(
        endpoint: String, capability: String, petname: String? = nil, extra: String = ""
    ) -> String {
        #"{"endpoint_id": ""# + String(repeating: endpoint, count: 32)
            + #"", "capability_pubkey": ""# + String(repeating: capability, count: 32)
            + "\"" + (petname.map { #", "proposed_petname": ""# + $0 + "\"" } ?? "")
            + extra + "}"
    }

    private static let goodExisting = existingJSON(uuidA, endpoint: "11", capability: "c1")
    private static let goodNew = newJSON(endpoint: "22", capability: "c2", petname: "odin")
    private static let goodRelay =
        #"{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems", "region": "eu-fsn1"}"#

    /// `{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7,
    /// "grants": {"op": "none"}, <rest>}` — the well-formed preamble every
    /// table case composes against (v5: the grants key is REQUIRED).
    private static func v5(_ rest: String) -> String {
        #"{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "grants": {"op": "none"}, "#
            + rest + "}"
    }

    private static let bothArrays =
        #""existing": ["# + goodExisting + #"], "new": ["# + goodNew + "]"

    @Test func version5Parses() throws {
        let parsed = try decode(
            Self.v5(Self.bothArrays + #", "relays": ["# + Self.goodRelay + "]"))
        #expect(parsed.version == 5)
        #expect(parsed.grants == .none)
        #expect(parsed.ceremonyID == "c-1")
        #expect(parsed.installedEpoch == 7)
        #expect(parsed.existing.count == 1)
        #expect(parsed.existing[0].uuid == Self.uuidA)
        #expect(try parsed.existing[0].capabilityPubkey() == Data(repeating: 0xC1, count: 32))
        #expect(parsed.new.count == 1)
        #expect(parsed.new[0].proposedPetname == "odin")
        #expect(parsed.relays == [CeremonyRequest.Relay(
            name: "fsn1", url: "https://fsn1.relay.proxenos.systems", region: "eu-fsn1")])
    }

    /// Both member arrays are REQUIRED-may-be-empty: the app's
    /// ceiling-only shape (empty `new`) and the transition shape (empty
    /// `existing`) both parse; a petname-less `new` parses with the
    /// proposal nil; the empty ceiling and a region-less relay parse.
    @Test func emptyArmsAndOptionalFieldsParse() throws {
        let ceilingOnly = try decode(
            Self.v5(
                #""existing": ["# + Self.goodExisting + #"], "new": [], "relays": []"#))
        #expect(ceilingOnly.new.isEmpty)

        let transition = try decode(
            Self.v5(
                #""existing": [], "new": ["#
                    + Self.newJSON(endpoint: "22", capability: "c2") + #"], "relays": []"#))
        #expect(transition.existing.isEmpty)
        #expect(transition.new[0].proposedPetname == nil)

        let regionless = try decode(
            Self.v5(
                Self.bothArrays
                    + #", "relays": [{"name": "hel1", "url": "https://hel1.example.com"}]"#))
        #expect(regionless.relays[0].region == nil)
    }

    /// Versioned from birth: absent and unknown versions are rejected —
    /// and versions 1–3 are now among the unknowns (the v4 structural
    /// split + REQUIRED installed_epoch had to arrive as a version bump).
    /// Then one refusal per v4 rule: the REQUIRED keys, the canonical-UUID
    /// grammar on `existing`, the structural no-uuid rule on `new`, the
    /// petname bound, the key rules (spanning BOTH arrays), and the v3
    /// relay rules carried forward.
    @Test func rejectionTable() {
        let cid = #""ceremony_id": "c-1", "#
        let epoch = #""installed_epoch": 7, "#
        let relays = #", "relays": []"#
        func existingCase(_ memberJSON: String) -> String {
            Self.v5(#""existing": ["# + memberJSON + #"], "new": []"# + relays)
        }
        func newCase(_ memberJSON: String) -> String {
            Self.v5(#""existing": [], "new": ["# + memberJSON + "]" + relays)
        }
        func relayCase(_ relayJSON: String) -> String {
            Self.v5(Self.bothArrays + #", "relays": ["# + relayJSON + "]")
        }
        let cases: [(json: String, expected: CeremonyRequestError)] = [
            (
                #"{"# + cid + epoch + Self.bothArrays + relays + "}",
                .unversioned
            ),
            (
                #"{"version": 1, "# + cid + epoch + Self.bothArrays + relays + "}",
                .unsupportedVersion(1)
            ),
            (
                #"{"version": 2, "# + cid + epoch + Self.bothArrays + relays + "}",
                .unsupportedVersion(2)
            ),
            (
                #"{"version": 3, "# + cid + epoch + Self.bothArrays + relays + "}",
                .unsupportedVersion(3)
            ),
            (
                #"{"version": 4, "# + cid + epoch + Self.bothArrays + relays + "}",
                .unsupportedVersion(4)
            ),
            (
                #"{"version": 6, "# + cid + epoch + Self.bothArrays + relays + "}",
                .unsupportedVersion(6)
            ),
            (
                #"{"version": 5, "# + epoch + Self.bothArrays + relays + "}",
                .missingCeremonyID
            ),
            (
                #"{"version": 5, "# + cid + Self.bothArrays + relays + "}",
                .missingInstalledEpoch
            ),
            (
                Self.v5(#""new": []"# + relays),
                .missingExisting
            ),
            (
                Self.v5(#""existing": []"# + relays),
                .missingNew
            ),
            (
                Self.v5(#""existing": [], "new": []"# + relays),
                .empty
            ),
            // The canonical-UUID grammar on existing: uppercase, compact,
            // and a scalar-legal NAME all refuse on shape.
            (
                existingCase(
                    Self.existingJSON(
                        Self.uuidA.uppercased(), endpoint: "11", capability: "c1")),
                .nonCanonicalExistingUUID(Self.uuidA.uppercased())
            ),
            (
                existingCase(
                    Self.existingJSON(
                        Self.uuidA.replacingOccurrences(of: "-", with: ""),
                        endpoint: "11", capability: "c1")),
                .nonCanonicalExistingUUID(Self.uuidA.replacingOccurrences(of: "-", with: ""))
            ),
            (
                existingCase(
                    Self.existingJSON("odin-dev", endpoint: "11", capability: "c1")),
                .nonCanonicalExistingUUID("odin-dev")
            ),
            (
                Self.v5(
                    #""existing": ["# + Self.goodExisting + ", "
                        + Self.existingJSON(Self.uuidA, endpoint: "33", capability: "c3")
                        + #"], "new": []"# + relays),
                .duplicateUUID(Self.uuidA)
            ),
            // The structural split: a uuid smuggled onto a new entry
            // refuses by name, never silently ignored.
            (
                newCase(
                    Self.newJSON(
                        endpoint: "22", capability: "c2", petname: "odin",
                        extra: #", "uuid": ""# + Self.uuidB + "\"")),
                .newCarriesUUID("odin")
            ),
            // The petname bound: empty-after-trim, over 64 bytes, and a
            // refused scalar (ZWSP) each refuse.
            (
                newCase(Self.newJSON(endpoint: "22", capability: "c2", petname: "  ")),
                .badPetname("  ", "empty after trim")
            ),
            (
                newCase(
                    Self.newJSON(
                        endpoint: "22", capability: "c2",
                        petname: String(repeating: "x", count: 65))),
                .badPetname(
                    String(repeating: "x", count: 65), "longer than 64 UTF-8 bytes")
            ),
            (
                newCase(
                    Self.newJSON(endpoint: "22", capability: "c2", petname: "od\u{200B}in")),
                .badPetname(
                    "od\u{200B}in",
                    "carries a scalar the frozen grant-v1 renderability rule refuses")
            ),
            // The key rules, existing-side…
            (
                existingCase(
                    #"{"uuid": ""# + Self.uuidA + #"", "endpoint_id": "beef", "#
                        + #""capability_pubkey": ""# + String(repeating: "c1", count: 32)
                        + #""}"#),
                .badEndpointID(Self.uuidA)
            ),
            // (A keyless `existing` entry is no longer a refusal: the keyless
            // change admits it; KeylessMemberTests decodes it in both
            // spellings.)
            (
                existingCase(
                    Self.existingJSON(Self.uuidA, endpoint: "11", capability: "zz")),
                .badCapabilityKey(Self.uuidA)
            ),
            (
                existingCase(
                    Self.existingJSON(Self.uuidA, endpoint: "11", capability: "11")),
                .capabilityEqualsEndpoint(Self.uuidA)
            ),
            // …and new-side, including the CROSS-ARRAY uniqueness: one
            // endpoint or capability under two entries is the same
            // mix-and-match class whichever side each is on.
            (
                newCase(Self.newJSON(endpoint: "22", capability: "22", petname: "x")),
                .capabilityEqualsEndpoint("x")
            ),
            (
                Self.v5(
                    #""existing": ["# + Self.goodExisting + #"], "new": ["#
                        + Self.newJSON(endpoint: "11", capability: "c9", petname: "x")
                        + "]" + relays),
                .duplicateEndpointID("x")
            ),
            (
                Self.v5(
                    #""existing": ["# + Self.goodExisting + #"], "new": ["#
                        + Self.newJSON(endpoint: "99", capability: "c1", petname: "x")
                        + "]" + relays),
                .duplicateCapabilityKey("x")
            ),
            // The v3 relay rules, carried forward. Since the relay input
            // rule, the form rules refuse through mint's own check (the
            // shim), in mint's words, by position.
            (Self.v5(Self.bothArrays), .missingRelays),
            (
                relayCase(#"{"name": "", "url": "https://r.example.com"}"#),
                .badRelayEntry(1, RelayInputRule.nameGrammar)
            ),
            (
                relayCase(#"{"name": "r", "url": "http://r.example.com"}"#),
                .badRelayEntry(1, "url: scheme must be https")
            ),
            (
                relayCase(#"{"name": "r", "url": "not a url"}"#),
                .badRelayEntry(1, "url: unparseable URL")
            ),
            (
                relayCase(#"{"name": "r", "url": "https://r.example.com."}"#),
                .badRelayEntry(1, "url: trailing dot in host")
            ),
            (
                relayCase(#"{"name": "r", "url": "https://user@r.example.com"}"#),
                .badRelayEntry(1, "url: userinfo not allowed")
            ),
            (
                relayCase(
                    #"{"name": "r", "url": "https://a.example.com"}, "#
                        + #"{"name": "r", "url": "https://b.example.com"}"#),
                .badRelayEntry(2, "name repeats relay entry 1")
            ),
            // The two canonical spellings of one bare host (an uppercase
            // host or `:443` is now refused by its spelling first).
            (
                relayCase(
                    #"{"name": "a", "url": "https://r.example.com"}, "#
                        + #"{"name": "b", "url": "https://r.example.com/"}"#),
                .badRelayEntry(2, "url repeats relay entry 1 after parse")
            ),
        ]
        for (json, expected) in cases {
            #expect(throws: expected, "case: \(json)") { _ = try decode(json) }
        }
    }

    /// The wrong-version refusal NAMES the required version — the operator
    /// holding a stale composer learns what to regenerate, not just "no".
    @Test func versionRefusalNamesTheRequiredVersion() {
        let text = presentableDescription(CeremonyRequestError.unsupportedVersion(3))
        #expect(text.contains("version 3"))
        #expect(text.contains("understands version 5"))
        #expect(text.contains("versions 1–4 are refused"))
    }

    /// The missing-installed_epoch refusal names the floor — the loud
    /// stale-composer message, not a generic parse error.
    @Test func missingInstalledEpochRefusalNamesTheFloor() {
        let text = presentableDescription(CeremonyRequestError.missingInstalledEpoch)
        #expect(text.contains("installed_epoch"))
        #expect(text.contains("anti-rollback"))
    }

    /// The missing-relays refusal explains the LAN-only rule.
    @Test func missingRelaysRefusalExplainsTheRule() {
        let text = presentableDescription(CeremonyRequestError.missingRelays)
        #expect(text.contains("relays"))
        #expect(text.contains("LAN-only"))
        #expect(text.contains("stale composer"))
    }
}

/// The relay set rule's phone door: the request decode runs mint's own set
/// rule through the shim, so it refuses exactly what mint refuses, names a
/// refused entry by position in mint's words, and shows none of the entry's
/// invisible or non-ASCII characters.
struct RelayInputRule {
    static let grammar =
        "the grant-id grammar: lowercase ASCII letters and digits in hyphen-separated "
        + "groups, at most 128 bytes"
    static let nameGrammar = "name is not in " + grammar
    static let regionGrammar = "region is not in " + grammar

    /// A well-formed v5 request whose relays are `relaysJSON`.
    private func decode(_ relaysJSON: String) throws -> CeremonyRequest {
        let json =
            #"{"version": 5, "ceremony_id": "c-1", "installed_epoch": 7, "#
            + #""grants": {"op": "none"}, "existing": [], "new": [{"endpoint_id": ""#
            + String(repeating: "22", count: 32) + #"", "capability_pubkey": ""#
            + String(repeating: "c2", count: 32) + #"", "proposed_petname": "odin"}], "#
            + #""relays": ["# + relaysJSON + "]}"
        return try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
    }

    private static let hel1 = #"{"name": "hel1", "url": "https://hel1.relay.proxenos.systems"}"#

    /// Every relay installed today decodes, one at a time, with and without
    /// a region.
    @Test func installedRelaysDecode() throws {
        let installed: [(name: String, url: String, region: String?)] = [
            ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-fsn1"),
            ("fsn1", "https://fsn1.relay.proxenos.systems", "eu-central"),
            ("fsn1", "https://fsn1.relay.proxenos.systems", nil),
            ("hel1", "https://hel1.relay.proxenos.systems", "eu-hel1"),
            ("usw1-1", "https://usw1-1.relay.beta.proxenos.systems", "us-west"),
        ]
        for row in installed {
            let region = row.region.map { #", "region": ""# + $0 + "\"" } ?? ""
            let parsed = try decode(
                #"{"name": ""# + row.name + #"", "url": ""# + row.url + "\"" + region + "}")
            #expect(
                parsed.relays
                    == [CeremonyRequest.Relay(name: row.name, url: row.url, region: row.region)])
        }
    }

    /// Each entry the input rule refuses, placed SECOND behind a good one,
    /// is refused as entry 2 with mint's reason; for an address the reason
    /// names the canonical spelling to use.
    @Test func refusalsAreMintsByPosition() {
        let cases: [(relay: String, reason: String)] = [
            // A Cyrillic о in the host: the punycode spelling is named.
            (
                #"{"name": "fsn1", "url": "https://fsn1.relay.prоxenos.systems"}"#,
                #"url is not in its canonical spelling; use "https://fsn1.relay.xn--prxenos-bjg.systems""#
            ),
            // A zero-width space in the host, which the parser strips.
            (
                #"{"name": "fsn1", "url": "https://fsn1.relay.prox​enos.systems"}"#,
                #"url is not in its canonical spelling; use "https://fsn1.relay.proxenos.systems""#
            ),
            (
                #"{"name": "fsn1", "url": "https://FSN1.relay.proxenos.systems"}"#,
                #"url is not in its canonical spelling; use "https://fsn1.relay.proxenos.systems""#
            ),
            (
                #"{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems:443"}"#,
                #"url is not in its canonical spelling; use "https://fsn1.relay.proxenos.systems""#
            ),
            // A Cyrillic ѕ in the name; a non-breaking hyphen in the region.
            (
                #"{"name": "fѕn1", "url": "https://fsn1.relay.proxenos.systems"}"#,
                Self.nameGrammar
            ),
            (
                #"{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems", "region": "eu‑fsn1"}"#,
                Self.regionGrammar
            ),
        ]
        for (relay, reason) in cases {
            #expect(throws: CeremonyRequestError.badRelayEntry(2, reason), "case: \(relay)") {
                _ = try decode(Self.hel1 + ", " + relay)
            }
        }
    }

    /// A refused entry is named by its own position, not the last one: the
    /// refused entry comes FIRST, ahead of hel1.
    @Test func aRefusedEntryIsNamedByItsOwnPosition() {
        let refused = #"{"name": "fsn1", "url": "https://fsn1.relay.prоxenos.systems"}"#
        let reason =
            #"url is not in its canonical spelling; use "https://fsn1.relay.xn--prxenos-bjg.systems""#
        #expect(throws: CeremonyRequestError.badRelayEntry(1, reason)) {
            _ = try decode(refused + ", " + Self.hel1)
        }
    }

    /// The set rule is mint's: a duplicate is named by its own position and
    /// the one it repeats, FIRST or LAST; a host that is not a DNS name or an
    /// IPv4 address is refused with no suggestion; and `/a` and `/%61`, which
    /// mint signs as two relays, decode as two.
    @Test func theSetRuleIsMints() throws {
        let west = #"{"name": "west", "url": "https://a.example.com"}"#
        let cases: [(relays: String, position: Int, reason: String)] = [
            (
                west + ", " + Self.hel1 + #", {"name": "west", "url": "https://b.example.com"}"#,
                3, "name repeats relay entry 1"
            ),
            (
                west + #", {"name": "east", "url": "https://a.example.com/"}, "# + Self.hel1,
                2, "url repeats relay entry 1 after parse"
            ),
            (
                #"{"name": "r", "url": "https://ho\"st.example"}, "# + Self.hel1,
                1,
                "url: host is not a DNS name (lowercase letters, digits and hyphens in "
                    + "dot-separated labels, none starting or ending with a hyphen, at most "
                    + "63 characters a label and 253 in all) or an IPv4 address"
            ),
        ]
        for (relays, position, reason) in cases {
            #expect(
                throws: CeremonyRequestError.badRelayEntry(position, reason), "case: \(relays)"
            ) { _ = try decode(relays) }
        }
        let distinct = try decode(
            #"{"name": "one", "url": "https://r.example.com/a"}, "#
                + #"{"name": "two", "url": "https://r.example.com/%61"}"#)
        #expect(
            distinct.relays.map(\.url) == ["https://r.example.com/a", "https://r.example.com/%61"])
    }

    /// The presented refusal is ASCII and carries none of the refused
    /// entry's characters: a look-alike never reaches the screen this way.
    @Test func refusalNeverEchoesTheEntry() throws {
        let rows: [(relay: String, refused: String)] = [
            (#"{"name": "fѕn1", "url": "https://fsn1.relay.proxenos.systems"}"#, "f\u{455}n1"),
            (
                #"{"name": "fsn1", "url": "https://fsn1.relay.prоxenos.systems"}"#,
                "pr\u{43e}xenos"
            ),
            (
                #"{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems", "region": "eu‑fsn1"}"#,
                "eu\u{2011}fsn1"
            ),
        ]
        for (relay, refused) in rows {
            do {
                _ = try decode(relay)
                Issue.record("decoded: \(relay)")
            } catch {
                let text = presentableDescription(error)
                #expect(text.hasPrefix("Relay entry 1 is refused: "))
                let ascii = text.unicodeScalars.allSatisfy { $0.isASCII }
                #expect(ascii, "case: \(relay)")
                #expect(!text.contains(refused), "case: \(relay)")
            }
        }
    }

    /// A C caller that passes one slot as both the position and the length
    /// is refused with nothing written: the position written over the length
    /// would hand `pxm_buf_free` the wrong allocation size. The set itself
    /// is refused, so a write would carry a position and a reason.
    @Test func aliasedOutParamsAreRefusedWithNothingWritten() {
        let name = Array("fsn1".utf8)
        let url = Array("https://FSN1.example".utf8)
        let region = Array("eu".utf8)
        var outPtr: UnsafeMutablePointer<UInt8>?
        var shared: size_t = 7
        let code = name.withUnsafeBufferPointer { nb in
            url.withUnsafeBufferPointer { ub in
                region.withUnsafeBufferPointer { rb in
                    let ptrs: [UnsafePointer<UInt8>?] = [nb.baseAddress, ub.baseAddress, rb.baseAddress]
                    let lens = [size_t(name.count), size_t(url.count), size_t(region.count)]
                    return ptrs.withUnsafeBufferPointer { p in
                        lens.withUnsafeBufferPointer { l in
                            withUnsafeMutablePointer(to: &shared) { slot in
                                pxm_relay_set_input_error(
                                    p.baseAddress, l.baseAddress,
                                    p.baseAddress! + 1, l.baseAddress! + 1,
                                    p.baseAddress! + 2, l.baseAddress! + 2,
                                    1, slot, &outPtr, slot)
                            }
                        }
                    }
                }
            }
        }
        #expect(code == PXM_ERR_INVALID_ARGUMENT)
        #expect(shared == 7)
        #expect(outPtr == nil)
    }
}

/// The additive on-phone baseline growth: a stored baseline from ANY
/// earlier era decodes, each later field arriving nil — capability keys
/// (byzantion/3.3), relays (5.2), and now petnames + tombstones
/// (gortyn/1.1, the same `relays: nil` precedent applied twice).
struct BaselineCompat {
    @Test func legacyBaselineDecodesWithEveryLaterFieldNil() throws {
        let legacy = #"{"lastSignedEpoch": 3, "members": [{"name": "mac", "endpoint_id": ""#
            + String(repeating: "11", count: 32)
            + #""}], "signedRequestDigests": {"abc": 2}}"#
        let decoded = try JSONDecoder().decode(Baseline.self, from: Data(legacy.utf8))
        #expect(decoded.lastSignedEpoch == 3)
        #expect(decoded.members == [legacyMember("mac", "11")])
        #expect(decoded.members[0].capabilityPubkeyHex == nil)
        #expect(decoded.signedRequestDigests == ["abc": 2])
        #expect(decoded.relays == nil)
        #expect(decoded.petnames == nil)
        #expect(decoded.tombstones == nil)
        #expect(decoded.grants == nil)
        #expect(decoded.knownUserIDs == nil)
    }

    /// The additive Chunk-E growth: a pre-Chunk-E stored baseline (the
    /// full gortyn-era shape, hand-written) decodes with the grant plane
    /// nil; a grant-bearing baseline round-trips, recorded-EMPTY records
    /// staying distinguishable from never-signed nil.
    @Test func preChunkEBaselineDecodesWithNilGrantPlane() throws {
        let preE = #"{"lastSignedEpoch": 12, "members": ["#
            + #"{"name": "mac", "endpoint_id": ""# + String(repeating: "11", count: 32)
            + #""}], "signedRequestDigests": {"abc": 7}, "#
            + #""relays": [{"name": "fsn1", "url": "https://fsn1.relay.proxenos.systems", "#
            + #""region": "eu-fsn1"}], "petnames": {"u": "odin"}, "#
            + #""tombstones": [{"uuid": "old", "lastPetname": "old"}]}"#
        let decoded = try JSONDecoder().decode(Baseline.self, from: Data(preE.utf8))
        #expect(decoded.grants == nil)
        #expect(decoded.knownUserIDs == nil)

        var granted = decoded
        granted.grants = GrantPlaneBaseline(
            lastSignedSeq: 3,
            records: [],
            refreshIntervalSecs: 604_800,
            lastIssuedAtUnix: 1_800_000_000,
            revokedIDs: ["gone": 2])
        granted.knownUserIDs = ["123e4567-e89b-12d3-a456-426614174000": "1"]
        let decodedGranted = try JSONDecoder().decode(
            Baseline.self, from: JSONEncoder().encode(granted))
        #expect(decodedGranted == granted)
        #expect(decodedGranted.grants?.records == [])
        #expect(decodedGranted.grants != nil)
    }

    /// Round-trip: a baseline carrying the full gortyn/1.1 record —
    /// capability keys, relays, petnames, tombstones — encodes and
    /// decodes; recorded-EMPTY stays distinguishable from never-recorded
    /// nil for every optional.
    @Test func gortynBaselineRoundTrips() throws {
        let full = Baseline(
            lastSignedEpoch: 4,
            members: [member("dev-a", "11")],
            signedRequestDigests: ["d": 4],
            relays: [relay()],
            petnames: [fixtureUUID("dev-a"): "odin"],
            tombstones: [.init(uuid: "mac", lastPetname: "mac")])
        let decoded = try JSONDecoder().decode(
            Baseline.self, from: JSONEncoder().encode(full))
        #expect(decoded == full)

        var emptied = full
        emptied.petnames = [:]
        emptied.tombstones = []
        let decodedEmpty = try JSONDecoder().decode(
            Baseline.self, from: JSONEncoder().encode(emptied))
        #expect(decodedEmpty.petnames == [:])
        #expect(decodedEmpty.petnames != nil)
        #expect(decodedEmpty.tombstones == [])
        #expect(decodedEmpty.tombstones != nil)
    }

    /// The additive v3 growth (byzantion/5.2): a pre-phase-5 stored
    /// baseline decodes with `relays` nil; a relay-bearing baseline
    /// round-trips, the recorded EMPTY set staying distinguishable.
    @Test func prePhase5BaselineDecodesWithNilRelays() throws {
        let v2Era = #"{"lastSignedEpoch": 8, "members": ["#
            + #"{"name": "mac", "endpoint_id": ""# + String(repeating: "11", count: 32)
            + #"", "capability_pubkey": ""# + String(repeating: "c1", count: 32)
            + #""}], "signedRequestDigests": {"abc": 7}}"#
        let decoded = try JSONDecoder().decode(Baseline.self, from: Data(v2Era.utf8))
        #expect(decoded.relays == nil)

        var ceiling = decoded
        ceiling.relays = [relay()]
        let decodedCeiling = try JSONDecoder().decode(
            Baseline.self, from: JSONEncoder().encode(ceiling))
        #expect(decodedCeiling.relays == [relay()])

        var lanOnly = decoded
        lanOnly.relays = []
        let decodedLanOnly = try JSONDecoder().decode(
            Baseline.self, from: JSONEncoder().encode(lanOnly))
        #expect(decodedLanOnly.relays == [])
        #expect(decodedLanOnly.relays != nil)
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

/// The byzantion/2.4 run-surfaced presentation fix: designed
/// LocalizedError messages must reach the alert, never the bare enum case.
struct ErrorPresentation {
    @Test func designedMessagesReachTheAlert() {
        let text = presentableDescription(CeremonyError.alreadySigned(epoch: 2))
        #expect(text.contains("already signed as epoch 2"))
        #expect(!text.contains("alreadySigned("))
    }

    /// The floor refusal speaks identity-event language: it names both
    /// epochs and says refuse-not-skip.
    @Test func floorRefusalNamesBothEpochsAndTheResolution() {
        let text = presentableDescription(
            CeremonyError.epochBehindFleet(signing: 6, installed: 8))
        #expect(text.contains("epoch 6") && text.contains("epoch 8"))
        #expect(text.contains("BEHIND"))
        #expect(text.contains("identity reset"))
    }

    @Test func foreignErrorsKeepTheirRawDetail() {
        struct Opaque: Error {}
        #expect(presentableDescription(Opaque()).contains("Opaque"))
    }
}

private let vectorsDir = ProcessInfo.processInfo.environment["PROXENOS_VECTORS_DIR"]

/// The corrupt-recovery hardening (gortyn/1.1 session H): recovery of an
/// unusable baseline blob SEEDS the rebuild from the decision-16 anchor's
/// monotonic quantities. Before the fix, recovery wrote a bare baseline
/// (empty ledger, no tombstones) while `save()` advanced the anchor by
/// UNION — the anchor kept what the rebuild dropped and every later load
/// threw `.regressed`, permanently (the session-G `withKnownIssue`
/// reproduction this suite replaces). These need `AnchorBackedBaselineStore`:
/// the defect class arises from the INTERACTION of the two stored items
/// across a save/reload cycle, which no single-item double can see.
struct AnchorSeededRecovery {
    /// The full recovery arc over the exact state that used to brick: the
    /// rebuild carries the anchor's tombstones and ledger keys forward, so
    /// the store survives its own recovery — and retirement stays
    /// detectable and replay stays refused THROUGH the loss.
    @Test func corruptRecoverySeedsFromTheAnchorAndTheStoreSurvives() throws {
        let retired = fixtureUUID("dev-t")
        let replayed = request(
            new: [newMember("33")], id: "replayed-before", installedEpoch: 5)
        // Reach the healthy state the honest way, so the anchor is DERIVED by
        // the real `advanced(by:)` rather than asserted into place.
        let store = AnchorBackedBaselineStore.healthy(
            baseline(
                epoch: 5, digests: [replayed.canonicalDigest: 3],
                tombstones: [.init(uuid: retired, lastPetname: "retired-seat")]))
        #expect(store.anchor?.tombstoneUUIDs == [retired])
        #expect(store.anchor?.lastSignedEpoch == 5)

        // Partial corruption: the blob is unreadable, the anchor survives.
        store.corruptBaselineBlob()
        #expect(throws: BaselineStoreError.self) { _ = try store.load() }

        // The advertised recovery — the all-`new` identity-reset shape —
        // succeeds…
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "recovery", installedEpoch: 5),
            signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 5)
        #expect(artifacts.epoch == 6)

        // …and the store SURVIVES it: the rebuilt baseline satisfies the
        // anchor `save()` just advanced (the pre-fix brick was exactly this
        // load throwing `.regressed` forever).
        let rebuilt = try #require(try store.load())
        #expect(rebuilt.lastSignedEpoch == 6)

        // Retirement survived the loss — as uuids only (the petname was
        // display state; the anchor holds none).
        let carried = try #require(rebuilt.tombstones?.first { $0.uuid == retired })
        #expect(carried.lastPetname == nil)
        #expect(throws: CeremonyError.identityTombstoned(retired)) {
            _ = try CeremonyEngine.sign(
                request: request(
                    existing: [existing("dev-t", "d")], id: "revival",
                    installedEpoch: 6),
                signer: SoftwareSigner(), store: store)
        }

        // Replay protection survived too, under the sentinel epoch 0 (the
        // anchor holds ledger KEYS only), and the sentinel renders as a
        // designed message, not a bogus "epoch 0".
        #expect(throws: CeremonyError.alreadySigned(epoch: 0)) {
            _ = try CeremonyEngine.sign(
                request: replayed, signer: SoftwareSigner(), store: store)
        }
        let text = presentableDescription(CeremonyError.alreadySigned(epoch: 0))
        #expect(text.contains("lost") && !text.contains("epoch 0"))
    }

    /// The manual confirmation is honored only UPWARD from the anchor: an
    /// understated confirmation cannot roll the recovered epoch back (the
    /// anchor advanced on every save — nothing below it was ever unsigned).
    @Test func recoveryFloorsTheConfirmationAtTheAnchor() throws {
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 5))
        store.corruptBaselineBlob()
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "understated", installedEpoch: 5),
            signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 2)
        #expect(artifacts.epoch == 6, "the anchor floors an understated confirmation")
    }

    /// The same brick existed one door over: an ABSENT blob beside a
    /// surviving anchor (a selective deletion). The seed covers it — and
    /// needs no manual confirmation at all, because the anchor is the
    /// better record.
    @Test func absentBlobBesideTheAnchorRecoversWithoutConfirmation() throws {
        let retired = fixtureUUID("dev-t")
        let store = AnchorBackedBaselineStore.healthy(
            baseline(
                epoch: 5,
                tombstones: [.init(uuid: retired, lastPetname: "retired-seat")]))
        store.baselineData = nil
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "absent-blob", installedEpoch: 5),
            signer: SoftwareSigner(), store: store)
        #expect(artifacts.epoch == 6)
        let rebuilt = try #require(try store.load())
        #expect(rebuilt.tombstones?.map(\.uuid) == [retired])
    }

    /// With no anchor either, recovery stays the manual loss path: BOTH
    /// signer-owned counters must be confirmed; no epoch refuses
    /// `baselineMissing`, and an epoch alone refuses the missing grant seq.
    @Test func bareRecoveryWithoutAnchorStaysManual() throws {
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 5))
        store.corruptBaselineBlob()
        store.anchorData = nil
        #expect(throws: CeremonyError.baselineMissing) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "no-anchor", installedEpoch: 5),
                signer: SoftwareSigner(), store: store)
        }
        #expect(throws: CeremonyError.grantSeqConfirmationMissing) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "no-anchor", installedEpoch: 5),
                signer: SoftwareSigner(), store: store,
                confirmedLastSignedEpoch: 5)
        }
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "no-anchor", installedEpoch: 5),
            signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 5, confirmedLastSignedGrantSeq: 0)
        #expect(artifacts.epoch == 6)
    }

    /// The import surface mirrors sign: over the recovery seed, `existing`
    /// members refuse with the loss-path message (never per-member noise),
    /// and the floor reads the seeded epoch.
    @Test func preflightMirrorsTheRecoverySemantics() throws {
        let seed = try #require(
            CeremonyEngine.recoveryBaseline(
                anchor: BaselineAnchor(
                    lastSignedEpoch: 5, signedRequestDigestKeys: [],
                    tombstoneUUIDs: [fixtureUUID("dev-t")]),
                confirmedLastSignedEpoch: nil))
        let blanket = CeremonyEngine.preflight(
            request: request(
                existing: [existing("dev-a", "a")], id: "x", installedEpoch: 5),
            baseline: seed, recovering: true)
        try #require(blanket.count == 1)
        #expect(blanket[0].contains("no baseline"))
        let floor = CeremonyEngine.preflight(
            request: request(new: [newMember("11")], id: "y", installedEpoch: 6),
            baseline: seed, recovering: true)
        try #require(floor.count == 1)
        #expect(floor[0].contains("BEHIND"))
    }
}

/// The restore-reconciliation hardening (gortyn/1.1 session H), replacing
/// the session-G `withKnownIssue` reproduction of the HIGH ceremony-v4
/// defect: `installed_epoch` — the one control covering a full same-device
/// restore, which the decision-16 anchor cannot see because both its items
/// move together — was a bare integer supplied by the untrusted composer
/// (Principle 17), so understating it switched the restore detector off.
///
/// The fix is the restore WITNESS: a third keychain item under
/// `WhenPasscodeSetThisDeviceOnly`, the one class never included in any
/// backup (the baseline/anchor/root items ride backups UID-wrapped and DO
/// restore same-device), re-armed by every save. Records present + witness
/// absent is mechanical evidence of a restore; in that state the engine
/// refuses (`restoreUnreconciled`) until the operator confirms the fleet's
/// installed epoch from a trusted seat, and the floor becomes
/// `max(composer, human)` — the composer's integer can no longer be the
/// sole control in exactly the state where it was.
struct RestoreReconciliation {
    /// A full same-device restore: both keychain items roll back together
    /// (the anchor is consistent with the stale baseline), the witness —
    /// never in the backup — is gone. The gate refuses BOTH composer
    /// claims: it is about the state, not the claim, so a lying composer
    /// no longer signs a fork and a truthful one no longer depends on its
    /// own honesty.
    @Test func aRestoredPhoneRefusesToSignUntilReconciled() throws {
        let signer = SoftwareSigner()
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 17))
        #expect(store.anchor?.lastSignedEpoch == 17)
        store.witnessData = nil

        // The LYING composer (understating to 16 — the session-G forgery
        // that used to sign a divergent epoch 18 and then an installable
        // successor):
        #expect(throws: CeremonyError.restoreUnreconciled) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "fork", installedEpoch: 16),
                signer: signer, store: store)
        }
        // The TRUTHFUL composer refuses identically — reconciliation, not
        // composer honesty, is what re-enables signing:
        #expect(throws: CeremonyError.restoreUnreconciled) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "truthful", installedEpoch: 18),
                signer: signer, store: store)
        }
        #expect(try store.load()?.lastSignedEpoch == 17, "the refusals moved nothing")
    }

    /// The marquee assertion: with the human's number in, the floor works
    /// DESPITE the lying composer — the stale phone surfaces as
    /// records-behind-fleet exactly as the design copy promises.
    @Test func reconciliationRestoresTheFloorDespiteALyingComposer() throws {
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 17))
        store.witnessData = nil
        #expect(throws: CeremonyError.epochBehindFleet(signing: 18, installed: 18)) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "fork", installedEpoch: 16),
                signer: SoftwareSigner(), store: store,
                confirmedInstalledEpoch: 18, confirmedInstalledGrantSeq: 0)
        }
    }

    /// MAX, never replace: a lower human number cannot silence a higher
    /// composer claim (the composer's safe direction keeps refusing
    /// upward).
    @Test func theFloorTakesTheMaxOfComposerAndHuman() throws {
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 17))
        store.witnessData = nil
        #expect(throws: CeremonyError.epochBehindFleet(signing: 18, installed: 18)) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "over", installedEpoch: 18),
                signer: SoftwareSigner(), store: store,
                confirmedInstalledEpoch: 16, confirmedInstalledGrantSeq: 0)
        }
    }

    /// A restore from a CURRENT backup (nothing actually lost): the
    /// reconciled ceremony signs, and the save re-arms the witness — the
    /// phone returns to the mechanical-trust state.
    @Test func aCurrentBackupReconcilesAndRearms() throws {
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 17))
        store.witnessData = nil
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "current", installedEpoch: 17),
            signer: SoftwareSigner(), store: store,
            confirmedInstalledEpoch: 17, confirmedInstalledGrantSeq: 0)
        #expect(artifacts.epoch == 18)
        #expect(store.witnessData != nil, "the recording save re-armed the witness")
        #expect(try store.load()?.lastSignedEpoch == 18)
    }

    /// With the witness intact the honest path is untouched: the upward
    /// floor still refuses an overstating composer, and a truthful one
    /// signs — no false positive from the new gate.
    @Test func intactWitnessKeepsTheHonestPathAndTheUpwardFloor() throws {
        let signer = SoftwareSigner()
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 17))
        #expect(store.witnessData != nil, "healthy() arms via save")
        #expect(throws: CeremonyError.epochBehindFleet(signing: 18, installed: 18)) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "overstated", installedEpoch: 18),
                signer: signer, store: store)
        }
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "honest", installedEpoch: 17),
            signer: signer, store: store)
        #expect(artifacts.epoch == 18)
    }

    /// Anchor-only records (the fix-2 absent-blob door) still count as
    /// records: the gate fires first, and a reconciled recovery then
    /// composes both fixes — the seed rebuilds from the anchor while the
    /// human's number floors the epoch.
    @Test func anchorOnlyRecordsStillTripTheGateThenRecover() throws {
        let signer = SoftwareSigner()
        let store = AnchorBackedBaselineStore.healthy(baseline(epoch: 17))
        store.baselineData = nil
        store.witnessData = nil
        #expect(throws: CeremonyError.restoreUnreconciled) {
            _ = try CeremonyEngine.sign(
                request: request(new: [newMember("11")], id: "gate", installedEpoch: 16),
                signer: signer, store: store)
        }
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "gate", installedEpoch: 16),
            signer: signer, store: store,
            confirmedInstalledEpoch: 17, confirmedInstalledGrantSeq: 0)
        #expect(artifacts.epoch == 18)
    }

    /// A phone with no records at all has nothing to roll back: the gate
    /// stays silent and the provision path signs epoch 1 exactly as
    /// before — witness absence alone is NOT an event.
    @Test func freshRecordsNeverTripTheGate() throws {
        let store = AnchorBackedBaselineStore()
        #expect(!store.restoreWitnessPresent())
        let artifacts = try CeremonyEngine.sign(
            request: request(new: [newMember("11")], id: "fresh", installedEpoch: 0),
            signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 0, confirmedLastSignedGrantSeq: 0)
        #expect(artifacts.epoch == 1)
    }
}

/// The re-root's phone half (release-readiness R4): what a FRESH phone under
/// a new root does with the two request shapes the composer can emit from
/// the fleet's installed snapshot. The composer half (`compose-request
/// --new-root`) and the agora/seat half (`tools/reroot/rehearse-loopback.sh`)
/// are proved in the spike; this suite proves the signer's floor decides
/// which one a new root can start from.
struct ReRootGenesis {
    /// The installed fleet the re-root leaves: two members at epoch 29.
    private static let retiring = [
        (uuid: fixtureUUID("seat-a"), endpoint: "11", cap: "c1"),
        (uuid: fixtureUUID("seat-b"), endpoint: "22", cap: "c2"),
    ]

    /// The request as `compose-request` writes it: v5, no `existing`, every
    /// installed member as `new` with its keys verbatim and its retiring
    /// uuid as the proposed petname, `grants: none`, at `installedEpoch`
    /// (0 for `--new-root`, the installed epoch for `--transition`).
    private static func composed(installedEpoch: UInt64, id: String) throws -> CeremonyRequest {
        let rows = retiring.map { member in
            #"{"capability_pubkey": ""# + fixtureCapabilityHex(member.cap)
                + #"", "endpoint_id": ""# + String(repeating: member.endpoint, count: 32)
                + #"", "proposed_petname": ""# + member.uuid + #""}"#
        }
        let json =
            #"{"ceremony_id": ""# + id + #"", "existing": [], "grants": {"op": "none"}, "#
            + #""installed_epoch": "# + String(installedEpoch) + #", "new": ["#
            + rows.joined(separator: ", ") + #"], "relays": [], "version": 5}"#
        return try JSONDecoder().decode(CeremonyRequest.self, from: Data(json.utf8))
    }

    /// A phone that has never signed: the provision path's confirmed zeros.
    private static func signFresh(
        _ request: CeremonyRequest, store: AnchorBackedBaselineStore, signer: RootSigner
    ) throws -> CeremonyEngine.Artifacts {
        try CeremonyEngine.sign(
            request: request, signer: signer, store: store,
            confirmedLastSignedEpoch: 0, confirmedLastSignedGrantSeq: 0)
    }

    /// `--new-root`'s shape signs as the new root's epoch 1: every member
    /// re-enrolled under a FRESH uuid, the retiring uuid kept only as the
    /// phone-local petname.
    @Test func theNewRootShapeSignsAsEpochOne() throws {
        let store = AnchorBackedBaselineStore()
        let artifacts = try Self.signFresh(
            try Self.composed(installedEpoch: 0, id: "genesis"), store: store,
            signer: SoftwareSigner())
        #expect(artifacts.epoch == 1)
        #expect(artifacts.certCount == 2)
        #expect(artifacts.grantSet == nil, "a genesis leaves the grant plane untouched")
        let retired = Set(Self.retiring.map(\.uuid))
        #expect(artifacts.allocatedUUIDs.count == 2)
        #expect(artifacts.allocatedUUIDs.allSatisfy(DeviceIdentity.isCanonicalDeviceUUID))
        #expect(retired.isDisjoint(with: artifacts.allocatedUUIDs))
        let petnames = try #require(try store.load()?.petnames)
        #expect(Set(petnames.values) == retired)
    }

    /// `--transition`'s shape carries the installed epoch, and a fresh
    /// phone's epoch 1 is not above it: the floor refuses, so a new root
    /// cannot start from the transition request.
    @Test func theTransitionShapeRefusesOnAFreshPhone() throws {
        let store = AnchorBackedBaselineStore()
        #expect(throws: CeremonyError.epochBehindFleet(signing: 1, installed: 29)) {
            _ = try Self.signFresh(
                try Self.composed(installedEpoch: 29, id: "transition"), store: store,
                signer: SoftwareSigner())
        }
        #expect(try store.load() == nil, "the refusal recorded nothing")
    }

    /// The runbook's trap, pinned so nobody relies on the phone to catch it:
    /// the OLD phone (baseline 29) signs the `--new-root` request as epoch
    /// 30 — an all-new membership that drops every installed member. Only
    /// the fingerprint check before import stands between the two.
    @Test func theOldPhoneWouldSignTheGenesisAsAnIdentityReset() throws {
        let members = Self.retiring.map { member in
            CeremonyRequest.Member(
                name: member.uuid, endpointIDHex: String(repeating: member.endpoint, count: 32),
                capabilityPubkeyHex: fixtureCapabilityHex(member.cap))
        }
        let store = InMemoryBaselineStore(baseline: baseline(epoch: 29, members: members))
        let artifacts = try CeremonyEngine.sign(
            request: try Self.composed(installedEpoch: 0, id: "genesis"),
            signer: SoftwareSigner(), store: store)
        #expect(artifacts.epoch == 30)
        let signed = Set(store.baseline?.members.map(\.name) ?? [])
        #expect(signed.isDisjoint(with: Self.retiring.map(\.uuid)))
    }

    /// Signing 2: the first grant set under the new root, at epoch 2 with
    /// every member `existing` under its NEW uuid and the standing grants
    /// re-issued against those uuids — grant seq 1 from the bootstrap
    /// floor.
    @Test func theSecondSigningCarriesTheGrantsAtSeqOne() throws {
        let signer = SoftwareSigner()
        let store = AnchorBackedBaselineStore()
        let t0: UInt64 = 1_800_000_000
        let now = Date(timeIntervalSince1970: TimeInterval(t0))
        let genesis = try CeremonyEngine.sign(
            request: try Self.composed(installedEpoch: 0, id: "genesis"), signer: signer,
            store: store, confirmedLastSignedEpoch: 0, confirmedLastSignedGrantSeq: 0, now: now)
        let existing = zip(genesis.allocatedUUIDs, Self.retiring).map { uuid, member in
            CeremonyRequest.Existing(
                uuid: uuid, endpointIDHex: String(repeating: member.endpoint, count: 32),
                capabilityPubkeyHex: fixtureCapabilityHex(member.cap))
        }
        let seat = genesis.allocatedUUIDs[0]
        let record = CeremonyRequest.GrantRecord(
            grantID: "adm-reroot-1", subjectUser: "123e4567-e89b-12d3-a456-426614174000",
            seatDeviceUUID: seat, grantClass: .sshAdmission,
            binding: .sshAdmission(
                .init(dialerDeviceUUIDs: [genesis.allocatedUUIDs[1]], targetServices: ["ssh"])),
            notBeforeUnix: t0, expiresAtUnix: t0 + 3_600, useCount: nil, humanInLoop: false)
        let grants = CeremonyRequest(
            version: 5, ceremonyID: "grants", installedEpoch: 1, existing: existing, new: [],
            relays: [],
            grants: .replace(
                .init(installedSeq: 0, refreshIntervalSecs: 604_800, records: [record])))
        let artifacts = try CeremonyEngine.sign(
            request: grants, signer: signer, store: store, now: now)
        #expect(artifacts.epoch == 2)
        #expect(artifacts.grantSetSeq == 1)
        #expect(artifacts.grantSet?.isEmpty == false)
    }
}
