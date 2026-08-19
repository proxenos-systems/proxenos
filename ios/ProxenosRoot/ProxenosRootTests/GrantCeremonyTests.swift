// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The grant-plane ceremony matrix (gortyn/1.1 Chunk E, ADR 0029): the
// signer-owned seq rule and its anti-brick floor, the grant-seat rules,
// the revoke-everything acknowledgment, the anchor's grant-seq arm +
// recovery continuity, the widened restore-reconciliation demand, and the
// GrantDiff view-model — all on the software signer (the CeremonyTests
// mould). The signed set's BYTES are verified by the production crate via
// the committed fixture (produceSwiftFixture + the Rust gate test, M6) —
// not here.

import CryptoKit
import Foundation
import Testing

@testable import ProxenosRoot

private let seatA = fixtureUUID("seat-a")
private let seatB = fixtureUUID("seat-b")
private let subjectUser = "123e4567-e89b-12d3-a456-426614174000"
/// The suite's clock anchor (the GrantFFITests instant): grant windows are
/// absolute, so the engine is driven at a fixed `now`.
private let t0: UInt64 = 1_800_000_000

/// The capability key a fill stands for (the CeremonyTests derivation —
/// cert tag 9 requires an Ed25519 point of exactly prime order, so the
/// fill seeds a real key).
private func capabilityHex(_ fill: String) -> String {
    let unit = Array(fill.lowercased().utf8)
    var seed = Data()
    while seed.count < 32 { seed.append(unit[seed.count % unit.count]) }
    // `try!`: the seed is always exactly 32 bytes by construction.
    let key = try! Curve25519.Signing.PrivateKey(rawRepresentation: seed)
    return key.publicKey.rawRepresentation.map { String(format: "%02x", $0) }.joined()
}

private func seatExisting(_ mnemonic: String, _ fill: String) -> CeremonyRequest.Existing {
    .init(
        uuid: fixtureUUID(mnemonic),
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: capabilityHex("c\(fill.last!)"))
}

private func seatMember(_ mnemonic: String, _ fill: String) -> CeremonyRequest.Member {
    .init(
        name: fixtureUUID(mnemonic),
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: capabilityHex("c\(fill.last!)"))
}

private func enrollingMember(_ fill: String) -> CeremonyRequest.New {
    .init(
        endpointIDHex: String(repeating: fill, count: 32),
        capabilityPubkeyHex: capabilityHex("c\(fill.last!)"),
        proposedPetname: nil)
}

private func grantRequest(
    existing: [CeremonyRequest.Existing] = [],
    new: [CeremonyRequest.New] = [],
    id: String = "grant-ceremony",
    installedEpoch: UInt64 = 3,
    grants: CeremonyRequest.Grants
) -> CeremonyRequest {
    CeremonyRequest(
        version: 5, ceremonyID: id, installedEpoch: installedEpoch,
        existing: existing, new: new, relays: [], grants: grants)
}

private func grantBaseline(
    epoch: UInt64 = 3,
    members: [CeremonyRequest.Member] = [],
    digests: [String: UInt64] = [:],
    tombstones: [Baseline.Tombstone]? = nil,
    grants: GrantPlaneBaseline? = nil,
    knownUserIDs: [String: String]? = nil
) -> Baseline {
    Baseline(
        lastSignedEpoch: epoch, members: members, signedRequestDigests: digests,
        tombstones: tombstones, grants: grants, knownUserIDs: knownUserIDs)
}

/// A valid ssh-admission request record bound to `seat`.
private func admissionRecord(
    id: String = "adm-mac",
    seat: String = seatA,
    subject: String = subjectUser,
    expiresAt: UInt64 = t0 + 3_600,
    useCount: UInt32? = nil
) -> CeremonyRequest.GrantRecord {
    CeremonyRequest.GrantRecord(
        grantID: id, subjectUser: subject, seatDeviceUUID: seat,
        grantClass: .sshAdmission,
        binding: .sshAdmission(
            .init(dialerDeviceUUIDs: [seatA], targetServices: ["ssh"])),
        notBeforeUnix: t0, expiresAtUnix: expiresAt,
        useCount: useCount, humanInLoop: false)
}

