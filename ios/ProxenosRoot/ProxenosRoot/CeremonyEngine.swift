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
    static let defaultValiditySeconds: UInt64 = 30 * 24 * 3600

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
                }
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
    /// all-`new` identity-reset shape. `nil` when there is no anchor and
    /// no confirmation either.
    static func recoveryBaseline(
        anchor: BaselineAnchor?, confirmedLastSignedEpoch: UInt64?
    ) -> Baseline? {
        guard anchor != nil || confirmedLastSignedEpoch != nil else { return nil }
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
    /// The guard order is load-bearing: the restore-reconciliation gate
    /// (prior records + an absent witness + no human floor → refuse
    /// before consulting records that may be rolled back) → replay ledger
    /// → the epoch floor (refuse when `lastSignedEpoch + 1 <=
    /// max(installed_epoch, confirmedInstalledEpoch)` — a restored or
    /// rolled-back baseline must SURFACE, never be papered over by a
    /// quietly bumped epoch; the MAX matters both ways: the composer's
    /// claim keeps refusing upward, and in the witness-absent state the
    /// human's number restores the downward guarantee the
    /// composer-controlled integer cannot provide) → existing-membership
    /// + tombstone checks → UUID allocation (this phone's,
    /// `SecRandomCopyBytes`; a collision with baseline ∪ tombstones
    /// refuses — the allocator-bug backstop) → mint/sign → persist the
    /// advanced baseline (petname map + tombstones included; the save
    /// re-arms the witness) → only then return. A failed persist drops
    /// the artifacts (a signed snapshot never leaves the device
    /// unrecorded); a cancelled presence evaluation fails before the
    /// baseline moves.
    ///
    /// `confirmedInstalledEpoch` is the reconciliation value — human-typed
    /// from a trusted seat's Fleet pane, transient, never persisted and
    /// never part of the replay digest (it is not part of the ceremony
    /// bytes). It is REQUIRED exactly when records exist but the restore
    /// witness is absent.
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
        confirmedLastSignedEpoch: UInt64? = nil,
        confirmedInstalledEpoch: UInt64? = nil,
        allocatedNewUUIDs: [String]? = nil,
        newMemberPetnames: [String?]? = nil,
        now: Date = Date(),
        validitySeconds: UInt64 = defaultValiditySeconds
    ) throws -> Artifacts {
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
        let stored: Baseline?
        var blobPresent = false
        do {
            stored = try store.load()
            blobPresent = stored != nil
        } catch BaselineStoreError.corrupt {
            stored = nil
            blobPresent = true
        }
        let anchor = store.recoveryAnchor()
        // The restore-reconciliation gate: prior records (a decoded blob,
        // a corrupt blob, or a surviving anchor — each is evidence this
        // phone signed before) beside an ABSENT witness mean the records
        // may have been rolled back by a same-device restore — the one
        // case the decision-16 anchor cannot see, because both its items
        // move together. The composer's `installed_epoch` is untrusted
        // (Principle 17), so in exactly this state the floor requires a
        // human-confirmed value; a phone with no records at all has
        // nothing to roll back and skips the gate (fresh + total-loss
        // paths unchanged).
        if (blobPresent || anchor != nil), !store.restoreWitnessPresent(),
            confirmedInstalledEpoch == nil
        {
            throw CeremonyError.restoreUnreconciled
        }
        if stored == nil && !request.existing.isEmpty {
            throw CeremonyError.existingMembersWithoutBaseline
        }
        guard
            let baseline = stored
                ?? Self.recoveryBaseline(
                    anchor: anchor,
                    confirmedLastSignedEpoch: confirmedLastSignedEpoch)
        else {
            throw CeremonyError.baselineMissing
        }

        let digest = request.canonicalDigest
        if let signedAs = baseline.signedRequestDigests[digest] {
            throw CeremonyError.alreadySigned(epoch: signedAs)
        }
        let epoch = baseline.lastSignedEpoch + 1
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
        }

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
        // a fresh validity window per re-mint; every cert carries the
        // member's capability key in the tag-9 slot. The v4 decode already
        // validated every key, so the shim's guards are unreachable from
        // an imported request.
        let issuer = signer.publicKeyX963
        let notAfter = UInt64(now.timeIntervalSince1970) + validitySeconds
        var encodedCerts: [Data] = []
        var signedMembers: [CeremonyRequest.Member] = []
        func mint(deviceUUID: String, endpointID: Data, capability: Data) throws {
            let signingBytes = try MeshCertFFI.certSigningBytesSE(
                endpointID: endpointID,
                deviceUUID: deviceUUID,
                userID: "operator",
                role: "member",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: notAfter,
                capabilityPubkey: capability,
                issuerPublicKeyX963: issuer)
            let cert = try MeshCertFFI.assembleCertFromSigningBytes(
                signingBytes: signingBytes,
                signatureRS64: try signer.sign(signingBytes))
            encodedCerts.append(cert)
            signedMembers.append(
                CeremonyRequest.Member(
                    name: deviceUUID,
                    endpointIDHex: endpointID.hexString,
                    capabilityPubkeyHex: capability.hexString))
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
        try store.save(next)

        return Artifacts(
            epoch: epoch,
            rootPublicKeyX963: issuer,
            snapshot: snapshot,
            certCount: encodedCerts.count,
            allocatedUUIDs: allocated)
    }
}

enum CeremonyError: Error, LocalizedError, Equatable {
    case baselineMissing
    case alreadySigned(epoch: UInt64)
    case existingMembersWithoutBaseline
    case epochBehindFleet(signing: UInt64, installed: UInt64)
    case existingNotInBaseline(String)
    case identityTombstoned(String)
    case allocationMismatch(expected: Int, got: Int)
    case allocatedNotCanonical(String)
    case restoreUnreconciled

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
                + "restore this phone's records, or run an identity reset (every member "
                + "new — new identities, every grant re-issued)."
        case .epochBehindFleet(let signing, let installed):
            return "This phone would sign epoch \(signing) but the fleet already runs "
                + "installed epoch \(installed) — this phone's records are BEHIND the "
                + "fleet. That means a restored or rolled-back baseline, and signing is "
                + "refused rather than skipped ahead (a stale record also means stale "
                + "tombstones). Resolve the records: restore a backup taken at the "
                + "current epoch, or run an identity reset."
        case .existingNotInBaseline(let uuid):
            return "Existing member \(uuid) is not in this phone's baseline — an "
                + "existing entry must name a CURRENT member. A machine that left the "
                + "fleet re-enrolls as new (a fresh identity), never by re-presenting "
                + "an old one."
        case .identityTombstoned(let uuid):
            return "Identity \(uuid) is RETIRED (tombstoned) — presenting it again is "
                + "exactly the identity-reuse this design exists to refuse. A returning "
                + "machine enrolls as new."
        case .allocationMismatch(let expected, let got):
            return "Internal mismatch: \(expected) new member(s) but \(got) "
                + "allocation(s)/petname(s) supplied."
        case .allocatedNotCanonical(let uuid):
            return "An allocated identity (\(uuid)) is not canonical — allocator bug; "
                + "refusing."
        case .restoreUnreconciled:
            return "This phone's ceremony records exist but their restore witness is "
                + "missing — this phone was likely RESTORED from a backup (or its "
                + "passcode was removed), so the records may be stale: a stale "
                + "baseline also means stale tombstones. Read the fleet's currently-"
                + "installed epoch from the Fleet pane of a seat you trust and enter "
                + "it to continue — the app never guesses."
        }
    }
}
