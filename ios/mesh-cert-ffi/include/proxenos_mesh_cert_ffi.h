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

#include <stdbool.h>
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
/* A relay entry failed the crate's mint-time validation: the relay set rule
 * (pxm_relay_set_input_error). byzantion/5.2. */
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

/* --- the grant surface's codes (gortyn/1.1 Chunk E; append-only) -------- */

/* A grant-record buffer did not decode as an encoded GrantRecord. */
#define PXM_ERR_BAD_GRANT_RECORD_BYTES 10
/* The structured binding fields refuse under the production codec: a
 * malformed or empty required dimension, an over-ceiling set, a bad
 * fingerprint grammar, an unknown vocabulary value, or an ambiguous
 * wildcard/set pair. Unreachable from an imported v5 request — the phone's
 * decode refuses each BY NAME before anything reaches this ABI. */
#define PXM_ERR_INVALID_BINDING 11
/* use_count is present and zero — a grant that authorizes nothing. */
#define PXM_ERR_ZERO_USE_COUNT 12
/* The validity window is empty, inverted, or exceeds the format maximum. */
#define PXM_ERR_VALIDITY_WINDOW_EXCEEDS_MAX 13
/* refresh_interval_secs is present and zero — every set stale at birth. */
#define PXM_ERR_ZERO_REFRESH_INTERVAL 14
/* The set seq exceeds the JSON-safe wire ceiling. Transport hardening only:
 * the anti-brick control is the SIGNER'S stateful last_signed_seq + 1,
 * which no ABI parameter can override; a zero seq surfaces as
 * PXM_ERR_MALFORMED_GRANT. */
#define PXM_ERR_SEQ_OUT_OF_RANGE 15
/* The record payload refuses the format's shape rules: a non-canonical
 * grant_id or UUID, an oversized binding, an empty window, a zero seq. */
#define PXM_ERR_MALFORMED_GRANT 16
/* The class/version pair is not an accepted, mint-current grant profile —
 * the class argument names nothing this shim may mint or assemble
 * (privileged-command lands here too: no codec, no builder entry point). */
#define PXM_ERR_UNSUPPORTED_GRANT_PROFILE 17
/* The set carries more records than the format ceiling. */
#define PXM_ERR_TOO_MANY_GRANT_RECORDS 18
/* Two records in one set share a grant_id. */
#define PXM_ERR_DUPLICATE_GRANT_ID 19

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

/* ------------------------------------------------------------------------
 * The grant surface (gortyn/1.1 Chunk E, ADR 0029 decision 5's rail).
 *
 * One record-builder entry point per class — the closed-per-variant custody
 * precedent; the C signatures differ structurally anyway. Every binding
 * dimension crosses STRUCTURED (scalars + parallel string columns; never
 * opaque bytes): proxenos-grants' encode_binding validates and CANONICALIZES
 * inside the call, and grant_record_signing_bytes force-stamps the format
 * version and prefixes the per-class domain label — the prost binding bytes
 * first exist INSIDE the returned signing bytes, produced by the
 * gate-covered crates from exactly the fields the approval screen rendered.
 *
 * Flag columns are uint8_t (nonzero = true). Optionals cross as
 * (has_x, value) pairs — zero is a REFUSED value, never a sentinel.
 * ---------------------------------------------------------------------- */

/* Build the canonical, ready-to-sign SSH-ADMISSION grant-record SIGNING
 * BYTES (v1 profile). dialer_uuid_* and target_service_* are string columns
 * of their declared counts. Sign the out-buffer (P-256/ECDSA, 64-byte r||s)
 * and reattach with pxm_assemble_grant_record_v1(class = 1). */
int32_t pxm_grant_record_signing_bytes_ssh_admission_v1(
    const uint8_t *grant_id_utf8, size_t grant_id_len,
    const uint8_t *subject_user_utf8, size_t subject_user_len,
    const uint8_t *seat_device_uuid_utf8, size_t seat_device_uuid_len,
    uint64_t not_before_unix,
    uint64_t expires_at_unix,
    bool has_use_count, uint32_t use_count,
    bool human_in_loop,
    const uint8_t *const *dialer_uuid_ptrs, const size_t *dialer_uuid_lens,
    size_t dialer_count,
    const uint8_t *const *target_service_ptrs,
    const size_t *target_service_lens,
    size_t target_service_count,
    uint8_t **out_ptr, size_t *out_len);