/// The same record as the BASELINE records it (through the one wire →
/// history conversion).
private func semanticRecord(_ record: CeremonyRequest.GrantRecord) -> GrantBaselineRecord {
    GrantBaselineRecord(record)
}

private func signNow(
    _ request: CeremonyRequest, signer: RootSigner = SoftwareSigner(),
    store: BaselineStore,
    confirmedInstalledEpoch: UInt64? = nil,
    confirmedInstalledGrantSeq: UInt64? = nil,
    revokeAllAcknowledged: Bool = false
) throws -> CeremonyEngine.Artifacts {
    try CeremonyEngine.sign(
        request: request, signer: signer, store: store,
        confirmedInstalledEpoch: confirmedInstalledEpoch,
        confirmedInstalledGrantSeq: confirmedInstalledGrantSeq,
        revokeAllAcknowledged: revokeAllAcknowledged,
        now: Date(timeIntervalSince1970: TimeInterval(t0)))
}

struct GrantPlaneCeremony {
    /// The signer owns grant-seq monotonicity: whatever the stored
    /// last-signed seq, one `replace` ceremony signs exactly the next one,
    /// persists the SEMANTIC inventory beside it, and pins the subject as
    /// a known user identifier.
    @Test(arguments: [nil, UInt64(3), 41] as [UInt64?])
    func aReplaceOpSignsExactlyLastSignedSeqPlusOne(prior: UInt64?) throws {
        let store = InMemoryBaselineStore(
            baseline: grantBaseline(
                members: [seatMember("seat-a", "11")],
                grants: prior.map { GrantPlaneBaseline(lastSignedSeq: $0, records: []) }))
        let record = admissionRecord()
        let artifacts = try signNow(
            grantRequest(
                existing: [seatExisting("seat-a", "11")],
                grants: .replace(
                    .init(
                        installedSeq: prior ?? 0,
                        refreshIntervalSecs: 604_800,
                        records: [record]))),
            store: store)
        #expect(artifacts.epoch == 4)
        #expect(artifacts.grantSetSeq == (prior ?? 0) + 1)
        #expect(artifacts.grantSet?.isEmpty == false)
        let persisted = store.baseline?.grants
        #expect(persisted?.lastSignedSeq == (prior ?? 0) + 1)
        #expect(persisted?.records == [semanticRecord(record)])
        #expect(persisted?.refreshIntervalSecs == 604_800)
        #expect(persisted?.lastIssuedAtUnix == t0)
        #expect(store.baseline?.knownUserIDs?[subjectUser] == String((prior ?? 0) + 1))
    }

    /// THE ANTI-BRICK FLOOR (the plan's named M5c splice target): the seq
    /// is the ENGINE's `lastSignedSeq + 1`, never a composer value — a
    /// lying `installed_seq` causes refusals, never adoption, and the
    /// boundary discriminates exactly like the epoch floor's.
    @Test func aLyingInstalledGrantSeqRefusesNeverAdopts() throws {
        func store() -> InMemoryBaselineStore {
            InMemoryBaselineStore(
                baseline: grantBaseline(
                    members: [seatMember("seat-a", "11")],
                    grants: GrantPlaneBaseline(lastSignedSeq: 3, records: [])))
        }
        func request(installedSeq: UInt64) -> CeremonyRequest {
            grantRequest(
                existing: [seatExisting("seat-a", "11")],
                grants: .replace(
                    .init(
                        installedSeq: installedSeq, refreshIntervalSecs: nil,
                        records: [admissionRecord()])))
        }
        // A huge claim: refuse naming both seqs, and move NOTHING.
        let lied = store()
        #expect(throws: CeremonyError.grantSeqBehindFleet(signing: 4, installed: 9)) {
            _ = try signNow(request(installedSeq: 9), store: lied)
        }
        #expect(lied.baseline?.grants?.lastSignedSeq == 3, "the refusal moved nothing")

