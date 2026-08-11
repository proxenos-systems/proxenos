/* SPDX-License-Identifier: AGPL-3.0-only
 * Copyright 2026 Proxenos Systems PBC
 *
 * proxenos_mesh_cert_ffi.h — the byzantion/1.5 C ABI over proxenos-mesh-cert's
 * external-signer mint API, moved to the SIGNING-BYTES surface at
 * byzantion/5.2 (mesh-cert format v2, ADR 0019). Marshaling only: every
 * stamp, guard, and verification lives in the gate-covered Rust crate; the
 * platform layer (Swift/SE now, Kotlin later) contributes exactly a P-256
 * signature over the returned bytes.
 *
 * Hand-authored; keep in lockstep with src/lib.rs (the Rust doc comments
 * there are the same contract, item by item).
 *
 * Custody is closed STRUCTURALLY at this ABI: one entry point per custody
 * class (currently Secure Enclave only), never a numeric custody parameter.
 * A future custody class (StrongBox with the Android app; TPM-/server-
 * enclave-class per ADR 0016's append-only token growth) is a NEW entry
 * point.
 *
 * Buffer contract (every function):
 * - Every (ptr, len) input must be valid for len bytes for the duration of
 *   the call; len == 0 permits a NULL ptr.
 * - String buffers are UTF-8 WITHOUT a NUL terminator.
 * - On PXM_OK, *out_ptr and *out_len describe a shim-owned buffer the
 *   caller MUST release with pxm_buf_free exactly once. On any error, the
 *   out parameters are untouched.
 */

#ifndef PROXENOS_MESH_CERT_FFI_H
#define PROXENOS_MESH_CERT_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Status codes (append-only). */
#define PXM_OK 0
/* A required pointer was NULL, or a string argument was not valid UTF-8. */
#define PXM_ERR_INVALID_ARGUMENT 1
/* The issuer/authority key bytes do not parse as SEC1 P-256. */
#define PXM_ERR_BAD_ROOT_KEY 2
/* capability_pubkey equals endpoint_id (the forbidden key-slot unification). */
#define PXM_ERR_UNIFIED_KEY_SLOTS 3
/* A cert buffer did not decode as an encoded DeviceCert. */
#define PXM_ERR_BAD_CERT_BYTES 4
/* An error the marshaling layer did not expect — a shim bug, not yours. */
#define PXM_ERR_INTERNAL 5
/* A relay entry failed the crate's mint-time validation: canonical https
 * URL (non-empty host, no trailing dot, no userinfo/query/fragment),
 * non-empty unique names, URL uniqueness after parse. byzantion/5.2. */
#define PXM_ERR_INVALID_RELAY_ENTRY 6
/* Signing bytes handed to an assembler do not start with the expected
 * domain label — a stale or cross-typed signer output. byzantion/5.2. */
#define PXM_ERR_SIGNING_BYTES_LABEL 7
/* device_uuid is not the canonical device-UUID form (36 bytes, lowercase
 * hex, 8-4-4-4-12) — the format-v3 grammar, refused at the mint site
 * exactly as mint refuses it (ADR 0030). gortyn/1.1. */
#define PXM_ERR_NON_CANONICAL_DEVICE_UUID 8
/* capability_pubkey is not a 32-byte canonical Ed25519 encoding of a point of
 * exactly prime order — refused at the mint site exactly as mint refuses it.
 * A low-order slot admits a signature forgery needing no private key; a
 * mixed-order one collides with an honest member's signatures. Neither is
 * visible in the confirmation words, so the refusal is the only control.
 * gortyn/1.1. */
#define PXM_ERR_WEAK_CAPABILITY_KEY 9

/* Build the canonical, ready-to-sign DeviceCert SIGNING BYTES with
 * SECURE-ENCLAVE custody. The Rust crate — not the caller — stamps
 * format_version (2), transport_key_kind, key_provenance (se), and
 * issuer_key_sec1, refuses capability_pubkey == endpoint_id at the source,
 * and prefixes the per-type domain label: the out-buffer is
 * LABEL || payload_bytes, the EXACT message to sign (P-256/ECDSA over
 * SHA-256, 64-byte r||s — CryptoKit rawRepresentation). Reattach the
 * signature with pxm_assemble_cert_from_signing_bytes.
 *
 * endpoint_id        the 32-byte Ed25519 iroh EndpointId being certified
 * device_uuid        stable device identity (revocation keys on this)
 * user_id / role     the owning seat / reserved authorization field
 * chain_depth        must be 1 (verifiers reject anything else)
 * not_before/after   validity window, unix seconds, inclusive
 * capability_pubkey  the distinct future/0022 slot; NULL/0 = none
 * issuer_pub_sec1    the SIGNER'S OWN public key, 65-byte uncompressed SEC1
 *                    (CryptoKit x963Representation) — explicit self-rooting
 */
