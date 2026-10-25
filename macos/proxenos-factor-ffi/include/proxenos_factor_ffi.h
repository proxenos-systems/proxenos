/* SPDX-License-Identifier: AGPL-3.0-only
 * Copyright 2026 Proxenos Systems PBC
 *
 * proxenos_factor_ffi.h — the gortyn/phase-7 C ABI the Mac helper
 * (macos/proxenos-approval) links: decision 18's ONE attestation decode and
 * its refusal predicate (crates/proxenos-piv-attestation), the DER → low-S
 * r||s conversion (p256), the f9 issuer's shape check (x509-cert), and the
 * token's raw reads (crates/proxenos-piv-card, 7.2b). Marshaling only; the Swift side calls it from ONE file,
 * macos/proxenos-approval/FactorFFI.swift.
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
 *
 * The card reads (proxenos_factor_card_*) open the token by its serial over
 * PCSC.framework, SHARED and with no transaction, and disconnect it before
 * they return. Call them before or after a CryptoTokenKit signature, never
 * during one: a connect then blocks for the PIN dialog, and its first command
 * forces a second dialog (gortyn/7.0, G4).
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
/* The card reads: the smart-card service cannot be reached. */
#define PXF_ERR_SMARTCARD_UNAVAILABLE 8
/* No reader answers the serial, or the token left the reader. */
#define PXF_ERR_TOKEN_ABSENT 9
/* The token is held by another program, or was reset under the read. */
#define PXF_ERR_TOKEN_BUSY 10
/* Slot 9c no longer holds the enrolled key, or holds it off enroll's rules
 * (not generated on the token, or not PIN ALWAYS + touch ALWAYS). */
#define PXF_ERR_KEY_INVALIDATED 11
/* The PIN has no retries left. */
#define PXF_ERR_PIN_BLOCKED 12
/* An answer PIV would not give, or another card fault. */
#define PXF_ERR_CARD 13
/* The cross-check: slot 9c answers no metadata (empty, or firmware < 5.3). */
#define PXF_ERR_NO_METADATA 14
/* Slot 9c does not hold a P-256 key. */
#define PXF_ERR_NOT_P256 15
/* Slot 9c's key was imported, not generated on the token. */
#define PXF_ERR_IMPORTED 16
/* Slot 9c's policy is not PIN ALWAYS + touch ALWAYS. */
#define PXF_ERR_POLICY_NOT_ALWAYS 17
/* The attested public key is not slot 9c's. */
#define PXF_ERR_KEY_MISMATCH 18
/* The token's serial is not the attested one, or not the one asked for. */
#define PXF_ERR_SERIAL_MISMATCH 19

/* What a leaf attests (the crate's `Attestation`). A decoded leaf always
 * attests PIN ALWAYS + touch ALWAYS — the decode refuses any other pair —
 * so the pair is not a field. A `PxfAttestation *` passed to any function
 * here must point at a properly aligned struct (the Rust side reads and writes
 * it whole); a C or Swift `PxfAttestation` value always is. */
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

/* Whether `der` is ONE DER X.509 certificate (strict DER, nothing after it):
 * enroll's check of the f9 issuer before storing it as given. Only the shape;
 * nothing is verified. Returns PXF_OK, PXF_ERR_INVALID_ARGUMENT,
 * PXF_ERR_TOO_LARGE or PXF_ERR_MALFORMED. */
int32_t proxenos_factor_certificate_check(const uint8_t *der, size_t der_len);

/* Sign's readiness on the card (proxenos_piv_card::readiness::open_ready):
 * the token with `serial` answers, its slot 9c holds `enrolled_key` (the
 * 65-byte uncompressed SEC1 point) generated on the token with PIN ALWAYS +
 * touch ALWAYS (enroll's rules, re-read at every sign), and its PIN has
 * retries left. Returns
 * PXF_OK, PXF_ERR_INVALID_ARGUMENT, PXF_ERR_SMARTCARD_UNAVAILABLE,
 * PXF_ERR_TOKEN_ABSENT, PXF_ERR_TOKEN_BUSY, PXF_ERR_KEY_INVALIDATED,
 * PXF_ERR_PIN_BLOCKED or PXF_ERR_CARD. */
int32_t proxenos_factor_card_ready(uint32_t serial, const uint8_t enrolled_key[65]);

/* The PIN's retries left on the token with `serial`, after a fresh SELECT.
 * Returns PXF_OK (and fills *remaining), PXF_ERR_INVALID_ARGUMENT,
 * PXF_ERR_SMARTCARD_UNAVAILABLE, PXF_ERR_TOKEN_ABSENT, PXF_ERR_TOKEN_BUSY or
 * PXF_ERR_CARD. */
int32_t proxenos_factor_card_pin_retries(uint32_t serial, uint8_t *remaining);

/* Enroll's cross-check (decision 18's caller 2): the token with `serial`
 * holds in slot 9c a P-256 key generated on it, PIN ALWAYS + touch ALWAYS,
 * equal to the attested key, and answers GET SERIAL with `serial`, the
 * attested serial. Returns PXF_OK, PXF_ERR_INVALID_ARGUMENT,
 * PXF_ERR_SMARTCARD_UNAVAILABLE, PXF_ERR_TOKEN_ABSENT, PXF_ERR_TOKEN_BUSY,
 * PXF_ERR_NO_METADATA, PXF_ERR_NOT_P256, PXF_ERR_IMPORTED,
 * PXF_ERR_POLICY_NOT_ALWAYS, PXF_ERR_KEY_MISMATCH, PXF_ERR_SERIAL_MISMATCH or
 * PXF_ERR_CARD. */
int32_t proxenos_factor_card_cross_check(uint32_t serial,
                                         const PxfAttestation *attestation);

#ifdef __cplusplus
}
#endif

#endif /* PROXENOS_FACTOR_FFI_H */