        // The exact boundary: signing 4 against installed 4 still refuses…
        #expect(throws: CeremonyError.grantSeqBehindFleet(signing: 4, installed: 4)) {
            _ = try signNow(request(installedSeq: 4), store: store())
        }

        // …and installed == last-signed (the healthy fleet) signs 4.
        let healthy = store()
        let artifacts = try signNow(request(installedSeq: 3), store: healthy)
        #expect(artifacts.grantSetSeq == 4)
    }

    /// Op `none` is the plane structurally untouched: membership signs
    /// normally, no set is produced, and `lastSignedSeq` and the
    /// inventory do not move.
    @Test func anOpNoneCeremonyLeavesTheGrantPlaneUntouched() throws {
        let standing = GrantPlaneBaseline(
            lastSignedSeq: 3, records: [semanticRecord(admissionRecord())])
        let store = InMemoryBaselineStore(
            baseline: grantBaseline(
                members: [seatMember("seat-a", "11")], grants: standing))
        let artifacts = try signNow(
            grantRequest(existing: [seatExisting("seat-a", "11")], grants: .none),
            store: store)
        #expect(artifacts.epoch == 4)
        #expect(artifacts.grantSet == nil)
        #expect(artifacts.grantSetSeq == nil)
        #expect(store.baseline?.grants == standing)
    }

    /// A record binds a seat this ceremony signs as `existing` — the
    /// three refusals discriminate: unknown, retired, and leaving seats
    /// each refuse by their own name.
    @Test func aGrantSeatMustBeAnExistingMemberOfTheCeremony() throws {
        // Unknown to the ceremony entirely.
        let ghost = fixtureUUID("ghost")
        #expect(
            throws: CeremonyError.grantSeatNotInCeremony(grantID: "adm-mac", uuid: ghost)
        ) {
            _ = try signNow(
                grantRequest(
                    existing: [seatExisting("seat-a", "11")],
                    grants: .replace(
                        .init(
                            installedSeq: 0, refreshIntervalSecs: nil,
                            records: [admissionRecord(seat: ghost)]))),
                store: InMemoryBaselineStore(
                    baseline: grantBaseline(members: [seatMember("seat-a", "11")])))
        }

        // Tombstoned — the retired-identity refusal, one plane over.
        #expect(
            throws: CeremonyError.grantSeatTombstoned(grantID: "adm-mac", uuid: seatB)
        ) {
            _ = try signNow(
                grantRequest(
                    existing: [seatExisting("seat-a", "11")],
                    grants: .replace(
                        .init(
                            installedSeq: 0, refreshIntervalSecs: nil,
                            records: [admissionRecord(seat: seatB)]))),
                store: InMemoryBaselineStore(
                    baseline: grantBaseline(
                        members: [seatMember("seat-a", "11")],
                        tombstones: [.init(uuid: seatB, lastPetname: nil)])))
        }

        // A baseline member this very ceremony removes.
        #expect(
            throws: CeremonyError.grantSeatLeavingFleet(grantID: "adm-mac", uuid: seatB)
        ) {
            _ = try signNow(
                grantRequest(
                    existing: [seatExisting("seat-a", "11")],
                    grants: .replace(
                        .init(
                            installedSeq: 0, refreshIntervalSecs: nil,
                            records: [admissionRecord(seat: seatB)]))),
                store: InMemoryBaselineStore(
                    baseline: grantBaseline(
                        members: [seatMember("seat-a", "11"), seatMember("seat-b", "22")])))
        }
    }

    /// `records: []` against a non-empty baseline is fleet-wide
    /// revocation by omission: legal, and gated on the ENGINE-enforced
    /// acknowledgment — the acknowledged ceremony signs a zero-record set
    /// and the revoked ids enter the seen-decision memory.
    @Test func revokeEverythingNeedsTheExplicitAcknowledgment() throws {
        func store() -> InMemoryBaselineStore {
            InMemoryBaselineStore(
                baseline: grantBaseline(
                    members: [seatMember("seat-a", "11")],
                    grants: GrantPlaneBaseline(
                        lastSignedSeq: 3, records: [semanticRecord(admissionRecord())])))
        }
        let revokeAll = grantRequest(
            existing: [seatExisting("seat-a", "11")],
            grants: .replace(.init(installedSeq: 3, refreshIntervalSecs: nil, records: [])))

        let unacknowledged = store()
        #expect(throws: CeremonyError.revokeAllUnacknowledged(revoking: 1)) {
            _ = try signNow(revokeAll, store: unacknowledged)
        }
        #expect(unacknowledged.baseline?.grants?.records.count == 1, "nothing moved")

        let acknowledged = store()
        let artifacts = try signNow(
            revokeAll, store: acknowledged, revokeAllAcknowledged: true)
        #expect(artifacts.grantSetSeq == 4)
        #expect(artifacts.grantSet?.isEmpty == false, "a zero-record set still signs")
        #expect(acknowledged.baseline?.grants?.records == [])
        #expect(acknowledged.baseline?.grants?.revokedIDs == ["adm-mac": 4])
    }

    /// The replay ledger covers grant ceremonies end to end: the digest
    /// folds the grant block (M5b), so re-feeding the exact artifact
    /// refuses naming the epoch it signed.
    @Test func theReplayLedgerRefusesAGrantCeremonyReplay() throws {
        let store = InMemoryBaselineStore(
            baseline: grantBaseline(members: [seatMember("seat-a", "11")]))
        let request = grantRequest(
            existing: [seatExisting("seat-a", "11")],
            grants: .replace(
                .init(
                    installedSeq: 0, refreshIntervalSecs: nil,
                    records: [admissionRecord()])))
        let artifacts = try signNow(request, store: store)
        #expect(artifacts.epoch == 4)
        #expect(throws: CeremonyError.alreadySigned(epoch: 4)) {
            _ = try signNow(request, store: store)
        }
    }

    /// A failed persist drops ALL artifacts — the grant set rides the
    /// same return, so a signed set never leaves the device unrecorded.
    @Test func aFailedPersistDropsTheGrantSetToo() throws {
        let store = InMemoryBaselineStore(
            baseline: grantBaseline(members: [seatMember("seat-a", "11")]))
        store.failNextSave = true
        #expect(throws: BaselineStoreError.keychain(-1)) {
            _ = try signNow(
                grantRequest(
                    existing: [seatExisting("seat-a", "11")],
                    grants: .replace(
                        .init(
                            installedSeq: 0, refreshIntervalSecs: nil,
                            records: [admissionRecord()]))),
                store: store)
        }
        #expect(store.baseline?.grants == nil, "the failed save recorded nothing")
    }

    /// The restore-reconciliation gate now demands BOTH human floors: a
    /// same-device restore rolls the grant records back with the
    /// membership records, and this ceremony's save re-arms the witness —
    /// so the grant seq must be reconciled now, whatever the op.
    @Test func theRestoreGateDemandsTheGrantSeqConfirmationToo() throws {
        func restoredStore() -> AnchorBackedBaselineStore {
            let store = AnchorBackedBaselineStore.healthy(
                grantBaseline(
                    epoch: 17,
                    grants: GrantPlaneBaseline(lastSignedSeq: 2, records: [])))
            store.witnessData = nil
            return store
        }
        let request = grantRequest(
            new: [enrollingMember("11")], installedEpoch: 17, grants: .none)

        #expect(throws: CeremonyError.restoreUnreconciled) {
            _ = try signNow(request, store: restoredStore(), confirmedInstalledEpoch: 17)
        }
        #expect(throws: CeremonyError.restoreUnreconciled) {
            _ = try signNow(request, store: restoredStore(), confirmedInstalledGrantSeq: 2)
        }
        let store = restoredStore()
        let artifacts = try signNow(
            request, store: store,
            confirmedInstalledEpoch: 17, confirmedInstalledGrantSeq: 2)
        #expect(artifacts.epoch == 18)
        #expect(store.witnessData != nil, "the recording save re-armed the witness")
    }

    /// The human's grant-seq reconciliation value restores the downward
    /// guarantee: a rolled-back grant record surfaces as
    /// records-behind-fleet even on an op-`none` ceremony — signing would
    /// consume the restore evidence, so the stale plane must surface NOW.
    @Test func theGrantFloorHonorsTheHumanReconciliationValue() throws {
        let store = AnchorBackedBaselineStore.healthy(
            grantBaseline(
                epoch: 17,
                grants: GrantPlaneBaseline(lastSignedSeq: 2, records: [])))
        store.witnessData = nil
        #expect(throws: CeremonyError.grantSeqBehindFleet(signing: 3, installed: 5)) {
            _ = try signNow(
                grantRequest(new: [enrollingMember("11")], installedEpoch: 17, grants: .none),
                store: store,
                confirmedInstalledEpoch: 17, confirmedInstalledGrantSeq: 5)
        }
    }

    /// The preflight surfaces the same grant refusals sign enforces, so
    /// the import screen shows them before any approval.
    @Test func preflightSurfacesTheGrantRefusalsSignWillEnforce() {
        let refusals = CeremonyEngine.preflight(
            request: grantRequest(
                existing: [seatExisting("seat-a", "11")],
                grants: .replace(
                    .init(
                        installedSeq: 7, refreshIntervalSecs: nil,
                        records: [admissionRecord(seat: fixtureUUID("ghost"))]))),
            baseline: grantBaseline(
                members: [seatMember("seat-a", "11")],
                grants: GrantPlaneBaseline(lastSignedSeq: 1, records: [])))
        #expect(
            refusals.contains {
                $0.contains("grant set seq 2") && $0.contains("installed grant seq 7")
            })
        #expect(refusals.contains { $0.contains("not part of this ceremony's membership") })
    }
}

