// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The epoch>1 ceremony core (byzantion/2.3; v4 as of gortyn/1.1 — ADR
/// 0030) — the signer owns epoch monotonicity: sign at exactly
/// `last_signed + 1` against the phone's OWN baseline, floored by the
/// request's `installed_epoch` (refuse, never skip ahead), re-minting ALL
/// certs per ceremony. This phone ALLOCATES every new member's device
/// UUID; the composer cannot select, revive, or collide one. UI-independent,
/// so the simulator suite drives it on a software signer.
///
/// Absorbs the M1.5 ProvisionFlow: epoch 1 is not a special path, just the
/// fresh `{lastSignedEpoch: 0, members: []}` baseline.
enum CeremonyEngine {
    static let defaultValiditySeconds: UInt64 = 90 * 24 * 3600

    struct Artifacts {
        /// The epoch this ceremony signed — `snapshot-<epoch>.bin` on export.
        let epoch: UInt64
        /// `root-pub.sec1` — the 65-byte uncompressed SEC1 public key.
        let rootPublicKeyX963: Data
        /// The encoded SignedSnapshot at `epoch`.
        let snapshot: Data
        let certCount: Int
        /// The uuids this ceremony allocated, aligned with `request.new`.
        let allocatedUUIDs: [String]
        /// The encoded root-signed GrantSet, when this ceremony carried a
        /// `replace` op — `grant-set-<seq>.bin` on export. `nil` = op
        /// `none`: the grant plane structurally untouched.
        let grantSet: Data?
        /// The seq the grant set was signed at (the engine's
        /// `lastSignedSeq + 1`, never a composer value).
        let grantSetSeq: UInt64?

        /// What the export holds, by file name.
        var files: [String: Data] {
            var files = [
                "root-pub.sec1": rootPublicKeyX963,
                "snapshot-\(epoch).bin": snapshot,
            ]
            if let grantSet, let grantSetSeq {
                files["grant-set-\(grantSetSeq).bin"] = grantSet
            }
            return files
        }
    }

    /// What this phone's store held at one moment: the review shows it, and
    /// `sign` works from it only while the store still holds the same.
    struct StoredRecords: Equatable {
        enum Record: Equatable {
            case absent, unreadable
            case present(Baseline)
        }

        let record: Record
        let anchor: BaselineAnchor?
        let witnessPresent: Bool

        /// A REGRESSED record and a keychain error throw: neither is loss.
        init(in store: BaselineStore) throws {
            do {
                record = try store.load().map(Record.present) ?? .absent
            } catch BaselineStoreError.corrupt {
                record = .unreadable
            }
            anchor = store.recoveryAnchor()
            witnessPresent = store.restoreWitnessPresent()
        }

        var baseline: Baseline? {
            if case .present(let baseline) = record { return baseline }
            return nil
        }
    }

    /// The listed epoch that bars `root` from signing `epoch`, or `nil`: the
    /// newest one from `epoch` on whose files this root signed, or do not say
    /// which root did. The list may have gaps, so a later epoch's files also
    /// tell that `epoch` is past.
    static func barringEpoch(
        _ epoch: UInt64, root: Data, listed: [(epoch: UInt64, root: Data?)]
    ) -> UInt64? {
        listed.filter { $0.epoch >= epoch && ($0.root == nil || $0.root == root) }
            .map(\.epoch).max()
    }

    /// What becomes of a signing's files that were written but not yet moved
    /// to the export list, because the app stopped in between.
    enum WaitingFiles: Equatable {
        case place, remove, leave
    }

    /// Only the records say whether a signing counts: `sign` writes the files
    /// first and saves the record second. Files the record names go to the
    /// list; files it does not name were never recorded, their epoch is
    /// signed anew, and they are removed. Beside a lost record the anchor
    /// counts: it only grows, so at that epoch or later it names every
    /// signing up to it. Where neither can tell, or `nil` records could not
    /// be read now, nothing is decided and the files wait.
    static func waitingFiles(
        epoch: UInt64, requestDigest: String, records: StoredRecords?
    ) -> WaitingFiles {
        guard let records else { return .leave }
        if let baseline = records.baseline {
            // 0 is the recovery rebuild's sentinel: this request was signed,
            // and which epoch it made is lost.
            let signedAs = baseline.signedRequestDigests[requestDigest]
            return signedAs == epoch || signedAs == 0 ? .place : .remove
        }
        guard let anchor = records.anchor, anchor.lastSignedEpoch >= epoch else {
            return .leave
        }
        return anchor.signedRequestDigestKeys.contains(requestDigest) ? .place : .remove
    }

