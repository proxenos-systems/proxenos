// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Swift face of the mesh-cert-ffi C shim (ios/mesh-cert-ffi) — Data in,
// Data out, typed errors. Marshaling only, like the shim itself: every
// stamp, guard, and verification lives in the Rust crate. The custody claim
// is the choice of entry point (`_se`), closed structurally at the ABI.

import Foundation
import ProxenosMeshCertFFI

/// The shim's C status codes, typed.
enum MeshCertFFIError: Error, Equatable {
    case invalidArgument
    case badRootKey
    case unifiedKeySlots
    case badCertBytes
    case shimInternal
    case unknown(Int32)

    init(code: Int32) {
        switch code {
        case PXM_ERR_INVALID_ARGUMENT: self = .invalidArgument
        case PXM_ERR_BAD_ROOT_KEY: self = .badRootKey
        case PXM_ERR_UNIFIED_KEY_SLOTS: self = .unifiedKeySlots
        case PXM_ERR_BAD_CERT_BYTES: self = .badCertBytes
        case PXM_ERR_INTERNAL: self = .shimInternal
        default: self = .unknown(code)
        }
    }
}

enum MeshCertFFI {
    /// The canonical, ready-to-sign DeviceCert payload bytes with
    /// Secure-Enclave custody. The Rust core — not this caller — stamps
    /// `format_version`, `transport_key_kind`, `key_provenance` (`se`), and
    /// the issuer claim, and refuses the forbidden key-slot unification.
    static func certPayloadBytesSE(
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
                                pxm_external_cert_payload_bytes_se(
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

    /// The canonical, ready-to-sign membership-snapshot payload bytes:
    /// epoch + the ENCODED DeviceCerts, no revocation (absent from the ABI
    /// by decision). The Rust core stamps the snapshot format version and
    /// the authority claim.
    static func snapshotPayloadBytes(
        epoch: UInt64,
        encodedCerts: [Data],
        authorityPublicKeyX963: Data
    ) throws -> Data {
        // One flat buffer + offsets, so every inner cert pointer stays alive
        // inside a single withUnsafeBufferPointer scope.
        var flat: [UInt8] = []
        var offsets: [Int] = []
        for cert in encodedCerts {
            offsets.append(flat.count)
            flat.append(contentsOf: cert)
        }
        let lens: [size_t] = encodedCerts.map { size_t($0.count) }
        let authority = [UInt8](authorityPublicKeyX963)

        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = flat.withUnsafeBufferPointer { fb in
            let ptrs: [UnsafePointer<UInt8>?] = offsets.map { offset in
                fb.baseAddress.map { $0 + offset }
            }
            return ptrs.withUnsafeBufferPointer { pp in
                lens.withUnsafeBufferPointer { lp in
                    authority.withUnsafeBufferPointer { ap in
                        pxm_external_snapshot_payload_bytes(
                            epoch,
                            pp.baseAddress, lp.baseAddress, size_t(encodedCerts.count),
                            ap.baseAddress, size_t(ap.count),
                            &outPtr, &outLen)
                    }
                }
            }
        }
        return try takeBuffer(code, outPtr, outLen)
    }

    /// The ENCODED DeviceCert from the exact payload bytes and the 64-byte
    /// `r||s` signature over them.
    static func assembleCert(payloadBytes: Data, signatureRS64: Data) throws -> Data {
        try assemble(payloadBytes, signatureRS64, pxm_assemble_cert)
    }

    /// The ENCODED SignedSnapshot from the exact payload bytes and the
    /// 64-byte `r||s` signature over them.
    static func assembleSnapshot(payloadBytes: Data, signatureRS64: Data) throws -> Data {
        try assemble(payloadBytes, signatureRS64, pxm_assemble_snapshot)
    }

    private static func assemble(
        _ payload: Data,
        _ signature: Data,
        _ entry: (
            UnsafePointer<UInt8>?, size_t,
            UnsafePointer<UInt8>?, size_t,
            UnsafeMutablePointer<UnsafeMutablePointer<UInt8>?>?, UnsafeMutablePointer<size_t>?
        ) -> Int32
    ) throws -> Data {
        let payloadBytes = [UInt8](payload)
        let signatureBytes = [UInt8](signature)
        var outPtr: UnsafeMutablePointer<UInt8>?
        var outLen: size_t = 0
        let code = payloadBytes.withUnsafeBufferPointer { pb in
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
}