struct GrantAnchorAndRecovery {
    /// The decision-16 guard's grant arm: a baseline whose grant seq went
    /// backwards against the anchor is an IDENTITY EVENT, named.
    @Test func theAnchorCatchesAGrantSeqRollback() throws {
        let store = AnchorBackedBaselineStore.healthy(
            grantBaseline(
                epoch: 5, grants: GrantPlaneBaseline(lastSignedSeq: 5, records: [])))
        store.baselineData = try JSONEncoder().encode(
            grantBaseline(
                epoch: 5, grants: GrantPlaneBaseline(lastSignedSeq: 3, records: [])))
        #expect {
            _ = try store.load()
        } throws: { error in
            guard case BaselineStoreError.regressed(let reason) = error else {
                return false
            }
            return reason.contains("grant seq went backwards")
        }

        // Losing the whole grant record is the same regression.
        store.baselineData = try JSONEncoder().encode(grantBaseline(epoch: 5))
        #expect {
            _ = try store.load()
        } throws: { error in
            guard case BaselineStoreError.regressed(let reason) = error else {
                return false
            }
            return reason.contains("grant seq went backwards")
        }
    }

    /// The anchor's grant arm is monotonic max — a lower later value can
    /// never pull the high-water down.
    @Test func theAnchorGrantSeqOnlyGrows() {
        let anchor = BaselineAnchor.empty.advanced(
            by: grantBaseline(
                epoch: 1, grants: GrantPlaneBaseline(lastSignedSeq: 5, records: [])))
        #expect(anchor.lastSignedGrantSeq == 5)
        let after = anchor.advanced(
            by: grantBaseline(
                epoch: 2, grants: GrantPlaneBaseline(lastSignedSeq: 3, records: [])))
        #expect(after.lastSignedGrantSeq == 5)
        // A grants-free baseline leaves the arm untouched too.
        #expect(after.advanced(by: grantBaseline(epoch: 3)).lastSignedGrantSeq == 5)
    }

    /// A pre-Chunk-E stored anchor decodes with the grant arm nil and
    /// never false-positives against a grants-free baseline.
    @Test func aPreChunkEAnchorDecodesWithNilGrantSeq() throws {
        let json = #"{"lastSignedEpoch": 7, "signedRequestDigestKeys": ["k"], "#
            + #""tombstoneUUIDs": []}"#
        let anchor = try JSONDecoder().decode(BaselineAnchor.self, from: Data(json.utf8))
        #expect(anchor.lastSignedGrantSeq == nil)
        #expect(anchor.regression(of: grantBaseline(epoch: 7, digests: ["k": 7])) == nil)
    }

    /// Blob loss beside a surviving anchor: recovery seeds seq CONTINUITY
    /// (no brick, no reuse) with an honestly-lost inventory, and the next
    /// signed replace set clears the rebuilt marker — authority restored.
    @Test func recoveryKeepsGrantSeqContinuityWithoutTheInventory() throws {
        let store = AnchorBackedBaselineStore.healthy(
            grantBaseline(
                epoch: 17,
                grants: GrantPlaneBaseline(
                    lastSignedSeq: 5, records: [semanticRecord(admissionRecord())])))
        store.corruptBaselineBlob()

        let seeded = CeremonyEngine.recoveryBaseline(
            anchor: store.anchor, confirmedLastSignedEpoch: nil)
        #expect(
            seeded?.grants
                == GrantPlaneBaseline(
                    lastSignedSeq: 5, records: [], rebuiltFromAnchorAtSeq: 5))

        // The recovery ceremony (all-new, the identity-reset shape) signs
        // the NEXT seq — but the honestly-lost inventory means an empty set
        // may revoke standing grants the phone can no longer enumerate.
        #expect(throws: CeremonyError.revokeAllUnacknowledgedUnknownInventory) {
            _ = try signNow(
                grantRequest(
                    new: [enrollingMember("11")], installedEpoch: 17,
                    grants: .replace(
                        .init(installedSeq: 5, refreshIntervalSecs: nil, records: []))),
                store: store)
        }
        let artifacts = try signNow(
            grantRequest(
                new: [enrollingMember("11")], installedEpoch: 17,
                grants: .replace(
                    .init(installedSeq: 5, refreshIntervalSecs: nil, records: []))),
            store: store, revokeAllAcknowledged: true)
        #expect(artifacts.epoch == 18)
        #expect(artifacts.grantSetSeq == 6)
        let persisted = try store.load()?.grants
        #expect(persisted?.lastSignedSeq == 6)
        #expect(persisted?.rebuiltFromAnchorAtSeq == nil)
    }

    /// With both baseline items gone, the operator's independently verified
    /// grant counter reconstructs signer continuity; a stale request floor
    /// cannot trick the phone into restarting at seq 1.
    @Test func bareRecoveryRestoresTheGrantCounterBeforeSigning() throws {
        let store = InMemoryBaselineStore()
        let request = grantRequest(
            new: [enrollingMember("11")], installedEpoch: 17,
            grants: .replace(
                .init(installedSeq: 0, refreshIntervalSecs: nil, records: [])))
        #expect(throws: CeremonyError.grantSeqConfirmationMissing) {
            _ = try CeremonyEngine.sign(
                request: request, signer: SoftwareSigner(), store: store,
                confirmedLastSignedEpoch: 17,
                now: Date(timeIntervalSince1970: TimeInterval(t0)))
        }
        let artifacts = try CeremonyEngine.sign(
            request: request, signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 17, confirmedLastSignedGrantSeq: 5,
            revokeAllAcknowledged: true,
            now: Date(timeIntervalSince1970: TimeInterval(t0)))
        #expect(artifacts.epoch == 18)
        #expect(artifacts.grantSetSeq == 6)
        #expect(store.baseline?.grants?.lastSignedSeq == 6)
    }

    /// Even op `none` must record the recovered counter before the save
    /// re-arms the witness; otherwise the first later replace would restart.
    @Test func bareRecoveryCarriesTheGrantCounterThroughOpNone() throws {
        let store = InMemoryBaselineStore()
        let artifacts = try CeremonyEngine.sign(
            request: grantRequest(
                new: [enrollingMember("11")], installedEpoch: 17, grants: .none),
            signer: SoftwareSigner(), store: store,
            confirmedLastSignedEpoch: 17, confirmedLastSignedGrantSeq: 5,
            now: Date(timeIntervalSince1970: TimeInterval(t0)))
        #expect(artifacts.grantSet == nil)
        #expect(store.baseline?.grants?.lastSignedSeq == 5)
        #expect(store.baseline?.grants?.rebuiltFromAnchorAtSeq == 5)
    }
}