    /// The refusals a baseline-bearing import can already see, computed
    /// pure so the UI surfaces them at IMPORT time — sign re-enforces
    /// every one authoritatively (the same rules, same order).
    /// `recovering` marks an anchor-seeded rebuild standing in for a lost
    /// blob: `existing` members then refuse with the loss-path message (a
    /// rebuild has no membership to validate against, exactly like sign),
    /// and the per-member checks are skipped as subsumed.
    static func preflight(
        request: CeremonyRequest, baseline: Baseline?, recovering: Bool = false
    ) -> [String] {
        var refusals: [String] = []
        guard let baseline else {
            if !request.existing.isEmpty {
                refusals.append(
                    CeremonyError.existingMembersWithoutBaseline.errorDescription ?? "")
            }
            refusals.append(
                contentsOf: grantRefusals(request: request, baseline: nil))
            return refusals
        }
        if recovering && !request.existing.isEmpty {
            refusals.append(
                CeremonyError.existingMembersWithoutBaseline.errorDescription ?? "")
        }
        if let signedAs = baseline.signedRequestDigests[request.canonicalDigest] {
            refusals.append(
                CeremonyError.alreadySigned(epoch: signedAs).errorDescription ?? "")
        }
        let signing = baseline.lastSignedEpoch + 1
        if signing <= request.installedEpoch {
            refusals.append(
                CeremonyError.epochBehindFleet(
                    signing: signing, installed: request.installedEpoch
                ).errorDescription ?? "")
        }
        if !recovering {
            let memberUUIDs = Set(baseline.members.map(\.name))
            let tombstoned = Set((baseline.tombstones ?? []).map(\.uuid))
            for member in request.existing {
                if tombstoned.contains(member.uuid) {
                    refusals.append(
                        CeremonyError.identityTombstoned(member.uuid).errorDescription ?? "")
                } else if !memberUUIDs.contains(member.uuid) {
                    refusals.append(
                        CeremonyError.existingNotInBaseline(member.uuid).errorDescription
                            ?? "")
                } else if member.capabilityPubkeyHex == nil,
                    baseline.members.first(where: { $0.name == member.uuid })?
                        .capabilityPubkeyHex != nil
                {
                    // A key the record holds, dropped by the request: refused,
                    // never signed as "unchanged". Named by the local name.
                    let petname = baseline.petnames?[member.uuid]?
                        .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    refusals.append(
                        CeremonyError.capabilityKeyRemoved(
                            petname.isEmpty ? member.uuid : petname
                        ).errorDescription ?? "")
                }
            }
        }
        refusals.append(contentsOf: grantRefusals(request: request, baseline: baseline))
        return refusals
    }

    /// The grant-plane refusals `sign` will enforce, as preflight rows:
    /// the seq floor against the REQUEST's `installed_seq` (the human's
    /// reconciliation value is sign-time-only) and the per-record seat
    /// rules. The revoke-everything acknowledgment is deliberately NOT
    /// here — it is an approval-surface toggle, not an import-visible
    /// defect.
    private static func grantRefusals(
        request: CeremonyRequest, baseline: Baseline?
    ) -> [String] {
        guard case .replace(let replace) = request.grants else { return [] }
        var refusals: [String] = []
        let grantSigning = (baseline?.grants?.lastSignedSeq ?? 0) + 1
        if grantSigning <= replace.installedSeq {
            refusals.append(
                CeremonyError.grantSeqBehindFleet(
                    signing: grantSigning, installed: replace.installedSeq
                ).errorDescription ?? "")
        }
        let existingUUIDs = Set(request.existing.map(\.uuid))
        let memberUUIDs = Set((baseline?.members ?? []).map(\.name))
        let tombstoned = Set((baseline?.tombstones ?? []).map(\.uuid))
        for record in replace.records {
            if tombstoned.contains(record.seatDeviceUUID) {
                refusals.append(
                    CeremonyError.grantSeatTombstoned(
                        grantID: record.grantID, uuid: record.seatDeviceUUID
                    ).errorDescription ?? "")
            } else if existingUUIDs.contains(record.seatDeviceUUID) {
                continue
            } else if memberUUIDs.contains(record.seatDeviceUUID) {
                refusals.append(
                    CeremonyError.grantSeatLeavingFleet(
                        grantID: record.grantID, uuid: record.seatDeviceUUID
                    ).errorDescription ?? "")
            } else {
                refusals.append(
                    CeremonyError.grantSeatNotInCeremony(
                        grantID: record.grantID, uuid: record.seatDeviceUUID
                    ).errorDescription ?? "")
            }
        }
        return refusals
    }

    /// The recovery rebuild for an unusable (corrupt or absent) baseline
    /// blob beside a surviving decision-16 anchor: seeded from the
    /// anchor's monotonic quantities, so the rebuilt record can never
    /// regress against the anchor that `save()` will advance by union — a
    /// bare rebuild that dropped tombstones or ledger keys the anchor
    /// remembers would throw `.regressed` on every later load,
    /// permanently. The epoch floors at the anchor's high-water (the
    /// manual confirmation is honored only UPWARD — the anchor advanced
    /// on every save, so nothing below it was ever unsigned); ledger keys
    /// re-arm replay refusal under the sentinel epoch 0 (the anchor holds
    /// keys only; `alreadySigned` renders 0 as an epoch lost in
    /// recovery); tombstone uuids keep retirement detectable, their
    /// petnames display-only and gone. Membership is NOT recoverable (the
    /// anchor deliberately holds none), so recovery ceremonies remain the
    /// all-`new` identity-reset shape. On bare total loss, BOTH human
    /// confirmations reconstruct the lost signer-owned counters; `nil`
    /// when there is no anchor and neither confirmation is present.
    static func recoveryBaseline(
        anchor: BaselineAnchor?, confirmedLastSignedEpoch: UInt64?,
        confirmedLastSignedGrantSeq: UInt64? = nil
    ) -> Baseline? {
        guard anchor != nil || confirmedLastSignedEpoch != nil
            || confirmedLastSignedGrantSeq != nil
        else { return nil }
        let seed = anchor ?? .empty
        var rebuilt = Baseline(
            lastSignedEpoch: max(seed.lastSignedEpoch, confirmedLastSignedEpoch ?? 0),
            members: [],
            signedRequestDigests: Dictionary(
                uniqueKeysWithValues: seed.signedRequestDigestKeys.map { ($0, 0) }))
        if !seed.tombstoneUUIDs.isEmpty {
            rebuilt.tombstones = seed.tombstoneUUIDs.sorted().map {
                Baseline.Tombstone(uuid: $0, lastPetname: nil)
            }
        }
        // The grant plane's continuity (Chunk E): the anchor holds the seq
        // high-water only, so recovery keeps the anti-brick counter alive
        // (no reuse, no skip) while the INVENTORY is honestly lost — the
        // rebuilt marker keeps the diff under the "removals cannot be
        // shown" banner until a signed replace set restores authority.
        if let grantSeq = [seed.lastSignedGrantSeq, confirmedLastSignedGrantSeq]
            .compactMap({ $0 }).max()
        {
            rebuilt.grants = GrantPlaneBaseline(
                lastSignedSeq: grantSeq,
                records: [],
                rebuiltFromAnchorAtSeq: grantSeq)
        }
        return rebuilt
    }

