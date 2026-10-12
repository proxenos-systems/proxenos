# future/0215 — Stale relay voucher

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** R4b

Owner: release-readiness R4b, a separate daemon fix alongside R4, authorized
2026-10-11. This is a scheduled track item, not an additional cutover or
release gate. The W2/W3 runbooks retain explicit cache clearing, including
for recovery with older binaries.

## Failure and scope

After a root switch retaining endpoint keys, a proxd without this guard
(the released 0.22.0–0.29.0 code; anchors at `6b54b1c0`) reads the old
`<state_dir>/mesh/voucher.b64` before its first relay bind
(`crates/proxenos-daemon/src/mesh.rs:128-133`). The cache reader screens only
emptiness (`entitlement.rs:96-107`). If the seat's first relay connection
presents that voucher, agora admits the member into the voucher's old-root
slot (`crates/proxenos-agora/src/access.rs:294-297`), but the seat fetches
under the new root and no new slot is created (`coord.rs:155`,
`slots.rs:520-532`). A refreshed credential does not evict an already
admitted relay actor; rebind is gated-only
(`crates/proxenos-mesh/src/supervisor.rs:1883-1890`).

That first connection carries the old voucher for certain while the
entitlement service is unreachable (R4's loopback rehearsal, step 8a). With
the new root not yet comp'd, the first refresh pass's refusal clears the
cache and drops the voucher from the relay map — the same race, not
measured. With the new root comp'd and the service reachable, step 8
measured the refresh task's first pass minting before the relay connected:
the new voucher was born into the relay actor and the seat went straight to
the new slot. A mint that lands after the old voucher was admitted does not
move the running seat (R4b's agora twin); the next restart binds the minted
voucher. So the failure is a race the seat loses for certain only while the
service is unreachable.

Phone dead-key recovery (`future/0173`) changes the phone's root and signing
records. It cannot clear a daemon's cache. Its subsequent re-pair can reach
this same failure.

## Warrant and implementation contract

Released state: the 0.22.0 close (`8a56c747`, byzantion/10.6b's recorded
fleet flip) includes the cache; the released code (0.22.0–0.29.0) still
seeds it without a root check. R4b rechecks the released bytes and current
producers before design. Consumers: seats changing root with retained
endpoint keys after phone loss, restore/re-pair or team migration.
Commitment: a startup cache check, no new wire field, config key, audit
kind or identity compatibility layer.
The cheaper manual clear remains valid for the ceremony; automatic checking
is chosen to cover future re-pairs that do not use this house runbook.

Compare the decoded cached voucher's root with the configured pinned root
before the first relay bind. Never seed a mismatched token, including if
cache removal fails. Reuse existing decoding, cache removal and refresh;
decoding establishes cache suitability only, never signature authority.
The relay remains the verifier. Preserve a matching cache across issuer
outages and retain the existing error for an unreadable pinned root.
No token contents in logs; no daemon restart or root deletion as recovery.

## Acceptance

- Reproduce old-root cache plus new root and retained endpoint keys; show
  the old relay slot admission on the unmodified code.
- After the fix, the first bind cannot use that token; a new-root voucher
  admits the seat and its coordinator fetch succeeds under the new root.
- Cover matching, absent and malformed caches, overridden root paths and
  cache-removal failure; a matching cache still works with issuer offline.
- Prove the regression discriminates before/after. Run the full affected
  crate and platform gates per the testing skill; any non-CI proof follows
  accepted-head evidence order. Close this entry only with those proofs.

Reversible code change; no migration or root-key destruction. Until it
ships, the operator must keep the documented cache clear on root switches.
