/* SPDX-License-Identifier: AGPL-3.0-only
 * Copyright 2026 Proxenos Systems PBC
 *
 * proxenos_mesh_cert_ffi.h — the byzantion/1.5 C ABI over proxenos-mesh-cert's
 * external-signer mint API. Marshaling only: every stamp, guard, and
 * verification lives in the gate-covered Rust crate; the platform layer
 * (Swift/SE now, Kotlin later) contributes exactly a P-256 signature.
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
 * - On PXM_OK, *out_ptr/*out_len describe a shim-owned buffer the caller
 *   MUST release with pxm_buf_free exactly once. On any error, the out
 *   parameters are untouched.
 */

#ifndef PROXENOS_MESH_CERT_FFI_H
#define PROXENOS_MESH_CERT_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Status codes. */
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

/* Build the canonical, ready-to-sign DeviceCert payload bytes with
 * SECURE-ENCLAVE custody. The Rust crate — not the caller — stamps
 * format_version, transport_key_kind, key_provenance (se), and
 * issuer_key_sec1, and refuses capability_pubkey == endpoint_id at the
 * source.
 *
 * endpoint_id        the 32-byte Ed25519 iroh EndpointId being certified
 * device_uuid        stable device identity (revocation keys on this)
 * user_id / role     the owning seat / reserved authorization field
 * chain_depth        must be 1 (v1 verifiers reject anything else)
 * not_before/after   validity window, unix seconds, inclusive
 * capability_pubkey  the distinct future/0022 slot; NULL/0 = none
 * issuer_pub_sec1    the SIGNER'S OWN public key, 65-byte uncompressed SEC1
 *                    (CryptoKit x963Representation) — explicit self-rooting
 *
 * The out-buffer is the EXACT message to sign: P-256/ECDSA over SHA-256,
 * producing a 64-byte r||s signature (CryptoKit rawRepresentation).
 * Reattach it with pxm_assemble_cert.
 */
int32_t pxm_external_cert_payload_bytes_se(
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

/* Build the canonical, ready-to-sign membership-snapshot payload bytes:
 * epoch + cert_count ENCODED DeviceCerts (pxm_assemble_cert outputs), no
 * revocation (deliberately absent from this ABI — an externally-signed
 * revocation list has no producer yet). The crate stamps the snapshot
 * format version and the authority claim (authority_pub_sec1 — the
 * signer's own public key, as above). Sign the out-buffer and reattach
 * with pxm_assemble_snapshot.
 *
 * cert_ptrs/cert_lens must each be valid for cert_count elements; NULL is
 * permitted when cert_count == 0.
 */
int32_t pxm_external_snapshot_payload_bytes(
    uint64_t epoch,
    const uint8_t *const *cert_ptrs, const size_t *cert_lens,
    size_t cert_count,
    const uint8_t *authority_pub_sec1, size_t authority_pub_sec1_len,
    uint8_t **out_ptr, size_t *out_len);

/* Assemble an ENCODED DeviceCert from the exact payload bytes and the
 * 64-byte r||s signature over them. Pure marshaling — deliberately NO
 * validation (the consuming machine's verify_cert is the one validator). */
int32_t pxm_assemble_cert(
    const uint8_t *payload, size_t payload_len,
    const uint8_t *sig64, size_t sig64_len,
    uint8_t **out_ptr, size_t *out_len);

/* Assemble an ENCODED SignedSnapshot from the exact payload bytes and the
 * 64-byte r||s signature over them. Pure marshaling, like
 * pxm_assemble_cert. */
int32_t pxm_assemble_snapshot(
    const uint8_t *payload, size_t payload_len,
    const uint8_t *sig64, size_t sig64_len,
    uint8_t **out_ptr, size_t *out_len);

/* Release a pxm_* out-buffer. NULL ptr is a no-op; (ptr, len) must be
 * exactly a pair a pxm_* function produced, released at most once. */
void pxm_buf_free(uint8_t *ptr, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* PROXENOS_MESH_CERT_FFI_H */
