// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Swift face of the mesh-cert-ffi C shim (ios/mesh-cert-ffi) — Data in,
// Data out, typed errors. Marshaling only, like the shim itself: every
// stamp, guard, and verification lives in the Rust crate. The custody claim
// is the choice of entry point (`_se`), closed structurally at the ABI.
//
// Since byzantion/5.2 the shim speaks the signing-bytes surface (mesh-cert
// format v2, ADR 0019): the builders return the LABELED message to sign,
// the assemblers validate + strip the label, and the snapshot builder
// carries the authorized-relay set.

import Foundation
import ProxenosMeshCertFFI

/// The shim's C status codes, typed.
enum MeshCertFFIError: Error, Equatable {
    case invalidArgument
    case badRootKey
    case unifiedKeySlots
    case badCertBytes
    case shimInternal
    /// A relay entry failed the crate's mint-time validation (the relay set
    /// rule) — byzantion/5.2. The on-phone request decode pre-validates the same
    /// rules, so reaching this from an imported request is a shim/app bug.
    case invalidRelayEntry
    /// `device_uuid` failed the canonical-UUID grammar at the mint site
    /// (format v3, ADR 0030) — unreachable from an imported request (the
    /// v4 decode pre-validates), like `unifiedKeySlots`.
    case nonCanonicalDeviceUUID
    /// `capability_pubkey` is not an Ed25519 point of exactly prime order.
    /// UNLIKE its siblings this one IS reachable from an imported request:
    /// the v4 decode checks only that the slot is 32 bytes, and the
    /// confirmation words render a low- or mixed-order key exactly like a
    /// sound one — so a composer supplying such a slot is caught here and
    /// nowhere else.
    case weakCapabilityKey
    /// Signing bytes handed to an assembler carry the wrong domain label —
    /// byzantion/5.2; unreachable from this app's own flow (the bytes go
    /// straight from builder to signer to assembler).
    case signingBytesLabel

    // --- the grant surface (gortyn/1.1 Chunk E) ---
    // Every case below should be UNREACHABLE from an imported v5 request:
    // the on-phone decode refuses each condition BY NAME before anything
    // reaches this ABI, and the crate re-enforces authoritatively here.

    /// A grant-record buffer did not decode as an encoded GrantRecord.
    case badGrantRecordBytes
    /// The structured binding fields refuse under the production codec —
    /// a malformed/empty required dimension, an over-ceiling set, a bad
    /// fingerprint grammar, an unknown vocabulary value, or an ambiguous
    /// wildcard/set pair.
    case invalidBinding
    /// `use_count` present and zero — a grant that authorizes nothing.
    case zeroUseCount
    /// The validity window is empty, inverted, or over the format maximum.
    case validityWindowExceedsMax
    /// `refresh_interval_secs` present and zero — stale at birth.
    case zeroRefreshInterval
    /// The set seq exceeds the JSON-safe wire ceiling (transport
    /// hardening; the anti-brick control is the engine's baseline + 1).
    case seqOutOfRange
    /// The record payload refuses the format's shape rules (non-canonical
    /// grant_id/UUID, oversized binding, empty window, zero seq).
    case malformedGrant
    /// The class/version pair names nothing this shim may mint/assemble.
    case unsupportedGrantProfile
    /// More records than the format ceiling.
    case tooManyGrantRecords
    /// Two records in one set share a grant_id.
    case duplicateGrantID
    case unknown(Int32)

