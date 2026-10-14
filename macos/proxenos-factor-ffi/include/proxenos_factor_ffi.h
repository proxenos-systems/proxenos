/* SPDX-License-Identifier: AGPL-3.0-only
 * Copyright 2026 Proxenos Systems PBC
 *
 * proxenos_factor_ffi.h — the gortyn/phase-7 C ABI the Mac helper
 * (macos/proxenos-approval) links: decision 18's ONE attestation decode and
 * its refusal predicate (crates/proxenos-piv-attestation), and the DER →
 * low-S r||s conversion (p256). Marshaling only; the Swift side calls it from
 * ONE file, macos/proxenos-approval/FactorFFI.swift.
 *
 * Hand-authored; keep in lockstep with src/lib.rs (the Rust doc comments
 * there are the same contract, item by item).
 *
 * Buffer contract (every function):
 * - Every (ptr, len) input must be valid for len bytes for the duration of
 *   the call; len == 0 permits a NULL ptr.
 * - Every output is a caller-owned, fixed-size place; nothing is allocated
 *   across the boundary, so there is nothing to free.
 * - On any error the output is untouched.
 */

#ifndef PROXENOS_FACTOR_FFI_H
#define PROXENOS_FACTOR_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Status codes (append-only). */
#define PXF_OK 0
/* A required pointer was NULL. */
#define PXF_ERR_INVALID_ARGUMENT 1
/* The attestation is larger than the decode reads (16 KiB). */
#define PXF_ERR_TOO_LARGE 2
/* Not a YubiKey PIV attestation leaf. */
#define PXF_ERR_MALFORMED 3
/* A well-formed leaf whose slot policy is not PIN ALWAYS + touch ALWAYS. */
#define PXF_ERR_POLICY_REFUSED 4
/* The refusal predicate: firmware older than 5.3.0. */
#define PXF_ERR_FIRMWARE_TOO_OLD 5
/* The refusal predicate: not slot 9c. */
#define PXF_ERR_WRONG_SLOT 6
/* Not one DER ECDSA P-256 signature. */
#define PXF_ERR_BAD_SIGNATURE 7

/* What a leaf attests (the crate's `Attestation`). A decoded leaf always
 * attests PIN ALWAYS + touch ALWAYS — the decode refuses any other pair —
 * so the pair is not a field. */
typedef struct {
    /* The slot's public key: the uncompressed SEC1 point (04 || x || y). */
    uint8_t public_key_sec1[65];
    /* The attested slot (0x9c for "YubiKey PIV Attestation 9c"). */
    uint8_t slot;
    /* The token's serial. */
    uint32_t serial;
    /* The token's firmware, major.minor.patch. */
    uint8_t firmware_major;
    uint8_t firmware_minor;
    uint8_t firmware_patch;
} PxfAttestation;

/* Decode an attestation LEAF (`proxenos_piv_attestation::decode`). Never the
 * f9 issuer: it has no slot CN and no policy extension.
 * Returns PXF_OK (and fills *out), PXF_ERR_INVALID_ARGUMENT,
 * PXF_ERR_TOO_LARGE, PXF_ERR_MALFORMED or PXF_ERR_POLICY_REFUSED. */
int32_t proxenos_factor_attestation_decode(const uint8_t *der, size_t der_len,
                                           PxfAttestation *out);

/* The ONE refusal predicate (`proxenos_piv_attestation::check`): firmware at
 * least 5.3.0, slot 9c. Returns PXF_OK, PXF_ERR_INVALID_ARGUMENT,
 * PXF_ERR_FIRMWARE_TOO_OLD or PXF_ERR_WRONG_SLOT. */
int32_t proxenos_factor_attestation_check(const PxfAttestation *attestation);

/* A DER ECDSA P-256 signature (what SecKeyCreateSignature returns) as the
 * 64-byte r || s proxd verifies, with s normalized to the low half (s' = n - s
 * when s > n/2; a low s passes unchanged). Returns PXF_OK (and fills out),
 * PXF_ERR_INVALID_ARGUMENT or PXF_ERR_BAD_SIGNATURE. */
int32_t proxenos_factor_signature_low_s(const uint8_t *der, size_t der_len,
                                        uint8_t out[64]);

#ifdef __cplusplus
}
#endif

#endif /* PROXENOS_FACTOR_FFI_H */