    /// Sign one ceremony. The stored baseline ALWAYS wins:
    /// `confirmedLastSignedEpoch` (the loss path's manual confirmation) is
    /// honored only when the phone has no decodable baseline — and even
    /// then only UPWARD from the surviving anchor's high-water (the
    /// recovery rebuild is seeded from the anchor, so a confirmation can
    /// never override or roll back what the anchor remembers). On the
    /// loss path a request carrying `existing` members REFUSES: with no
    /// baseline there is nothing to validate membership against, and
    /// there is no trust-the-composer recovery (ADR 0030 decision 9) —
    /// only the all-`new` identity-reset shape signs from a confirmed
    /// (or anchor-recovered) epoch.
    ///
    /// `reviewed` is what the review was made from. When the store holds
    /// anything else now, the review shows another ceremony than the one
    /// that would be signed: refused first, before any key prompt.
    ///
    /// The guard order is load-bearing: the restore-reconciliation gate
    /// (prior records + an absent witness + no human floor → refuse
    /// before consulting records that may be rolled back) → replay ledger
    /// → the epoch floor (refuse when `lastSignedEpoch + 1 <=
    /// max(installed_epoch, confirmedInstalledEpoch)` — a restored or
    /// rolled-back baseline must SURFACE, never be papered over by a
    /// quietly bumped epoch; the MAX matters both ways: the composer's
    /// claim keeps refusing upward, and in the witness-absent state the
    /// human's number restores the downward guarantee the
    /// composer-controlled integer cannot provide) → the export list
    /// (refuse when it holds files of this epoch or a later one that this
    /// root signed, or that do not say which root did) → the GRANT-seq floor
    /// (the same rule on the grant plane's counter: refuse when
    /// `lastSignedSeq + 1 <= max(request installed_seq,
    /// confirmedInstalledGrantSeq)`, never skip ahead) →
    /// existing-membership + tombstone checks → the grant-seat rules
    /// (every record must bind a seat this ceremony signs as `existing`;
    /// tombstoned and leaving seats refuse by name) → the
    /// revoke-everything acknowledgment (an empty record set against a
    /// non-empty baseline is fleet-wide revocation by omission — it needs
    /// the explicit flag, engine-enforced, never UI-only) → an earlier
    /// signing's waiting files settled (refuse while they cannot be) → UUID
    /// allocation (this phone's, `SecRandomCopyBytes`; a collision with
    /// baseline ∪ tombstones refuses — the allocator-bug backstop) →
    /// mint/sign certs → snapshot → the grant records + set (sorted by
    /// grant id; `seq = lastSignedSeq + 1`, `issued_at` = this phone's
    /// clock — one contiguous signing batch, so a single `.userPresence`
    /// evaluation covers certs + snapshot + records + set) → write every
    /// file where the export list does not look → persist the
    /// advanced baseline (petname map + tombstones + the grant plane's
    /// semantic inventory included; the save re-arms the witness) → move
    /// the files to the list in one step → only
    /// then return. A stop of the app between two of these steps is settled
    /// by `waitingFiles`, and so is a failed persist: files the record does
    /// not name are dropped, the grant set with them (a signed set never
    /// leaves the device unrecorded); a cancelled presence evaluation fails before the
    /// baseline moves.
    ///
    /// `confirmedInstalledEpoch` and `confirmedInstalledGrantSeq` are the
    /// reconciliation values — human-typed from a trusted seat's Fleet
    /// and Grants panes, transient, never persisted and never part of the
    /// replay digest (they are not part of the ceremony bytes). BOTH are
    /// REQUIRED exactly when records exist but the restore witness is
    /// absent: a same-device restore rolls the grant records back with
    /// the membership records, and this ceremony's save re-arms the
    /// witness — the restore evidence is consumed NOW, whatever the op,
    /// so the grant floor must be reconciled now too.
    ///
    /// `allocatedNewUUIDs` lets the UI allocate at import so the approver
    /// SEES the identities they approve — sign then binds exactly those;
    /// `nil` allocates here. `newMemberPetnames` carries the operator's
    /// edited proposals (aligned with `request.new`; `nil` = the request's
    /// proposals) — re-bounded here at accept, the authoritative check.
    static func sign(
        request: CeremonyRequest,
        signer: RootSigner,
        store: BaselineStore,
        reviewed: StoredRecords,
        files: SignedFiles,
        confirmedLastSignedEpoch: UInt64? = nil,
        confirmedLastSignedGrantSeq: UInt64? = nil,
        confirmedInstalledEpoch: UInt64? = nil,
        confirmedInstalledGrantSeq: UInt64? = nil,
        revokeAllAcknowledged: Bool = false,
        allocatedNewUUIDs: [String]? = nil,
        newMemberPetnames: [String?]? = nil,
        now: Date = Date(),
        validitySeconds: UInt64 = defaultValiditySeconds
    ) throws -> Artifacts {
        let records = try StoredRecords(in: store)
        guard records == reviewed else { throw CeremonyError.recordsChangedSinceReview }
        // A corrupt baseline IS baseline loss (the UI has already warned with
        // the corruption named): mapping it to absent here lets the recovery
        // rebuild engage, and the post-sign save overwrites the undecodable
        // blob — otherwise the advertised recovery path dead-ends on this
        // re-load. The rebuild is SEEDED from the surviving anchor
        // (`recoveryBaseline`): `save()` advances the anchor by union, so a
        // bare rebuild would regress against it forever after. A REGRESSED
        // baseline is NOT loss — it is present-but-backwards, an identity
        // event that propagates and refuses; keychain hard errors still
        // throw too.
        let stored = records.baseline
        let anchor = records.anchor
        // The restore-reconciliation gate: prior records (a decoded blob,
        // a corrupt blob, or a surviving anchor — each is evidence this
        // phone signed before) beside an ABSENT witness mean the records
        // may have been rolled back by a same-device restore — the one
        // case the decision-16 anchor cannot see, because both its items
        // move together. The composer's `installed_epoch` is untrusted
        // (Principle 17), so in exactly this state the floor requires a
        // human-confirmed value. Bare total loss is handled separately
        // below: both signer-owned counters must be reconstructed before
        // the save can re-arm the witness.
        if records.record != .absent || anchor != nil, !records.witnessPresent,
            confirmedInstalledEpoch == nil || confirmedInstalledGrantSeq == nil
        {
            throw CeremonyError.restoreUnreconciled
        }
        if stored == nil && !request.existing.isEmpty {
            throw CeremonyError.existingMembersWithoutBaseline
        }
        if stored == nil, anchor == nil, confirmedLastSignedEpoch == nil {
            throw CeremonyError.baselineMissing
        }
        // With neither blob nor anchor, the operator's trusted records are
        // the ONLY remaining copy of BOTH signer-owned counters. Restoring
        // only the epoch and then saving would re-arm the witness while
        // silently resetting the grant counter to zero, permanently
        // stranding this root behind any set the fleet already installed.
        if stored == nil, anchor == nil, confirmedLastSignedGrantSeq == nil {
            throw CeremonyError.grantSeqConfirmationMissing
        }
        guard
            let baseline = stored
                ?? Self.recoveryBaseline(
                    anchor: anchor,
                    confirmedLastSignedEpoch: confirmedLastSignedEpoch,
                    confirmedLastSignedGrantSeq: confirmedLastSignedGrantSeq)
        else {
            throw CeremonyError.baselineMissing
        }

        let digest = request.canonicalDigest
        if let signedAs = baseline.signedRequestDigests[digest] {
            throw CeremonyError.alreadySigned(epoch: signedAs)
        }
        let epoch = baseline.lastSignedEpoch + 1
        // The key history this signing adds to, before the first signature. A
        // rebuilt record has no member list, so what this signing takes from
        // the mesh is not recorded either.
        var keys = stored == nil && epoch > 1 ? .starting(after: epoch) : baseline.keys
        // The anti-rollback floor (ADR 0030 d5/d11): this phone's records
        // must be AHEAD of the fleet's installed epoch. Refuse, never
        // skip ahead — a silently bumped epoch would still sign from
        // stale members and a stale tombstone set. MAX, never replace:
        // the composer's claim keeps refusing upward (its safe
        // direction), and the human's reconciliation value restores the
        // downward guarantee in the witness-absent state — a lower human
        // number can never silence a higher composer claim, nor the
        // reverse.
        let effectiveInstalled = max(
            request.installedEpoch, confirmedInstalledEpoch ?? 0)
        guard epoch > effectiveInstalled else {
            throw CeremonyError.epochBehindFleet(
                signing: epoch, installed: effectiveInstalled)
        }

        // Files of this epoch in the export list were signed by the root whose
        // key lies beside them. By this root, or by one that cannot be told:
        // the epoch is not signed a second time. Such files of a later epoch
        // bar it too: the records are older than the files then as well.
        // Another root's files (an earlier phone's, from a backup) are set
        // aside when the new ones take their place.
        let issuer = signer.publicKeyX963
        if let held = barringEpoch(epoch, root: issuer, listed: try files.signers()) {
            throw stored == nil && anchor == nil
                ? CeremonyError.enteredEpochTooLow(epoch: held)
                : CeremonyError.recordOlderThanFiles(epoch: held)
        }

        // The grant plane's twin floor (ADR 0029 — the anti-brick
        // control): this phone signs exactly `lastSignedSeq + 1` from its
        // OWN baseline; a `replace` op's `installed_seq` (untrusted, safe
        // only upward) and the human's reconciliation value floor it the
        // same MAX way. Refuse, never skip ahead — a lying composer
        // causes refusals, never adoption; op `none` carries no composer
        // claim, so outside the witness-absent state its floor is
        // vacuously satisfied.
        let grantSeq = (baseline.grants?.lastSignedSeq ?? 0) + 1
        let requestInstalledGrantSeq: UInt64
        switch request.grants {
        case .none: requestInstalledGrantSeq = 0
        case .replace(let replace): requestInstalledGrantSeq = replace.installedSeq
        }
        let effectiveInstalledGrantSeq = max(
            requestInstalledGrantSeq, confirmedInstalledGrantSeq ?? 0)
        guard grantSeq > effectiveInstalledGrantSeq else {
            throw CeremonyError.grantSeqBehindFleet(
                signing: grantSeq, installed: effectiveInstalledGrantSeq)
        }

        // `existing` must name CURRENT baseline members: a tombstoned
        // identity refuses by name (G5's revival, detected), and an
        // unknown one refuses too (no trust-the-composer path).
        let memberUUIDs = Set(baseline.members.map(\.name))
        let tombstoned = Set((baseline.tombstones ?? []).map(\.uuid))
        for member in request.existing {
            if tombstoned.contains(member.uuid) {
                throw CeremonyError.identityTombstoned(member.uuid)
            }
            guard memberUUIDs.contains(member.uuid) else {
                throw CeremonyError.existingNotInBaseline(member.uuid)
            }
            if member.capabilityPubkeyHex == nil,
                baseline.members.first(where: { $0.name == member.uuid })?
                    .capabilityPubkeyHex != nil
            {
                let petname = baseline.petnames?[member.uuid]?
                    .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                throw CeremonyError.capabilityKeyRemoved(
                    petname.isEmpty ? member.uuid : petname)
            }
        }

        // The grant-seat rules: a record binds a seat this ceremony signs
        // as `existing` — a `new` member is structurally unnameable (its
        // uuid does not exist until allocation), a tombstoned seat is the
        // retired-identity refusal one plane over, and a seat this very
        // ceremony removes cannot carry a standing grant out the door.
        // Then the revoke-everything acknowledgment: `records: []`
        // against a non-empty baseline is fleet-wide revocation by
        // omission — legal, and loud by construction.
        if case .replace(let replace) = request.grants {
            let existingUUIDs = Set(request.existing.map(\.uuid))
            for record in replace.records {
                if tombstoned.contains(record.seatDeviceUUID) {
                    throw CeremonyError.grantSeatTombstoned(
                        grantID: record.grantID, uuid: record.seatDeviceUUID)
                }
                guard existingUUIDs.contains(record.seatDeviceUUID) else {
                    if memberUUIDs.contains(record.seatDeviceUUID) {
                        throw CeremonyError.grantSeatLeavingFleet(
                            grantID: record.grantID, uuid: record.seatDeviceUUID)
                    }
                    throw CeremonyError.grantSeatNotInCeremony(
                        grantID: record.grantID, uuid: record.seatDeviceUUID)
                }
            }
            let priorRecords = baseline.grants?.records ?? []
            let inventoryUnknown = baseline.grants?.rebuiltFromAnchorAtSeq != nil
            if replace.records.isEmpty, !revokeAllAcknowledged {
                if !priorRecords.isEmpty {
                    throw CeremonyError.revokeAllUnacknowledged(revoking: priorRecords.count)
                }
                if inventoryUnknown {
                    throw CeremonyError.revokeAllUnacknowledgedUnknownInventory
                }
            }
        }

        // An earlier signing's files are settled before a new one makes its own.
        try files.settle(records)

        // Allocate (or validate the UI's import-time allocation of) every
        // new member's identity. The backstop excludes baseline members,
        // tombstones, the request's existing uuids, and this ceremony's
        // earlier allocations.
        var taken = memberUUIDs.union(tombstoned)
            .union(request.existing.map(\.uuid))
        var allocated: [String] = []
        if let supplied = allocatedNewUUIDs {
            guard supplied.count == request.new.count else {
                throw CeremonyError.allocationMismatch(
                    expected: request.new.count, got: supplied.count)
            }
            for uuid in supplied {
                guard DeviceIdentity.isCanonicalDeviceUUID(uuid) else {
                    throw CeremonyError.allocatedNotCanonical(uuid)
                }
                guard !taken.contains(uuid) else {
                    throw DeviceIdentity.AllocationError.collision(uuid)
                }
                taken.insert(uuid)
                allocated.append(uuid)
            }
        } else {
            for _ in request.new {
                let uuid = try DeviceIdentity.allocateDeviceUUID(excluding: taken)
                taken.insert(uuid)
                allocated.append(uuid)
            }
        }

        // The operator's edited petnames (or the request's proposals),
        // re-bounded HERE — the accept-time authoritative check of the
        // same rule the composer pre-validated.
        let petnames: [String?] =
            newMemberPetnames ?? request.new.map(\.proposedPetname)
        guard petnames.count == request.new.count else {
            throw CeremonyError.allocationMismatch(
                expected: request.new.count, got: petnames.count)
        }
        for case let petname? in petnames {
            if let reason = DeviceIdentity.petnameError(petname) {
                throw CeremonyRequestError.badPetname(petname, reason)
            }
        }

        // The mesh-root provision defaults, custody-corrected (M1.5):
        // user "operator", role "member", chain_depth 1, not_before 0,
        // a fresh validity window per re-mint; a cert carries the member's
        // capability key in the tag-9 slot, or an empty slot for a member
        // that holds none. The request's decode checks a present key's form
        // (32 bytes of hex) and refuses one equal to any member's endpoint
        // or repeated across members. It does not run the shim's own
        // checks, which can still refuse a key here; the sign then fails
        // with the shim's error.
        let notAfter = UInt64(now.timeIntervalSince1970) + validitySeconds
        var encodedCerts: [Data] = []
        var signedMembers: [CeremonyRequest.Member] = []
        func mint(deviceUUID: String, endpointID: Data, capability: Data?) throws {
            let signingBytes = try MeshCertFFI.certSigningBytesSE(
                endpointID: endpointID,
                deviceUUID: deviceUUID,
                userID: "operator",
                role: "member",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: notAfter,
                capabilityPubkey: capability ?? Data(),
                issuerPublicKeyX963: issuer)
            let cert = try MeshCertFFI.assembleCertFromSigningBytes(
                signingBytes: signingBytes,
                signatureRS64: try signer.sign(signingBytes))
            encodedCerts.append(cert)
            signedMembers.append(
                CeremonyRequest.Member(
                    name: deviceUUID,
                    endpointIDHex: endpointID.hexString,
                    capabilityPubkeyHex: capability?.hexString))
        }
        for member in request.existing {
            try mint(
                deviceUUID: member.uuid,
                endpointID: try member.endpointID(),
                capability: try member.capabilityPubkey())
        }
        for (index, member) in request.new.enumerated() {
            try mint(
                deviceUUID: allocated[index],
                endpointID: try member.endpointID(),
                capability: try member.capabilityPubkey())
        }

        // The v4 request's relay ceiling rides the snapshot (byzantion/5.2)
        // — the decode already pre-validated every entry; an empty set is
        // the signed LAN-only posture.
        let snapshotSigningBytes = try MeshCertFFI.snapshotSigningBytes(
            epoch: epoch,
            encodedCerts: encodedCerts,
            relays: request.relays.map {
                FFIRelay(name: $0.name, url: $0.url, region: $0.region ?? "")
            },
            authorityPublicKeyX963: issuer)
        let snapshot = try MeshCertFFI.assembleSnapshotFromSigningBytes(
            signingBytes: snapshotSigningBytes,
            signatureRS64: try signer.sign(snapshotSigningBytes))

        // The grant set (Chunk E), in the SAME contiguous signing batch:
        // records sorted by grant id (UTF-8 byte order — the crate's
        // canonical order discipline), each marshaled field-by-field into
        // the gate-covered crate (which validates, canonicalizes, and
        // labels — the binding bytes first exist INSIDE the returned
        // signing bytes), then the set over the encoded records at the
        // engine's seq with this phone's clock. Op `none` signs nothing
        // here and `lastSignedSeq` does not move.
        var grantSet: Data?
        var grantSetSeq: UInt64?
        var grantSetIssuedAt: UInt64?
        if case .replace(let replace) = request.grants {
            let sortedRecords = replace.records.sorted {
                Array($0.grantID.utf8).lexicographicallyPrecedes(Array($1.grantID.utf8))
            }
            var encodedRecords: [Data] = []
            for record in sortedRecords {
                let signingBytes = try grantRecordSigningBytes(record)
                encodedRecords.append(
                    try MeshCertFFI.assembleGrantRecord(
                        grantClass: record.grantClass.wireDiscriminant,
                        signingBytes: signingBytes,
                        signatureRS64: try signer.sign(signingBytes)))
            }
            let issuedAt = UInt64(now.timeIntervalSince1970)
            let setSigningBytes = try MeshCertFFI.grantSetSigningBytes(
                seq: grantSeq,
                issuedAtUnix: issuedAt,
                refreshIntervalSecs: replace.refreshIntervalSecs,
                encodedRecords: encodedRecords,
                rootPublicKeyX963: issuer)
            grantSet = try MeshCertFFI.assembleGrantSet(
                signingBytes: setSigningBytes,
                signatureRS64: try signer.sign(setSigningBytes))
            grantSetSeq = grantSeq
            grantSetIssuedAt = issuedAt
        }

        // Advance the record: membership, the petname map (removed
        // members' names move onto their tombstones — a transition-era
        // name-shaped identifier records ITSELF as the last petname, it
        // was the human handle), the tombstone set (monotonic), the
        // replay ledger, the relay ceiling.
        var next = baseline
        next.lastSignedEpoch = epoch
        next.members = signedMembers
        let signedUUIDs = Set(signedMembers.map(\.name))
        var petnameMap = baseline.petnames ?? [:]
        var nextTombstones = baseline.tombstones ?? []
        for removed in baseline.members where !signedUUIDs.contains(removed.name) {
            let last =
                petnameMap.removeValue(forKey: removed.name)
                ?? (DeviceIdentity.isCanonicalDeviceUUID(removed.name)
                    ? nil : removed.name)
            nextTombstones.append(
                Baseline.Tombstone(uuid: removed.name, lastPetname: last))
        }
        keys.record(epoch: epoch, before: baseline.members, after: signedMembers)
        next.keyHistory = keys
        petnameMap = petnameMap.filter { signedUUIDs.contains($0.key) }
        for (index, petname) in petnames.enumerated() {
            if let petname {
                petnameMap[allocated[index]] = petname
            }
        }
        next.petnames = petnameMap
        next.tombstones = nextTombstones
        next.signedRequestDigests[digest] = epoch
        next.relays = request.relays
        // The grant plane's record advances only on `replace`: the
        // SEMANTIC inventory (sorted by grant id, like the signed set),
        // the seq, the cadence, the issue instant — plus the
        // revoked-by-omission memory (ids that left the standing set,
        // stamped with the revoking seq; a re-entering id leaves it) and
        // the pinned subject identifiers (the NEW-user badge's memory).
        // A signed replace set is authoritative again, so the
        // rebuilt-from-anchor marker clears here.
        if case .replace(let replace) = request.grants, let signedSeq = grantSetSeq {
            let semantic = replace.records.map(GrantBaselineRecord.init).sorted {
                Array($0.grantID.utf8).lexicographicallyPrecedes(Array($1.grantID.utf8))
            }
            let standingIDs = Set(semantic.map(\.grantID))
            var revokedIDs = baseline.grants?.revokedIDs ?? [:]
            for prior in baseline.grants?.records ?? []
            where !standingIDs.contains(prior.grantID) {
                revokedIDs[prior.grantID] = signedSeq
            }
            for id in standingIDs {
                revokedIDs.removeValue(forKey: id)
            }
            next.grants = GrantPlaneBaseline(
                lastSignedSeq: signedSeq,
                records: semantic,
                refreshIntervalSecs: replace.refreshIntervalSecs,
                lastIssuedAtUnix: grantSetIssuedAt,
                rebuiltFromAnchorAtSeq: nil,
                revokedIDs: revokedIDs.isEmpty ? nil : revokedIDs)
            var known = baseline.knownUserIDs ?? [:]
            for record in semantic where known[record.subjectUser] == nil {
                known[record.subjectUser] = String(signedSeq)
            }
            next.knownUserIDs = known.isEmpty ? baseline.knownUserIDs : known
        }
        let artifacts = Artifacts(
            epoch: epoch,
            rootPublicKeyX963: issuer,
            snapshot: snapshot,
            certCount: encodedCerts.count,
            allocatedUUIDs: allocated,
            grantSet: grantSet,
            grantSetSeq: grantSetSeq)
        do {
            try files.write(artifacts.files, epoch: epoch, requestDigest: digest)
            try store.save(next)
        } catch {
            // The record may be saved although the save failed: it decides,
            // as after a stop of the app.
            try? files.settle(try? StoredRecords(in: store))
            throw error
        }
        try files.place(epoch: epoch, requestDigest: digest)
        return artifacts
    }