/* Build the canonical, ready-to-sign SSH-SIGNING grant-record SIGNING BYTES
 * (v1 profile). All ten binding dimensions cross structured — four scalar
 * flags and six string columns, one per wire tag; the wildcard/set
 * exclusivity rules are enforced by the production codec inside the call
 * (PXM_ERR_INVALID_BINDING on any violation). Reattach with
 * pxm_assemble_grant_record_v1(class = 2). */
int32_t pxm_grant_record_signing_bytes_ssh_signing_v1(
    const uint8_t *grant_id_utf8, size_t grant_id_len,
    const uint8_t *subject_user_utf8, size_t subject_user_len,
    const uint8_t *seat_device_uuid_utf8, size_t seat_device_uuid_len,
    uint64_t not_before_unix,
    uint64_t expires_at_unix,
    bool has_use_count, uint32_t use_count,
    bool human_in_loop,
    bool allow_self_requester,
    const uint8_t *const *requester_uuid_ptrs,
    const size_t *requester_uuid_lens,
    size_t requester_count,
    const uint8_t *const *key_fingerprint_ptrs,
    const size_t *key_fingerprint_lens,
    size_t key_fingerprint_count,
    const uint8_t *const *kind_ptrs, const size_t *kind_lens,
    size_t kind_count,
    bool any_user,
    const uint8_t *const *user_ptrs, const size_t *user_lens,
    size_t user_count,
    bool any_destination,
    const uint8_t *const *dest_hostkey_fingerprint_ptrs,
    const size_t *dest_hostkey_fingerprint_lens,
    size_t dest_hostkey_fingerprint_count,
    bool allow_unbound_destination,
    const uint8_t *const *sshsig_namespace_ptrs,
    const size_t *sshsig_namespace_lens,
    size_t sshsig_namespace_count,
    uint8_t **out_ptr, size_t *out_len);

/* Build the canonical, ready-to-sign INFERENCE-EGRESS grant-record SIGNING
 * BYTES (v1 profile). Provider scopes cross as SCOPE-LEVEL COLUMNS of
 * scope_count elements (provider strings; any_endpoint_host flags;
 * endpoint-host strings, empty when the flag is set; any_model flags;
 * per-scope model counts) plus ONE FLATTENED model column of model_total
 * strings consumed left-to-right by the per-scope counts — the counts must
 * sum to model_total exactly (PXM_ERR_INVALID_ARGUMENT otherwise, before
 * any crate call). Reattach with pxm_assemble_grant_record_v1(class = 3). */
int32_t pxm_grant_record_signing_bytes_inference_egress_v1(
    const uint8_t *grant_id_utf8, size_t grant_id_len,
    const uint8_t *subject_user_utf8, size_t subject_user_len,
    const uint8_t *seat_device_uuid_utf8, size_t seat_device_uuid_len,
    uint64_t not_before_unix,
    uint64_t expires_at_unix,
    bool has_use_count, uint32_t use_count,
    bool human_in_loop,
    const uint8_t *const *scope_provider_ptrs,
    const size_t *scope_provider_lens,
    const uint8_t *scope_any_endpoint_host_flags,
    const uint8_t *const *scope_endpoint_host_ptrs,
    const size_t *scope_endpoint_host_lens,
    const uint8_t *scope_any_model_flags,
    const size_t *scope_model_counts,
    size_t scope_count,
    const uint8_t *const *model_ptrs, const size_t *model_lens,
    size_t model_total,
    bool any_request_class,
    const uint8_t *const *request_class_ptrs,
    const size_t *request_class_lens,
    size_t request_class_count,
    uint8_t **out_ptr, size_t *out_len);

