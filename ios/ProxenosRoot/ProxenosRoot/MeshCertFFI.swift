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
    /// A relay entry failed the crate's mint-time validation (canonical
    /// https URL, unique non-empty names, URL uniqueness after parse) —
    /// byzantion/5.2. The on-phone request decode pre-validates the same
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
}