    /// One record's SIGNING BYTES: the decoded value's fields marshaled
    /// per class through the shim into the crate's builders — marshaling
    /// only; every rule is enforced crate-side, and the phone's decode
    /// pre-validated the same rules so these calls refuse only on a
    /// phone-internal bug.
    private static func grantRecordSigningBytes(
        _ record: CeremonyRequest.GrantRecord
    ) throws -> Data {
        let header = MeshCertFFI.FFIGrantRecordHeader(
            grantID: record.grantID,
            subjectUser: record.subjectUser,
            seatDeviceUUID: record.seatDeviceUUID,
            notBeforeUnix: record.notBeforeUnix,
            expiresAtUnix: record.expiresAtUnix,
            useCount: record.useCount,
            humanInLoop: record.humanInLoop)
        switch record.binding {
        case .sshAdmission(let binding):
            return try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
                header: header,
                dialerDeviceUUIDs: binding.dialerDeviceUUIDs,
                targetServices: binding.targetServices)
        case .sshSigning(let binding):
            return try MeshCertFFI.grantRecordSigningBytesSSHSigning(
                header: header,
                allowSelfRequester: binding.allowSelfRequester,
                requesterDeviceUUIDs: binding.requesterDeviceUUIDs,
                keyFingerprints: binding.keyFingerprints,
                kinds: binding.kinds,
                anyUser: binding.anyUser,
                users: binding.users,
                anyDestination: binding.anyDestination,
                destHostkeyFingerprints: binding.destHostkeyFingerprints,
                allowUnboundDestination: binding.allowUnboundDestination,
                sshsigNamespaces: binding.sshsigNamespaces)
        case .inferenceEgress(let binding):
            return try MeshCertFFI.grantRecordSigningBytesInferenceEgress(
                header: header,
                providerScopes: binding.providerScopes.map {
                    MeshCertFFI.FFIProviderScope(
                        provider: $0.provider,
                        anyEndpointHost: $0.anyEndpointHost,
                        endpointHost: $0.endpointHost,
                        anyModel: $0.anyModel,
                        models: $0.models)
                },
                anyRequestClass: binding.anyRequestClass,
                requestClasses: binding.requestClasses)
        }
    }
}