struct GrantDiffModel {
    private let recordA = semanticRecord(admissionRecord(id: "adm-mac"))
    private let recordB = semanticRecord(admissionRecord(id: "adm-odin", seat: seatA))

    private func replace(
        _ records: [CeremonyRequest.GrantRecord],
        installedSeq: UInt64 = 3,
        refresh: UInt64? = nil
    ) -> CeremonyRequest.Grants {
        .replace(
            .init(
                installedSeq: installedSeq, refreshIntervalSecs: refresh,
                records: records))
    }

    /// REVOCATION BY OMISSION IS LOUD (the plan's named M5c splice
    /// target): a baseline record the request omits lands in the REVOKED
    /// section as its full former card — and an empty request against a
    /// non-empty baseline raises the revoke-everything flag.
    @Test func revocationByOmissionIsLoud() {
        let baseline = GrantPlaneBaseline(
            lastSignedSeq: 7, records: [recordA, recordB])
        let diff = GrantDiff.compute(
            baseline: baseline, knownUserIDs: [subjectUser: "3"],
            grants: replace([admissionRecord(id: "adm-mac")]))
        #expect(diff.change?.revoked == [recordB], "the full former card, not an id")
        #expect(diff.change?.revokesEverything == false)
        #expect(diff.change?.oldSeq == 7)
        #expect(diff.change?.newSeq == 8)

        let revokeAll = GrantDiff.compute(
            baseline: baseline, knownUserIDs: nil, grants: replace([]))
        #expect(revokeAll.change?.revoked == [recordA, recordB])
        #expect(revokeAll.change?.revokesEverything == true)
    }