/* Assemble an ENCODED GrantRecord from the exact signing bytes (one of the
 * three builders above) and the 64-byte r||s signature. class is the wire
 * discriminant (1 = ssh-admission, 2 = ssh-signing, 3 = inference-egress);
 * the resolved v1 profile's label is validated and stripped
 * (PXM_ERR_SIGNING_BYTES_LABEL on a stale or cross-typed signer output).
 * Marshaling validation, not trust: verify_grant_set on the consuming seat
 * is the one validator. */
int32_t pxm_assemble_grant_record_v1(
    uint32_t grant_class,
    const uint8_t *signing_bytes, size_t signing_bytes_len,
    const uint8_t *sig64, size_t sig64_len,
    uint8_t **out_ptr, size_t *out_len);

/* Build the canonical, ready-to-sign GRANT-SET SIGNING BYTES over
 * record_count ENCODED GrantRecords (pxm_assemble_grant_record_v1 outputs).
 * The crate stamps the set format version and the authority claim
 * (root_pub_sec1 — the signer's own public key), enforces the seq wire
 * range, the record ceiling, grant-id uniqueness, and the refresh-cadence
 * rule, and prefixes the set domain label.
 *
 * THERE IS NO SCOPE PARAMETER, DELIBERATELY: one set per fleet is the
 * composed default (ratified at the Chunk D spike close), so a seat-scoped
 * set is structurally inexpressible through this ABI — a scoped builder is
 * a future NEW entry point, never a parameter here.
 *
 * seq is the SIGNER'S last_signed_seq + 1 from its own baseline — the
 * stateful anti-brick rule lives with the caller's baseline arithmetic; the
 * crate's wire-range check backs it, never replaces it. */
int32_t pxm_grant_set_signing_bytes_v1(
    uint64_t seq,
    uint64_t issued_at_unix,
    bool has_refresh_interval, uint64_t refresh_interval_secs,
    const uint8_t *const *record_ptrs, const size_t *record_lens,
    size_t record_count,
    const uint8_t *root_pub_sec1, size_t root_pub_sec1_len,
    uint8_t **out_ptr, size_t *out_len);

/* Assemble an ENCODED GrantSet from the exact signing bytes
 * (pxm_grant_set_signing_bytes_v1) and the 64-byte r||s signature over
 * them. Validates + strips the set domain label — verify_grant_set on the
 * consuming seat is the one validator. */
int32_t pxm_assemble_grant_set_v1(
    const uint8_t *signing_bytes, size_t signing_bytes_len,
    const uint8_t *sig64, size_t sig64_len,
    uint8_t **out_ptr, size_t *out_len);

/* Check a relay set against the crate's mint rule
 * (proxenos_mesh_cert::relay_set_input_errors, the ONE rule every door
 * applies), as three parallel string columns like
 * pxm_external_snapshot_signing_bytes's. The request decode calls this
 * before the approval screen. On PXM_OK *out_position is the first refused
 * entry's 1-based position and the out-buffer the crate's reason as UTF-8,
 * which never carries an entry's text; when the set passes, *out_position is
 * 0 and the buffer EMPTY. Release the buffer with pxm_buf_free either way.
 * PXM_ERR_INVALID_ARGUMENT (out params untouched): a NULL pointer, out
 * params that overlap (they must be three distinct objects), or a string
 * that is not UTF-8. The overlap check compares addresses only: one object
 * mapped at two addresses is not detected and breaks this contract. An
 * empty region string = unspecified. */
int32_t pxm_relay_set_input_error(
    const uint8_t *const *relay_name_ptrs, const size_t *relay_name_lens,
    const uint8_t *const *relay_url_ptrs, const size_t *relay_url_lens,
    const uint8_t *const *relay_region_ptrs, const size_t *relay_region_lens,
    size_t relay_count,
    size_t *out_position,
    uint8_t **out_ptr, size_t *out_len);

/* Release a pxm_* out-buffer. NULL ptr is a no-op; (ptr, len) must be
 * exactly a pair a pxm_* function produced, released at most once. */
void pxm_buf_free(uint8_t *ptr, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* PROXENOS_MESH_CERT_FFI_H */