int32_t pxm_external_cert_signing_bytes_se(
    const uint8_t *endpoint_id, size_t endpoint_id_len,
    const uint8_t *device_uuid_utf8, size_t device_uuid_len,
    const uint8_t *user_id_utf8, size_t user_id_len,
    const uint8_t *role_utf8, size_t role_len,
    uint32_t chain_depth,
    uint64_t not_before_unix,
    uint64_t not_after_unix,
    const uint8_t *capability_pubkey, size_t capability_pubkey_len,
    const uint8_t *issuer_pub_sec1, size_t issuer_pub_sec1_len,
    uint8_t **out_ptr, size_t *out_len);

/* Build the canonical, ready-to-sign membership-snapshot SIGNING BYTES:
 * epoch + cert_count ENCODED DeviceCerts
 * (pxm_assemble_cert_from_signing_bytes outputs) + the authorized-relay
 * set, no revocation (deliberately absent from this ABI — an
 * externally-signed revocation list has no producer yet). The crate stamps
 * the snapshot format version (2) and the authority claim
 * (authority_pub_sec1 — the signer's own public key, as above), VALIDATES
 * every relay entry (PXM_ERR_INVALID_RELAY_ENTRY on malformed input — an
 * honest composer never emits one), force-stamps the relay role bit, and
 * prefixes the domain label. Sign the out-buffer and reattach with
 * pxm_assemble_snapshot_from_signing_bytes.
 *
 * The relay set crosses as THREE PARALLEL STRING COLUMNS of relay_count
 * elements each: names (the stable human handles), urls (canonical https),
 * regions (advisory; an EMPTY string = unspecified). Each column is a
 * (ptr-array, len-array) pair; NULL arrays are permitted only when
 * relay_count == 0. relay_count == 0 is the signed LAN-only posture.
 *
 * cert_ptrs/cert_lens must each be valid for cert_count elements; NULL is
 * permitted when cert_count == 0.
 */
int32_t pxm_external_snapshot_signing_bytes(
    uint64_t epoch,
    const uint8_t *const *cert_ptrs, const size_t *cert_lens,
    size_t cert_count,
    const uint8_t *const *relay_name_ptrs, const size_t *relay_name_lens,
    const uint8_t *const *relay_url_ptrs, const size_t *relay_url_lens,
    const uint8_t *const *relay_region_ptrs, const size_t *relay_region_lens,
    size_t relay_count,
    const uint8_t *authority_pub_sec1, size_t authority_pub_sec1_len,
    uint8_t **out_ptr, size_t *out_len);

/* Assemble an ENCODED DeviceCert from the exact signing bytes
 * (pxm_external_cert_signing_bytes_se) and the 64-byte r||s signature over
 * them. The crate validates + strips the known domain label
 * (PXM_ERR_SIGNING_BYTES_LABEL on a stale or cross-typed signer output) —
 * marshaling validation, not trust: the consuming machine's verify_cert is
 * the one validator. */
int32_t pxm_assemble_cert_from_signing_bytes(
    const uint8_t *signing_bytes, size_t signing_bytes_len,
    const uint8_t *sig64, size_t sig64_len,
    uint8_t **out_ptr, size_t *out_len);

/* Assemble an ENCODED SignedSnapshot from the exact signing bytes
 * (pxm_external_snapshot_signing_bytes) and the 64-byte r||s signature over
 * them. Validates + strips the snapshot domain label, like
 * pxm_assemble_cert_from_signing_bytes. */
int32_t pxm_assemble_snapshot_from_signing_bytes(
    const uint8_t *signing_bytes, size_t signing_bytes_len,
    const uint8_t *sig64, size_t sig64_len,
    uint8_t **out_ptr, size_t *out_len);

/* Release a pxm_* out-buffer. NULL ptr is a no-op; (ptr, len) must be
 * exactly a pair a pxm_* function produced, released at most once. */
void pxm_buf_free(uint8_t *ptr, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* PROXENOS_MESH_CERT_FFI_H */