    init(code: Int32) {
        switch code {
        case PXM_ERR_INVALID_ARGUMENT: self = .invalidArgument
        case PXM_ERR_BAD_ROOT_KEY: self = .badRootKey
        case PXM_ERR_UNIFIED_KEY_SLOTS: self = .unifiedKeySlots
        case PXM_ERR_BAD_CERT_BYTES: self = .badCertBytes
        case PXM_ERR_INTERNAL: self = .shimInternal
        case PXM_ERR_INVALID_RELAY_ENTRY: self = .invalidRelayEntry
        case PXM_ERR_SIGNING_BYTES_LABEL: self = .signingBytesLabel
        case PXM_ERR_NON_CANONICAL_DEVICE_UUID: self = .nonCanonicalDeviceUUID
        case PXM_ERR_WEAK_CAPABILITY_KEY: self = .weakCapabilityKey
        case PXM_ERR_BAD_GRANT_RECORD_BYTES: self = .badGrantRecordBytes
        case PXM_ERR_INVALID_BINDING: self = .invalidBinding
        case PXM_ERR_ZERO_USE_COUNT: self = .zeroUseCount
        case PXM_ERR_VALIDITY_WINDOW_EXCEEDS_MAX: self = .validityWindowExceedsMax
        case PXM_ERR_ZERO_REFRESH_INTERVAL: self = .zeroRefreshInterval
        case PXM_ERR_SEQ_OUT_OF_RANGE: self = .seqOutOfRange
        case PXM_ERR_MALFORMED_GRANT: self = .malformedGrant
        case PXM_ERR_UNSUPPORTED_GRANT_PROFILE: self = .unsupportedGrantProfile
        case PXM_ERR_TOO_MANY_GRANT_RECORDS: self = .tooManyGrantRecords
        case PXM_ERR_DUPLICATE_GRANT_ID: self = .duplicateGrantID
        default: self = .unknown(code)
        }
    }
}

/// One authorized-relay entry as the FFI moves it: three strings; an empty
/// region = unspecified. Roles never cross the boundary — the crate
/// force-stamps them.
struct FFIRelay: Equatable {
    let name: String
    let url: String
    let region: String
}

