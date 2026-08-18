// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The Swift face of the grant FFI surface (gortyn/1.1 Chunk E) — wrapper
// marshaling and error mapping, hermetic on the simulator's software
// signer. Byte-level conformance against the committed A3 vectors is the
// env-gated vector suite's job (M6); these arms prove the wrappers drive
// the shim's builders/assemblers correctly and surface its refusals typed.

import Foundation
import Testing

@testable import ProxenosRoot

struct GrantFFITests {
    static let seat = "00000000-0000-4000-8000-000000005ea7"
    static let user = "123e4567-e89b-12d3-a456-426614174000"
    static let keyFP = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    static let now: UInt64 = 1_800_000_000

    private func makeHeader(
        id: String, useCount: UInt32?, expiresAt: UInt64
    ) -> MeshCertFFI.FFIGrantRecordHeader {
        MeshCertFFI.FFIGrantRecordHeader(
            grantID: id,
            subjectUser: Self.user,
            seatDeviceUUID: Self.seat,
            notBeforeUnix: Self.now,
            expiresAtUnix: expiresAt,
            useCount: useCount,
            humanInLoop: false)
    }

    /// The exact path the engine will drive per class: build → sign (the
    /// software stand-in for the SE) → assemble → set-build → sign →
    /// set-assemble. The label prefixes pin that the Rust core labeled the
    /// bytes; the encoded artifacts are non-empty and distinct.
    @Test func roundTripThroughTheShim() throws {
        let signer = SoftwareSigner()

        let admissionBytes = try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
            header: makeHeader(id: "adm-mac", useCount: nil, expiresAt: Self.now + 3_600),
            dialerDeviceUUIDs: [Self.seat],
            targetServices: ["ssh"])
        #expect(admissionBytes.starts(with: Data("proxenos-grant-ssh-admission-v1\u{0}".utf8)))

        let signingBytes = try MeshCertFFI.grantRecordSigningBytesSSHSigning(
            header: makeHeader(id: "sign-mac", useCount: 500, expiresAt: Self.now + 3_600),
            allowSelfRequester: true,
            requesterDeviceUUIDs: [],
            keyFingerprints: [Self.keyFP],
            kinds: ["userauth"],
            anyUser: true,
            users: [],
            anyDestination: true,
            destHostkeyFingerprints: [],
            allowUnboundDestination: false,
            sshsigNamespaces: [])
        #expect(signingBytes.starts(with: Data("proxenos-grant-ssh-signing-v1\u{0}".utf8)))

        let egressBytes = try MeshCertFFI.grantRecordSigningBytesInferenceEgress(
            header: makeHeader(id: "egr-mac", useCount: 500, expiresAt: Self.now + 3_600),
            providerScopes: [
                MeshCertFFI.FFIProviderScope(
                    provider: "openai_compatible",
                    anyEndpointHost: false,
                    endpointHost: "api.groq.com",
                    anyModel: false,
                    models: ["m1", "m2"]),
                MeshCertFFI.FFIProviderScope(
                    provider: "anthropic",
                    anyEndpointHost: true,
                    endpointHost: "",
                    anyModel: true,
                    models: []),
            ],
            anyRequestClass: false,
            requestClasses: ["small"])
        #expect(egressBytes.starts(with: Data("proxenos-grant-inference-egress-v1\u{0}".utf8)))

        var records: [Data] = []
        for (grantClass, bytes) in [
            (UInt32(1), admissionBytes), (2, signingBytes), (3, egressBytes),
        ] {
            let record = try MeshCertFFI.assembleGrantRecord(
                grantClass: grantClass,
                signingBytes: bytes,
                signatureRS64: try signer.sign(bytes))
            #expect(!record.isEmpty)
            records.append(record)
        }