    /// The diff partitions by grant id: identical rows collapse to
    /// unchanged, a moved field yields a CHANGED card naming the exact
    /// field old → new, and an unknown id is an addition.
    @Test func addedChangedUnchangedPartitionByGrantID() {
        let changed = admissionRecord(id: "adm-odin", expiresAt: t0 + 7_200)
        let diff = GrantDiff.compute(
            baseline: GrantPlaneBaseline(lastSignedSeq: 7, records: [recordA, recordB]),
            knownUserIDs: [subjectUser: "3"],
            grants: replace([
                admissionRecord(id: "adm-mac"), changed,
                admissionRecord(id: "adm-frigg"),
            ]))
        #expect(diff.change?.unchanged == [recordA])
        #expect(diff.change?.added.map(\.id) == ["adm-frigg"])
        #expect(diff.change?.changed.map(\.id) == ["adm-odin"])
        #expect(
            diff.change?.changed.first?.fieldChanges == [
                GrantDiff.FieldChange(
                    field: "expires_at", old: String(t0 + 3_600), new: String(t0 + 7_200))
            ])
    }

    /// A binding dimension is a named field change too, and a class move
    /// collapses to the whole-binding row beside the class row.
    @Test func bindingDimensionsChangeByName() {
        let rebound = CeremonyRequest.GrantRecord(
            grantID: "adm-mac", subjectUser: subjectUser, seatDeviceUUID: seatA,
            grantClass: .sshAdmission,
            binding: .sshAdmission(
                .init(dialerDeviceUUIDs: [seatB], targetServices: ["ssh"])),
            notBeforeUnix: t0, expiresAtUnix: t0 + 3_600,
            useCount: nil, humanInLoop: false)
        let diff = GrantDiff.compute(
            baseline: GrantPlaneBaseline(lastSignedSeq: 1, records: [recordA]),
            knownUserIDs: nil, grants: replace([rebound]))
        #expect(
            diff.change?.changed.first?.fieldChanges == [
                GrantDiff.FieldChange(field: "dialer_device_uuids", old: seatA, new: seatB)
            ])

        let reclassed = CeremonyRequest.GrantRecord(
            grantID: "adm-mac", subjectUser: subjectUser, seatDeviceUUID: seatA,
            grantClass: .inferenceEgress,
            binding: .inferenceEgress(
                .init(
                    providerScopes: [
                        .init(
                            provider: "anthropic", anyEndpointHost: true,
                            endpointHost: "", anyModel: true, models: [])
                    ],
                    anyRequestClass: true, requestClasses: [])),
            notBeforeUnix: t0, expiresAtUnix: t0 + 3_600,
            useCount: nil, humanInLoop: false)
        let classFields = GrantDiff.compute(
            baseline: GrantPlaneBaseline(lastSignedSeq: 1, records: [recordA]),
            knownUserIDs: nil, grants: replace([reclassed])
        ).change?.changed.first?.fieldChanges
        #expect(classFields?.map(\.field) == ["class", "binding"])
    }

    /// A re-appearing revoked id is a SEEN decision: the added row names
    /// the seq that revoked it, so a budget re-arm can never read as a
    /// plain addition.
    @Test func aReAppearingRevokedIDRendersAsASeenDecision() {
        let diff = GrantDiff.compute(
            baseline: GrantPlaneBaseline(
                lastSignedSeq: 7, records: [], revokedIDs: ["adm-mac": 4]),
            knownUserIDs: nil,
            grants: replace([
                admissionRecord(id: "adm-mac"), admissionRecord(id: "adm-frigg"),
            ]))
        let bySeq = Dictionary(
            uniqueKeysWithValues: (diff.change?.added ?? []).map {
                ($0.id, $0.previouslyRevokedAtSeq)
            })
        #expect(bySeq["adm-mac"] == UInt64(4))
        #expect(bySeq["adm-frigg"] == UInt64?.none)
    }

    /// Op `none` computes no sections — the view renders the one
    /// untouched line from exactly this state.
    @Test func opNoneIsOneUntouchedLine() {
        let diff = GrantDiff.compute(
            baseline: GrantPlaneBaseline(lastSignedSeq: 7, records: [recordA]),
            knownUserIDs: nil, grants: .none)
        #expect(diff.change == nil)
        #expect(!diff.inventoryRebuilt)
    }

    /// The anchor-seeded rebuild is the one inventory-shaped state:
    /// everything reads as ADDED and the banner flag stays up — removals
    /// cannot be shown, and the model never pretends otherwise.
    @Test func theRebuiltInventoryCannotShowRemovals() {
        let diff = GrantDiff.compute(
            baseline: GrantPlaneBaseline(
                lastSignedSeq: 5, records: [], rebuiltFromAnchorAtSeq: 5),
            knownUserIDs: nil, grants: replace([admissionRecord(id: "adm-mac")]))
        #expect(diff.inventoryRebuilt)
        #expect(diff.change?.added.map(\.id) == ["adm-mac"])
        #expect(diff.change?.revoked == [])

        let empty = GrantDiff.compute(
            baseline: GrantPlaneBaseline(
                lastSignedSeq: 5, records: [], rebuiltFromAnchorAtSeq: 5),
            knownUserIDs: nil, grants: replace([]))
        #expect(empty.change?.revokesEverything == true)
    }

    /// The NEW-user badge's membership: a subject the phone never pinned
    /// is flagged; a pinned one is not.
    @Test func aNewUserIdentifierIsFlagged() {
        let unknown = GrantDiff.compute(
            baseline: nil, knownUserIDs: nil,
            grants: replace([admissionRecord()], installedSeq: 0))
        #expect(unknown.change?.newUserIdentifiers == [subjectUser])

        let known = GrantDiff.compute(
            baseline: nil, knownUserIDs: [subjectUser: "1"],
            grants: replace([admissionRecord()], installedSeq: 0))
        #expect(known.change?.newUserIdentifiers == [])
    }
}
