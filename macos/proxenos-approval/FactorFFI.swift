// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// FactorFFI.swift — the helper's ONE file of C-boundary calls (gortyn/phase-7,
// decision 18, Q17): the YubiKey mode reads an attestation leaf, normalizes a
// signature and reads the token raw through the linked Rust shim
// (macos/proxenos-factor-ffi), never in Swift. Swift parses no X.509: two
// parsers of Yubico's private extensions would drift, so the leaf goes through
// the same function the daemon re-runs on every read of the enrollment file.
// And Swift sends no APDU: the raw reads are the Linux helper's own
// (crates/proxenos-piv-card, 7.2b), over PCSC.framework with no entitlement,
// made before or after a CryptoTokenKit signature and never during one.
//
// The macOS signing-files check (macos/tools/assert-signing-files.sh, P7-15)
// byte-pins this file with the shim, the two crates it links and the build
// script. main.swift, Kind.swift and ClassifyToken.swift declare no C binding,
// so an edit to the Touch ID or banner code never fires the pin.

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
    /// The decode's own struct, for the cross-check's call.
    fileprivate let decoded: PxfAttestation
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
            firmware: "\(out.firmware_major).\(out.firmware_minor).\(out.firmware_patch)",
            decoded: out))
}

/// Whether the f9 issuer is ONE DER X.509 certificate, decoded by the shim
/// (`x509-cert`; Swift parses no X.509). Only its shape: it is stored as given,
/// and nothing verifies it until `docs/future/0242`.
func issuerIsOneCertificate(_ der: Data) -> Bool {
    der.withUnsafeBytes { buf in
        proxenos_factor_certificate_check(buf.bindMemory(to: UInt8.self).baseAddress, buf.count)
    } == PXF_OK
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

/// Sign's readiness on the card, read raw before `ready` (7.2b; the Linux
/// helper's steps 2–6): the token with `serial` answers, its slot 9c holds
/// `key` generated on the token with PIN ALWAYS + touch ALWAYS (re-read at
/// every sign, S2), its PIN has retries left. `nil` when ready, else the
/// failure.
func cardNotReady(serial: UInt32, key: Data) -> Kind? {
    guard key.count == 65 else { return .helperUnavailable }
    let rc = key.withUnsafeBytes { buf in
        proxenos_factor_card_ready(serial, buf.bindMemory(to: UInt8.self).baseAddress)
    }
    switch rc {
    case PXF_OK: return nil
    case PXF_ERR_SMARTCARD_UNAVAILABLE: return .smartcardUnavailable
    case PXF_ERR_TOKEN_ABSENT: return .tokenAbsent
    case PXF_ERR_TOKEN_BUSY: return .tokenBusy
    case PXF_ERR_KEY_INVALIDATED: return .keyInvalidated
    case PXF_ERR_PIN_BLOCKED: return .pinBlocked
    default: return .helperUnavailable
    }
}

/// The PIN's retries left on the token with `serial`, read raw — after
/// CryptoTokenKit's call has returned, never during it — or why it could not
/// be read.
func cardPinRetries(serial: UInt32) -> Result<UInt8, Kind> {
    var remaining: UInt8 = 0
    switch proxenos_factor_card_pin_retries(serial, &remaining) {
    case PXF_OK: return .success(remaining)
    case PXF_ERR_SMARTCARD_UNAVAILABLE: return .failure(.smartcardUnavailable)
    case PXF_ERR_TOKEN_ABSENT: return .failure(.tokenAbsent)
    case PXF_ERR_TOKEN_BUSY: return .failure(.tokenBusy)
    default: return .failure(.helperUnavailable)
    }
}

/// `enroll`'s cross-check (decision 18's caller 2), read raw before the
/// proving signature: the token with `serial` holds the attested key in slot
/// 9c, generated on it, PIN ALWAYS + touch ALWAYS, and answers `serial`.
/// `nil` when it does, else `enroll`'s failure reason.
func crossCheck(serial: UInt32, attested: LeafAttestation) -> String? {
    var decoded = attested.decoded
    switch proxenos_factor_card_cross_check(serial, &decoded) {
    case PXF_OK: return nil
    case PXF_ERR_SMARTCARD_UNAVAILABLE: return Kind.smartcardUnavailable.rawValue
    case PXF_ERR_TOKEN_ABSENT: return Kind.tokenAbsent.rawValue
    case PXF_ERR_TOKEN_BUSY: return Kind.tokenBusy.rawValue
    case PXF_ERR_NO_METADATA: return "slot_no_metadata"
    case PXF_ERR_NOT_P256: return "slot_not_p256"
    case PXF_ERR_IMPORTED: return "slot_key_imported"
    case PXF_ERR_POLICY_NOT_ALWAYS: return "slot_policy_not_pin_touch_always"
    case PXF_ERR_KEY_MISMATCH: return "attested_key_not_slot_9c"
    case PXF_ERR_SERIAL_MISMATCH: return "serial_mismatch"
    default: return Kind.helperUnavailable.rawValue
    }
}