        let setBytes = try MeshCertFFI.grantSetSigningBytes(
            seq: 1,
            issuedAtUnix: Self.now,
            refreshIntervalSecs: 604_800,
            encodedRecords: records,
            rootPublicKeyX963: signer.publicKeyX963)
        #expect(setBytes.starts(with: Data("proxenos-grant-set-v1\u{0}".utf8)))
        let set = try MeshCertFFI.assembleGrantSet(
            signingBytes: setBytes, signatureRS64: try signer.sign(setBytes))
        #expect(!set.isEmpty)
    }

    /// The shim's refusals surface as their TYPED cases — the crate
    /// re-enforcing what the v5 decode should have refused first.
    @Test func refusalsSurfaceTyped() throws {
        let signer = SoftwareSigner()

        #expect(throws: MeshCertFFIError.zeroUseCount) {
            _ = try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
                header: makeHeader(id: "adm", useCount: 0, expiresAt: Self.now + 3_600),
                dialerDeviceUUIDs: [Self.seat],
                targetServices: ["ssh"])
        }
        #expect(throws: MeshCertFFIError.malformedGrant) {
            _ = try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
                header: makeHeader(id: "Bad_ID", useCount: nil, expiresAt: Self.now + 3_600),
                dialerDeviceUUIDs: [Self.seat],
                targetServices: ["ssh"])
        }
        #expect(throws: MeshCertFFIError.validityWindowExceedsMax) {
            _ = try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
                header: makeHeader(
                    id: "adm", useCount: nil,
                    expiresAt: Self.now + 366 * 24 * 3_600),
                dialerDeviceUUIDs: [Self.seat],
                targetServices: ["ssh"])
        }
        #expect(throws: MeshCertFFIError.invalidBinding) {
            _ = try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
                header: makeHeader(id: "adm", useCount: nil, expiresAt: Self.now + 3_600),
                dialerDeviceUUIDs: [],
                targetServices: ["ssh"])
        }
        #expect(throws: MeshCertFFIError.invalidBinding) {
            _ = try MeshCertFFI.grantRecordSigningBytesSSHSigning(
                header: makeHeader(id: "sign", useCount: nil, expiresAt: Self.now + 3_600),
                allowSelfRequester: true,
                requesterDeviceUUIDs: [],
                keyFingerprints: ["SHA256:short"],
                kinds: ["userauth"],
                anyUser: true,
                users: [],
                anyDestination: true,
                destHostkeyFingerprints: [],
                allowUnboundDestination: false,
                sshsigNamespaces: [])
        }

        // A valid record for the set-level arms.
        let bytes = try MeshCertFFI.grantRecordSigningBytesSSHAdmission(
            header: makeHeader(id: "adm-ok", useCount: nil, expiresAt: Self.now + 3_600),
            dialerDeviceUUIDs: [Self.seat],
            targetServices: ["ssh"])
        let record = try MeshCertFFI.assembleGrantRecord(
            grantClass: 1, signingBytes: bytes, signatureRS64: try signer.sign(bytes))

        #expect(throws: MeshCertFFIError.unsupportedGrantProfile) {
            _ = try MeshCertFFI.assembleGrantRecord(
                grantClass: 99, signingBytes: bytes, signatureRS64: try signer.sign(bytes))
        }
        #expect(throws: MeshCertFFIError.signingBytesLabel) {
            _ = try MeshCertFFI.assembleGrantRecord(
                grantClass: 2, signingBytes: bytes, signatureRS64: try signer.sign(bytes))
        }
        #expect(throws: MeshCertFFIError.malformedGrant) {
            _ = try MeshCertFFI.grantSetSigningBytes(
                seq: 0, issuedAtUnix: Self.now, refreshIntervalSecs: nil,
                encodedRecords: [record], rootPublicKeyX963: signer.publicKeyX963)
        }
        #expect(throws: MeshCertFFIError.zeroRefreshInterval) {
            _ = try MeshCertFFI.grantSetSigningBytes(
                seq: 1, issuedAtUnix: Self.now, refreshIntervalSecs: 0,
                encodedRecords: [record], rootPublicKeyX963: signer.publicKeyX963)
        }
        #expect(throws: MeshCertFFIError.duplicateGrantID) {
            _ = try MeshCertFFI.grantSetSigningBytes(
                seq: 1, issuedAtUnix: Self.now, refreshIntervalSecs: nil,
                encodedRecords: [record, record], rootPublicKeyX963: signer.publicKeyX963)
        }
        #expect(throws: MeshCertFFIError.badGrantRecordBytes) {
            _ = try MeshCertFFI.grantSetSigningBytes(
                seq: 1, issuedAtUnix: Self.now, refreshIntervalSecs: nil,
                encodedRecords: [Data([0xFF, 0xFF, 0xFF, 0xFF])],
                rootPublicKeyX963: signer.publicKeyX963)
        }
        #expect(throws: MeshCertFFIError.badRootKey) {
            _ = try MeshCertFFI.grantSetSigningBytes(
                seq: 1, issuedAtUnix: Self.now, refreshIntervalSecs: nil,
                encodedRecords: [record], rootPublicKeyX963: Data("not-a-key".utf8))
        }
        #expect(throws: MeshCertFFIError.signingBytesLabel) {
            _ = try MeshCertFFI.assembleGrantSet(
                signingBytes: bytes, signatureRS64: try signer.sign(bytes))
        }
    }
}
