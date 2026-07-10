// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import Foundation

/// The epoch>1 ceremony core (byzantion/2.3) — the signer owns epoch
/// monotonicity: sign at exactly `last_signed + 1` against the phone's OWN
/// baseline, re-minting ALL certs per ceremony (one presence evaluation per
/// batch via the caller's shared LAContext; refreshes validity windows;
/// keeps omission semantics clean). UI-independent, so the simulator suite
/// drives it on a software signer.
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
    }

    /// Sign one ceremony. The stored baseline ALWAYS wins:
    /// `confirmedLastSignedEpoch` (the loss path's manual confirmation) is
    /// honored only when the phone has no baseline at all — it can never
    /// override or roll back live records.
    ///
    /// The guard order is load-bearing: replay ledger → epoch computation →
    /// mint/sign → persist the advanced baseline → only then return. A
    /// failed persist drops the artifacts (a signed snapshot never leaves
    /// the device unrecorded); a cancelled presence evaluation fails before
    /// the baseline moves, so a declined Face ID burns nothing.
    static func sign(
        request: CeremonyRequest,
        signer: RootSigner,
        store: BaselineStore,
        confirmedLastSignedEpoch: UInt64? = nil,
        now: Date = Date(),
        validitySeconds: UInt64 = defaultValiditySeconds
    ) throws -> Artifacts {
        // A corrupt baseline IS baseline loss (the UI has already warned with
        // the corruption named): mapping it to absent here lets the
        // confirmed-epoch fallback engage, and the post-sign save overwrites
        // the undecodable blob — otherwise the advertised recovery path
        // dead-ends on this re-load. Keychain hard errors still throw.
        let stored: Baseline?
        do {
            stored = try store.load()
        } catch BaselineStoreError.corrupt {
            stored = nil
        }
        guard
            let baseline = stored
                ?? confirmedLastSignedEpoch.map({
                    Baseline(lastSignedEpoch: $0, members: [], signedRequestDigests: [:])
                })
        else {
            throw CeremonyError.baselineMissing
        }

        let digest = request.canonicalDigest
        if let signedAs = baseline.signedRequestDigests[digest] {
            throw CeremonyError.alreadySigned(epoch: signedAs)
        }
        let epoch = baseline.lastSignedEpoch + 1

        // The mesh-root provision defaults, custody-corrected (M1.5):
        // user "operator", role "member", chain_depth 1, not_before 0,
        // a fresh validity window per re-mint. Since byzantion/3.3 every
        // cert carries the member's capability key in the tag-9 slot — the
        // v2 decode already validated it, so the shim's UnifiedKeySlots
        // guard is unreachable from an imported request.
        let issuer = signer.publicKeyX963
        let notAfter = UInt64(now.timeIntervalSince1970) + validitySeconds
        var encodedCerts: [Data] = []
        for member in request.members {
            let signingBytes = try MeshCertFFI.certSigningBytesSE(
                endpointID: try member.endpointID(),
                deviceUUID: member.name,
                userID: "operator",
                role: "member",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: notAfter,
                capabilityPubkey: try member.capabilityPubkey(),
                issuerPublicKeyX963: issuer)
            let cert = try MeshCertFFI.assembleCertFromSigningBytes(
                signingBytes: signingBytes,
                signatureRS64: try signer.sign(signingBytes))
            encodedCerts.append(cert)
        }

        // The v3 request's relay ceiling rides the snapshot (byzantion/5.2)
        // — the v3 decode already pre-validated every entry, so the shim's
        // relay refusal is unreachable from an imported request; an empty
        // set is the signed LAN-only posture.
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

        var next = baseline
        next.lastSignedEpoch = epoch
        next.members = request.members
        next.signedRequestDigests[digest] = epoch
        next.relays = request.relays
        try store.save(next)

        return Artifacts(
            epoch: epoch,
            rootPublicKeyX963: issuer,
            snapshot: snapshot,
            certCount: encodedCerts.count)
    }
}

enum CeremonyError: Error, LocalizedError, Equatable {
    case baselineMissing
    case alreadySigned(epoch: UInt64)

    var errorDescription: String? {
        switch self {
        case .baselineMissing:
            return "This phone has no record of what it last signed. Confirm the "
                + "last-signed epoch manually — the app never guesses."
        case .alreadySigned(let epoch):
            return "This exact request was already signed as epoch \(epoch) — replaying "
                + "it is refused. Compose a fresh request for a new ceremony."
        }
    }
}