enum MeshCertFFI {
    /// The canonical, ready-to-sign DeviceCert SIGNING BYTES with
    /// Secure-Enclave custody. The Rust core — not this caller — stamps
    /// `format_version`, `transport_key_kind`, `key_provenance` (`se`), and
    /// the issuer claim, refuses the forbidden key-slot unification, and
    /// prefixes the per-type domain label.
    static func certSigningBytesSE(
        endpointID: Data,
        deviceUUID: String,
        userID: String,
        role: String,
        chainDepth: UInt32,
        notBeforeUnix: UInt64,
        notAfterUnix: UInt64,
        capabilityPubkey: Data,
        issuerPublicKeyX963: Data
    ) throws -> Data {
        let endpoint = [UInt8](endpointID)
        let device = Array(deviceUUID.utf8)
        let user = Array(userID.utf8)
        let roleBytes = Array(role.utf8)
        let capability = [UInt8](capabilityPubkey)
        let issuer = [UInt8](issuerPublicKeyX963)

        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = endpoint.withUnsafeBufferPointer { ep in
            device.withUnsafeBufferPointer { dp in
                user.withUnsafeBufferPointer { up in
                    roleBytes.withUnsafeBufferPointer { rp in
                        capability.withUnsafeBufferPointer { cp in
                            issuer.withUnsafeBufferPointer { ip in
                                pxm_external_cert_signing_bytes_se(
                                    ep.baseAddress, size_t(ep.count),
                                    dp.baseAddress, size_t(dp.count),
                                    up.baseAddress, size_t(up.count),
                                    rp.baseAddress, size_t(rp.count),
                                    chainDepth,
                                    notBeforeUnix, notAfterUnix,
                                    cp.baseAddress, size_t(cp.count),
                                    ip.baseAddress, size_t(ip.count),
                                    &outPtr, &outLen)
                            }
                        }
                    }
                }
            }
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// One string column flattened for the ABI: a single backing buffer +
    /// per-entry offsets/lengths, so every inner pointer stays alive inside
    /// one `withUnsafeBufferPointer` scope (the encoded-certs idiom).
    private struct FlatColumn {
        let flat: [UInt8]
        let offsets: [Int]
        let lens: [size_t]

        init(_ strings: [String]) {
            var flat: [UInt8] = []
            var offsets: [Int] = []
            var lens: [size_t] = []
            for string in strings {
                let bytes = Array(string.utf8)
                offsets.append(flat.count)
                lens.append(size_t(bytes.count))
                flat.append(contentsOf: bytes)
            }
            self.flat = flat
            self.offsets = offsets
            self.lens = lens
        }
    }

    /// The canonical, ready-to-sign membership-snapshot SIGNING BYTES:
    /// epoch + the ENCODED DeviceCerts + the authorized-relay set, no
    /// revocation (absent from the ABI by decision). The Rust core stamps
    /// the snapshot format version and the authority claim, validates every
    /// relay entry (force-stamping the role bit), and prefixes the domain
    /// label. An empty `relays` is the signed LAN-only posture.
    static func snapshotSigningBytes(
        epoch: UInt64,
        encodedCerts: [Data],
        relays: [FFIRelay],
        authorityPublicKeyX963: Data
    ) throws -> Data {
        // One flat buffer + offsets per column, so every inner pointer stays
        // alive inside a single withUnsafeBufferPointer scope.
        var certFlat: [UInt8] = []
        var certOffsets: [Int] = []
        for cert in encodedCerts {
            certOffsets.append(certFlat.count)
            certFlat.append(contentsOf: cert)
        }
        let certLens: [size_t] = encodedCerts.map { size_t($0.count) }
        let names = FlatColumn(relays.map(\.name))
        let urls = FlatColumn(relays.map(\.url))
        let regions = FlatColumn(relays.map(\.region))
        let authority = [UInt8](authorityPublicKeyX963)

        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = certFlat.withUnsafeBufferPointer { cb in
            names.flat.withUnsafeBufferPointer { nb in
                urls.flat.withUnsafeBufferPointer { ub in
                    regions.flat.withUnsafeBufferPointer { rb in
                        authority.withUnsafeBufferPointer { ap in
                            let certPtrs: [UnsafePointer<UInt8>?] = certOffsets.map { offset in
                                cb.baseAddress.map { $0 + offset }
                            }
                            let namePtrs: [UnsafePointer<UInt8>?] = names.offsets.map { offset in
                                nb.baseAddress.map { $0 + offset }
                            }
                            let urlPtrs: [UnsafePointer<UInt8>?] = urls.offsets.map { offset in
                                ub.baseAddress.map { $0 + offset }
                            }
                            let regionPtrs: [UnsafePointer<UInt8>?] = regions.offsets.map {
                                offset in
                                rb.baseAddress.map { $0 + offset }
                            }
                            return certPtrs.withUnsafeBufferPointer { cp in
                                certLens.withUnsafeBufferPointer { cl in
                                    namePtrs.withUnsafeBufferPointer { np in
                                        names.lens.withUnsafeBufferPointer { nl in
                                            urlPtrs.withUnsafeBufferPointer { upp in
                                                urls.lens.withUnsafeBufferPointer { ul in
                                                    regionPtrs.withUnsafeBufferPointer { rp in
                                                        regions.lens.withUnsafeBufferPointer {
                                                            rl in
                                                            pxm_external_snapshot_signing_bytes(
                                                                epoch,
                                                                cp.baseAddress, cl.baseAddress,
                                                                size_t(encodedCerts.count),
                                                                np.baseAddress, nl.baseAddress,
                                                                upp.baseAddress, ul.baseAddress,
                                                                rp.baseAddress, rl.baseAddress,
                                                                size_t(relays.count),
                                                                ap.baseAddress,
                                                                size_t(ap.count),
                                                                &outPtr, &outLen)
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The ENCODED DeviceCert from the exact signing bytes and the 64-byte
    /// `r||s` signature over them (the crate validates + strips the label).
    static func assembleCertFromSigningBytes(
        signingBytes: Data, signatureRS64: Data
    ) throws -> Data {
        try assemble(signingBytes, signatureRS64, pxm_assemble_cert_from_signing_bytes)
    }

    /// The ENCODED SignedSnapshot from the exact signing bytes and the
    /// 64-byte `r||s` signature over them.
    static func assembleSnapshotFromSigningBytes(
        signingBytes: Data, signatureRS64: Data
    ) throws -> Data {
        try assemble(signingBytes, signatureRS64, pxm_assemble_snapshot_from_signing_bytes)
    }

    private static func assemble(
        _ signingBytes: Data,
        _ signature: Data,
        _ entry: (
            UnsafePointer<UInt8>?, size_t,
            UnsafePointer<UInt8>?, size_t,
            UnsafeMutablePointer<UnsafeMutablePointer<UInt8>?>?, UnsafeMutablePointer<size_t>?
        ) -> Int32
    ) throws -> Data {
        let signingBuf = [UInt8](signingBytes)
        let signatureBytes = [UInt8](signature)
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = signingBuf.withUnsafeBufferPointer { pb in
            signatureBytes.withUnsafeBufferPointer { sb in
                entry(
                    pb.baseAddress, size_t(pb.count),
                    sb.baseAddress, size_t(sb.count),
                    &outPtr, &outLen)
            }
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// Copy a shim out-buffer into Data and release it — the single
    /// ownership-return path (`pxm_buf_free`), on success and only then.
    private static func takeBuffer(
        _ code: Int32, _ ptr: UnsafeMutablePointer<UInt8>?, _ len: size_t
    ) throws -> Data {
        guard code == PXM_OK else { throw MeshCertFFIError(code: code) }
        guard let ptr else { return Data() }
        let data = Data(bytes: ptr, count: Int(len))
        pxm_buf_free(ptr, len)
        return data
    }

    /// Mint's relay set rule: nil if the set passes, else the first refused
    /// entry's 1-based position and mint's reason, which never carries an
    /// entry's text.
    static func relaySetInputError(_ relays: [FFIRelay]) throws -> (position: Int, reason: String)? {
        let names = FlatColumn(relays.map(\.name))
        let urls = FlatColumn(relays.map(\.url))
        let regions = FlatColumn(relays.map(\.region))
        var outPosition: size_t = 0
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = names.flat.withUnsafeBufferPointer { nb in
            urls.flat.withUnsafeBufferPointer { ub in
                regions.flat.withUnsafeBufferPointer { rb in
                    let namePtrs: [UnsafePointer<UInt8>?] = names.offsets.map { offset in
                        nb.baseAddress.map { $0 + offset }
                    }
                    let urlPtrs: [UnsafePointer<UInt8>?] = urls.offsets.map { offset in
                        ub.baseAddress.map { $0 + offset }
                    }
                    let regionPtrs: [UnsafePointer<UInt8>?] = regions.offsets.map { offset in
                        rb.baseAddress.map { $0 + offset }
                    }
                    return namePtrs.withUnsafeBufferPointer { np in
                        names.lens.withUnsafeBufferPointer { nl in
                            urlPtrs.withUnsafeBufferPointer { upp in
                                urls.lens.withUnsafeBufferPointer { ul in
                                    regionPtrs.withUnsafeBufferPointer { rp in
                                        regions.lens.withUnsafeBufferPointer { rl in
                                            pxm_relay_set_input_error(
                                                np.baseAddress, nl.baseAddress,
                                                upp.baseAddress, ul.baseAddress,
                                                rp.baseAddress, rl.baseAddress,
                                                size_t(relays.count),
                                                &outPosition, &outPtr, &outLen)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let reason = try takeBuffer(code, outPtr, outLen)
        return reason.isEmpty ? nil : (Int(outPosition), String(decoding: reason, as: UTF8.self))
    }

    // MARK: - The grant surface (gortyn/1.1 Chunk E)

    /// The record-level fields every grant class shares. `useCount` crosses
    /// as `(has, value)` — zero is a REFUSED value, never a sentinel.
    struct FFIGrantRecordHeader {
        let grantID: String
        let subjectUser: String
        let seatDeviceUUID: String
        let notBeforeUnix: UInt64
        let expiresAtUnix: UInt64
        let useCount: UInt32?
        let humanInLoop: Bool
    }

    /// One inference-egress provider scope, mirroring the wire struct
    /// field-for-field — marshaling only: the wildcard/emptiness pair
    /// rules are the production codec's, enforced inside the shim call.
    struct FFIProviderScope {
        let provider: String
        let anyEndpointHost: Bool
        let endpointHost: String
        let anyModel: Bool
        let models: [String]
    }

    /// EVERY string for one grant call, flattened into ONE backing buffer
    /// with per-column entries — the FlatColumn idiom generalized, so all
    /// inner pointers derive inside a single unsafe scope (six columns
    /// would otherwise need a dozen nested ones).
    private struct GrantColumns {
        private let flat: [UInt8]
        private let entries: [[(offset: Int, len: Int)]]

        init(_ columns: [[String]]) {
            var flat: [UInt8] = []
            var entries: [[(offset: Int, len: Int)]] = []
            for column in columns {
                var rows: [(offset: Int, len: Int)] = []
                for string in column {
                    let bytes = Array(string.utf8)
                    rows.append((offset: flat.count, len: bytes.count))
                    flat.append(contentsOf: bytes)
                }
                entries.append(rows)
            }
            self.flat = flat
            self.entries = entries
        }

        func withPointers<R>(
            _ body: ([[UnsafePointer<UInt8>?]], [[size_t]]) -> R
        ) -> R {
            flat.withUnsafeBufferPointer { buffer in
                let pointers = entries.map { rows in
                    rows.map { row in buffer.baseAddress.map { $0 + row.offset } }
                }
                let lens = entries.map { rows in rows.map { size_t($0.len) } }
                return body(pointers, lens)
            }
        }
    }

    /// The canonical, ready-to-sign SSH-ADMISSION grant-record SIGNING
    /// BYTES. The binding crosses as structured fields — the Rust core
    /// validates + canonicalizes them and prefixes the class label, so the
    /// binding bytes first exist INSIDE the returned message. Reattach the
    /// signature with [`assembleGrantRecord`] (class 1).
    static func grantRecordSigningBytesSSHAdmission(
        header: FFIGrantRecordHeader,
        dialerDeviceUUIDs: [String],
        targetServices: [String]
    ) throws -> Data {
        let columns = GrantColumns([
            [header.grantID], [header.subjectUser], [header.seatDeviceUUID],
            dialerDeviceUUIDs, targetServices,
        ])
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = columns.withPointers { pointers, lens in
            pxm_grant_record_signing_bytes_ssh_admission_v1(
                pointers[0][0], lens[0][0],
                pointers[1][0], lens[1][0],
                pointers[2][0], lens[2][0],
                header.notBeforeUnix, header.expiresAtUnix,
                header.useCount != nil, header.useCount ?? 0,
                header.humanInLoop,
                pointers[3], lens[3], size_t(dialerDeviceUUIDs.count),
                pointers[4], lens[4], size_t(targetServices.count),
                &outPtr, &outLen)
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The canonical, ready-to-sign SSH-SIGNING grant-record SIGNING
    /// BYTES — all ten binding dimensions structured, one parameter per
    /// wire tag. Reattach with [`assembleGrantRecord`] (class 2).
    static func grantRecordSigningBytesSSHSigning(
        header: FFIGrantRecordHeader,
        allowSelfRequester: Bool,
        requesterDeviceUUIDs: [String],
        keyFingerprints: [String],
        kinds: [String],
        anyUser: Bool,
        users: [String],
        anyDestination: Bool,
        destHostkeyFingerprints: [String],
        allowUnboundDestination: Bool,
        sshsigNamespaces: [String]
    ) throws -> Data {
        let columns = GrantColumns([
            [header.grantID], [header.subjectUser], [header.seatDeviceUUID],
            requesterDeviceUUIDs, keyFingerprints, kinds, users,
            destHostkeyFingerprints, sshsigNamespaces,
        ])
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = columns.withPointers { pointers, lens in
            pxm_grant_record_signing_bytes_ssh_signing_v1(
                pointers[0][0], lens[0][0],
                pointers[1][0], lens[1][0],
                pointers[2][0], lens[2][0],
                header.notBeforeUnix, header.expiresAtUnix,
                header.useCount != nil, header.useCount ?? 0,
                header.humanInLoop,
                allowSelfRequester,
                pointers[3], lens[3], size_t(requesterDeviceUUIDs.count),
                pointers[4], lens[4], size_t(keyFingerprints.count),
                pointers[5], lens[5], size_t(kinds.count),
                anyUser,
                pointers[6], lens[6], size_t(users.count),
                anyDestination,
                pointers[7], lens[7], size_t(destHostkeyFingerprints.count),
                allowUnboundDestination,
                pointers[8], lens[8], size_t(sshsigNamespaces.count),
                &outPtr, &outLen)
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The canonical, ready-to-sign INFERENCE-EGRESS grant-record SIGNING
    /// BYTES. Scopes cross as scope-level columns plus ONE flattened model
    /// column with per-scope counts (the shim refuses a count/total
    /// mismatch before any crate call). Reattach with
    /// [`assembleGrantRecord`] (class 3).
    static func grantRecordSigningBytesInferenceEgress(
        header: FFIGrantRecordHeader,
        providerScopes: [FFIProviderScope],
        anyRequestClass: Bool,
        requestClasses: [String]
    ) throws -> Data {
        let flatModels = providerScopes.flatMap(\.models)
        let columns = GrantColumns([
            [header.grantID], [header.subjectUser], [header.seatDeviceUUID],
            providerScopes.map(\.provider),
            providerScopes.map(\.endpointHost),
            flatModels,
            requestClasses,
        ])
        let anyHostFlags: [UInt8] = providerScopes.map { $0.anyEndpointHost ? 1 : 0 }
        let anyModelFlags: [UInt8] = providerScopes.map { $0.anyModel ? 1 : 0 }
        let modelCounts: [size_t] = providerScopes.map { size_t($0.models.count) }
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = columns.withPointers { pointers, lens in
            pxm_grant_record_signing_bytes_inference_egress_v1(
                pointers[0][0], lens[0][0],
                pointers[1][0], lens[1][0],
                pointers[2][0], lens[2][0],
                header.notBeforeUnix, header.expiresAtUnix,
                header.useCount != nil, header.useCount ?? 0,
                header.humanInLoop,
                pointers[3], lens[3],
                anyHostFlags,
                pointers[4], lens[4],
                anyModelFlags,
                modelCounts,
                size_t(providerScopes.count),
                pointers[5], lens[5], size_t(flatModels.count),
                anyRequestClass,
                pointers[6], lens[6], size_t(requestClasses.count),
                &outPtr, &outLen)
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The ENCODED GrantRecord from the exact signing bytes and the
    /// 64-byte `r||s` signature (class = the wire discriminant: 1
    /// ssh-admission, 2 ssh-signing, 3 inference-egress; the crate
    /// validates + strips the class label).
    static func assembleGrantRecord(
        grantClass: UInt32, signingBytes: Data, signatureRS64: Data
    ) throws -> Data {
        let signing = [UInt8](signingBytes)
        let signature = [UInt8](signatureRS64)
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = signing.withUnsafeBufferPointer { pb in
            signature.withUnsafeBufferPointer { sb in
                pxm_assemble_grant_record_v1(
                    grantClass,
                    pb.baseAddress, size_t(pb.count),
                    sb.baseAddress, size_t(sb.count),
                    &outPtr, &outLen)
            }
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The canonical, ready-to-sign GRANT-SET SIGNING BYTES over the
    /// ENCODED GrantRecords. NO scope parameter exists on this ABI (one
    /// set per fleet — a scoped set is structurally inexpressible); `seq`
    /// is the ENGINE'S `lastSignedSeq + 1`, never a composer value.
    static func grantSetSigningBytes(
        seq: UInt64,
        issuedAtUnix: UInt64,
        refreshIntervalSecs: UInt64?,
        encodedRecords: [Data],
        rootPublicKeyX963: Data
    ) throws -> Data {
        var flat: [UInt8] = []
        var offsets: [Int] = []
        for record in encodedRecords {
            offsets.append(flat.count)
            flat.append(contentsOf: record)
        }
        let lens: [size_t] = encodedRecords.map { size_t($0.count) }
        let rootPub = [UInt8](rootPublicKeyX963)
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = flat.withUnsafeBufferPointer { buffer in
            rootPub.withUnsafeBufferPointer { rp in
                let pointers: [UnsafePointer<UInt8>?] = offsets.map { offset in
                    buffer.baseAddress.map { $0 + offset }
                }
                return pxm_grant_set_signing_bytes_v1(
                    seq, issuedAtUnix,
                    refreshIntervalSecs != nil, refreshIntervalSecs ?? 0,
                    pointers, lens, size_t(encodedRecords.count),
                    rp.baseAddress, size_t(rp.count),
                    &outPtr, &outLen)
            }
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The ENCODED GrantSet from the exact signing bytes and the 64-byte
    /// `r||s` signature over them.
    static func assembleGrantSet(signingBytes: Data, signatureRS64: Data) throws -> Data {
        try assemble(signingBytes, signatureRS64, pxm_assemble_grant_set_v1)
    }
}
