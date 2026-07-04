// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

import Foundation

/// The `mesh-root provision` mirror, custody-corrected: one cert per member
/// (`device_uuid` = name, `user_id` = "operator", `role` = "member",
/// `chain_depth` = 1, `not_before` = 0, validity 30 days — the mesh-root
/// defaults) plus the epoch-1 snapshot. UI-independent, so the simulator
/// test suite drives it on a software signer.
enum ProvisionFlow {
    static let defaultValiditySeconds: UInt64 = 30 * 24 * 3600

    struct Artifacts {
        /// `root-pub.sec1` — the 65-byte uncompressed SEC1 public key.
        let rootPublicKeyX963: Data
        /// `snapshot-1.bin` — the encoded epoch-1 SignedSnapshot.
        let snapshot1: Data
        let certCount: Int
    }

    static func provision(
        request: ProvisionRequest,
        signer: RootSigner,
        now: Date = Date(),
        validitySeconds: UInt64 = defaultValiditySeconds
    ) throws -> Artifacts {
        let issuer = signer.publicKeyX963
        let notAfter = UInt64(now.timeIntervalSince1970) + validitySeconds

        var encodedCerts: [Data] = []
        for member in request.members {
            let payload = try MeshCertFFI.certPayloadBytesSE(
                endpointID: try member.endpointID(),
                deviceUUID: member.name,
                userID: "operator",
                role: "member",
                chainDepth: 1,
                notBeforeUnix: 0,
                notAfterUnix: notAfter,
                capabilityPubkey: Data(),
                issuerPublicKeyX963: issuer)
            let cert = try MeshCertFFI.assembleCert(
                payloadBytes: payload,
                signatureRS64: try signer.sign(payload))
            encodedCerts.append(cert)
        }

        let snapshotPayload = try MeshCertFFI.snapshotPayloadBytes(
            epoch: 1,
            encodedCerts: encodedCerts,
            authorityPublicKeyX963: issuer)
        let snapshot = try MeshCertFFI.assembleSnapshot(
            payloadBytes: snapshotPayload,
            signatureRS64: try signer.sign(snapshotPayload))

        return Artifacts(
            rootPublicKeyX963: issuer,
            snapshot1: snapshot,
            certCount: encodedCerts.count)
    }
}