enum CeremonyError: Error, LocalizedError, Equatable {
    case baselineMissing
    case alreadySigned(epoch: UInt64)
    case existingMembersWithoutBaseline
    case epochBehindFleet(signing: UInt64, installed: UInt64)
    case existingNotInBaseline(String)
    case identityTombstoned(String)
    case capabilityKeyRemoved(String)
    case allocationMismatch(expected: Int, got: Int)
    case allocatedNotCanonical(String)
    case restoreUnreconciled
    case grantSeqConfirmationMissing
    case grantSeqBehindFleet(signing: UInt64, installed: UInt64)
    case grantSeatNotInCeremony(grantID: String, uuid: String)
    case grantSeatTombstoned(grantID: String, uuid: String)
    case grantSeatLeavingFleet(grantID: String, uuid: String)
    case revokeAllUnacknowledged(revoking: Int)
    case revokeAllUnacknowledgedUnknownInventory
    case recordsChangedSinceReview
    case enteredEpochTooLow(epoch: UInt64)
    case recordOlderThanFiles(epoch: UInt64)
    case noStoredRoot

    var errorDescription: String? {
        switch self {
        case .baselineMissing:
            return "This phone has no record of what it last signed. Confirm the "
                + "last-signed epoch manually — the app never guesses."
        case .alreadySigned(let epoch):
            // Epoch 0 is unreachable by a real ceremony (signing starts at
            // 1): it is the recovery rebuild's sentinel for a ledger entry
            // whose epoch the anchor does not record.
            if epoch == 0 {
                return "This exact request was already signed in a prior ceremony — "
                    + "the exact epoch was lost when this phone's records were "
                    + "rebuilt in recovery — and replaying it is refused. Compose a "
                    + "fresh request for a new ceremony."
            }
            return "This exact request was already signed as epoch \(epoch) — replaying "
                + "it is refused. Compose a fresh request for a new ceremony."
        case .existingMembersWithoutBaseline:
            return "The request carries existing members but this phone has no baseline "
                + "to validate them against. There is no trust-the-composer recovery: "
                + "only an identity reset can sign (every member new — new identities, "
                + "every grant re-issued). Do not restore this phone from a backup: the "
                + "root key may not survive that."
        case .epochBehindFleet(let signing, let installed):
            return "Nothing was signed. The mesh's installed epoch was given as "
                + "\(installed), but this phone would sign epoch \(signing) next. The "
                + "number may be wrong, or the request may be meant for another mesh. "
                + "If you entered a number on this screen yourself, check that one first. "
                + "Compare it with the Fleet pane of a machine you trust in this phone's "
                + "mesh. If that shows a lower number, ask for a new request. If it shows "
                + "\(installed) or a higher number, this phone's records are older than the "
                + "mesh: keep the phone as it is and get help first. Do not restore it from a "
                + "backup: the root key may not survive that."
        case .existingNotInBaseline(let uuid):
            return "Existing member \(uuid) is not in this phone's baseline — an "
                + "existing entry must name a CURRENT member. A machine that left the "
                + "fleet re-enrolls as new (a fresh identity), never by re-presenting "
                + "an old one."
        case .identityTombstoned(let uuid):
            return "Identity \(uuid) is RETIRED (tombstoned) — presenting it again is "
                + "exactly the identity-reuse this design exists to refuse. A returning "
                + "machine enrolls as new."
        case .capabilityKeyRemoved(let member):
            return "Refused: this request would remove \(member)'s capability key. "
                + "This phone's record has a key for it, and the request has none."
        case .allocationMismatch(let expected, let got):
            return "Internal mismatch: \(expected) new member(s) but \(got) "
                + "allocation(s)/petname(s) supplied."
        case .allocatedNotCanonical(let uuid):
            return "An allocated identity (\(uuid)) is not canonical — allocator bug; "
                + "refusing."
        case .restoreUnreconciled:
            // The restore badge's twin, shortened (T3, W2); the badge's
            // Details sheet keeps the full explanation.
            return "Signing refused: this phone was likely restored from a backup (or "
                + "its passcode was removed), so its records may be stale. Enter the "
                + "fleet's installed epoch and grant-set sequence, read from a seat "
                + "you trust (its Fleet and Grants panes). The app never guesses."
        case .grantSeqConfirmationMissing:
            return "This phone has no record of the last grant-set sequence it signed. "
                + "Read that sequence from independent records (0 only if no set has ever "
                + "been signed) and enter it with the last-signed epoch — the app never "
                + "guesses or resets a signer-owned counter."
        case .grantSeqBehindFleet(let signing, let installed):
            return "Nothing was signed. The mesh's installed grant-set sequence was given "
                + "as \(installed), but this phone would sign grant set \(signing) next. "
                + "The number may be wrong, or the request may be meant for another mesh. "
                + "If you entered a number on this screen yourself, check that one first. "
                + "Compare it with the Grants pane of a machine you trust in this phone's "
                + "mesh. If that shows a lower number, ask for a new request. If it shows "
                + "\(installed) or a higher number, this phone's records are older than the "
                + "mesh: keep the phone as it is and get help first. Do not restore it from a "
                + "backup: the root key may not survive that."
        case .grantSeatNotInCeremony(let grantID, let uuid):
            return "Grant \(grantID) names seat \(uuid), which is not part of this "
                + "ceremony's membership — a grant can only bind a seat this "
                + "ceremony signs as an existing member."
        case .grantSeatTombstoned(let grantID, let uuid):
            return "Grant \(grantID) names seat \(uuid), which is RETIRED "
                + "(tombstoned) — a retired identity cannot hold a grant. A "
                + "returning machine enrolls as new and gets its grants under its "
                + "fresh identity."
        case .grantSeatLeavingFleet(let grantID, let uuid):
            return "Grant \(grantID) names seat \(uuid), which this ceremony "
                + "REMOVES from the fleet — a grant cannot bind a seat that is "
                + "leaving. Drop the grant, or keep the seat."
        case .revokeAllUnacknowledged(let revoking):
            return "This request revokes EVERY standing grant (\(revoking) "
                + "currently authorized) — an empty record list is fleet-wide "
                + "revocation by omission. Confirm the revoke-everything "
                + "acknowledgment to proceed; nothing was signed."
        case .revokeAllUnacknowledgedUnknownInventory:
            return "This request revokes EVERY standing grant, but this phone's rebuilt "
                + "record cannot show how many are currently authorized — an empty "
                + "record list is still fleet-wide revocation by omission. Confirm the "
                + "revoke-everything acknowledgment to proceed; nothing was signed."
        case .recordsChangedSinceReview:
            return "Nothing was signed. This phone's records have changed since you opened "
                + "this request, for example by a signing in another window. Import or "
                + "prepare the request again, and review it as it is now."
        case .enteredEpochTooLow(let epoch):
            return "Nothing was signed. This phone already holds signed files for epoch "
                + "\(epoch), so the last-signed epoch you entered is too low. Enter the "
                + "last epoch that this root signed: \(epoch) or higher."
        case .recordOlderThanFiles(let epoch):
            return "Nothing was signed. This phone already holds signed files for epoch "
                + "\(epoch), but its record of what it signed is older than that. The app "
                + "cannot put this right. Keep the phone as it is and get help first. Do "
                + "not restore it from a backup: the root key may not survive that."
        case .noStoredRoot:
            return "Nothing was signed, and no root was made: this phone's root key was "
                + "not found. Close the app and open it again. If it then offers to create a "
                + "root, do not: the mesh does not know a new root. Keep the phone as it is "
                + "and get help first."
        }
    }
}
