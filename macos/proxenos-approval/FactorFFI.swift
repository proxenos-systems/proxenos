// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// FactorFFI.swift — the helper's ONE file of C-boundary calls (gortyn/phase-7,
// decision 18, Q17): the YubiKey mode reads an attestation leaf and normalizes
// a signature through the linked Rust shim (macos/proxenos-factor-ffi), never
// in Swift. Swift parses no X.509: two parsers of Yubico's private extensions
// would drift, so the leaf goes through the same function the daemon re-runs
// on every read of the enrollment file.
//
// The macOS signing-files check (P7-15, a later gortyn/7.2b commit: not yet
// landed) will byte-pin this file with the shim and the build script; main.swift declares no C binding, so an edit to the
// Touch ID or banner code never fires the pin.

import Foundation
import ProxenosFactorFFI

/// What an attestation LEAF attests (`proxenos_piv_attestation::Attestation`).
/// A decoded leaf always attests PIN ALWAYS + touch ALWAYS: the decode refuses
/// any other pair.
struct LeafAttestation {
    /// The slot's public key, the 65-byte uncompressed SEC1 point.
    let publicKey: Data
    let slot: UInt8
    let serial: UInt32
    /// `5.7.1`: the spelling `ykman` prints and the enrollment file stores.
    let firmware: String
}

/// Why `decodeLeaf` refused, as `enroll`'s failure reason.
enum LeafRefusal: String, Error {
    case tooLarge = "attestation_too_large"
    case malformed = "attestation_malformed"
    case policy = "attestation_policy_not_pin_touch_always"
    case firmwareTooOld = "firmware_too_old"
    case wrongSlot = "wrong_slot"
    case shim = "helper_unavailable"
}

/// Decode an attestation leaf and apply the ONE refusal predicate (firmware at
/// least 5.3.0, slot 9c) — the two shim calls `enroll` makes before it writes.
func decodeLeaf(_ der: Data) -> Result<LeafAttestation, LeafRefusal> {
    var out = PxfAttestation()
    let decoded = der.withUnsafeBytes { buf in
        proxenos_factor_attestation_decode(
            buf.bindMemory(to: UInt8.self).baseAddress, buf.count, &out)
    }
    switch decoded {
    case PXF_OK: break
    case PXF_ERR_TOO_LARGE: return .failure(.tooLarge)
    case PXF_ERR_MALFORMED: return .failure(.malformed)
    case PXF_ERR_POLICY_REFUSED: return .failure(.policy)
    default: return .failure(.shim)
    }
    switch proxenos_factor_attestation_check(&out) {
    case PXF_OK: break
    case PXF_ERR_FIRMWARE_TOO_OLD: return .failure(.firmwareTooOld)
    case PXF_ERR_WRONG_SLOT: return .failure(.wrongSlot)
    default: return .failure(.shim)
    }
    return .success(
        LeafAttestation(
            publicKey: withUnsafeBytes(of: out.public_key_sec1) { Data($0) },
            slot: out.slot, serial: out.serial,
            firmware: "\(out.firmware_major).\(out.firmware_minor).\(out.firmware_patch)"))
}

/// A DER ECDSA P-256 signature (what `SecKeyCreateSignature` returns) as the
/// 64-byte r‖s proxd verifies, s in the low half — the Linux helper's
/// normalization (decision 1). `nil` when it is not one DER signature.
func lowS(_ der: Data) -> Data? {
    var out = [UInt8](repeating: 0, count: 64)
    let rc = der.withUnsafeBytes { buf in
        proxenos_factor_signature_low_s(
            buf.bindMemory(to: UInt8.self).baseAddress, buf.count, &out)
    }
    return rc == PXF_OK ? Data(out) : nil
}
