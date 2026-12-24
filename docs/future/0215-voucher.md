# future/0215 — Stale relay voucher

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Blocking:** R4b
> **Resolved:** release-readiness/R4b (2026-10-11) — `MeshSupervisor::start` judges the cached
> voucher once against the pinned root and presents it only if it names that root; the daemon
> removes a cached voucher it read and did not present. PR #585; see the close at the end.

Owner: release-readiness R4b, a separate daemon fix alongside R4, authorized
2026-10-11. This is a scheduled track item, not an additional cutover or
release gate. The W2/W3 runbooks retain explicit cache clearing, including
for recovery with older binaries.

## Failure and scope

After a root switch retaining endpoint keys, a proxd without this guard
(the released 0.22.0–0.29.0 code; anchors at `6b54b1c0`) reads the old
`<state_dir>/mesh/voucher.b64` before its first relay bind
(`crates/proxenos-daemon/src/mesh.rs:128-133`). The cache reader screens only
emptiness (`entitlement.rs:96-107`). Agora seats a relay connection in the
slot of the voucher's root and admits a member of that snapshot
(`crates/proxenos-agora/src/access.rs:294-297`); the coordinator resolves
the seat's fetch by its pinned root and never creates a slot
(`coord.rs:155`, `slots.rs:520-532`). A live relay actor never re-presents
a swapped credential (the agora twin's tripwire
`a_live_relay_auth_swap_never_re_authenticates`); the endpoint rebind is
gated-only (`crates/proxenos-mesh/src/supervisor.rs:1883-1890`).

Measured on loopback (R4's rehearsal, step 8): with the entitlement service
unreachable, a seat restarted on the new root with the old voucher was
admitted in the old root's slot (8a); with the new root comp'd and the
service reachable, the boot refresh minted the new voucher before the relay
connected, and the seat was admitted in the new root's slot (8b). R4b's
repro on the unmodified code (a scratch run, not committed): once a seat was
admitted on the old voucher, a new-root voucher installed through
`RelayAuthClient::set` opened no new-root slot within 20 s, and the old
root's slot kept the connection. Not measured: the new root not yet comp'd;
what such a seat can reach while another seat has already opened the new
root's slot; and the gated rebind after the old voucher expires.

*2026-11-06: the 8a and 8b above were measured before R4b reached the
rehearsal's tree (the rehearsal entered beta at `81143ba8`, R4b at
`119917af`). R4's rehearsal step 8 now asserts R4b's outcome
(`owed/release-readiness/t1/03`), so on a later tree it refutes, by design,
the 8a stated here.*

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

## release-readiness/R4b (2026-10-11): resolved

**Shipped (PR #585).** `MeshSupervisor::start` takes the cached voucher once
and judges it ONCE, against the root bytes it pinned
(`proxenos_mesh::CachedVoucher::of`: decode-only byte equality of the trimmed
payload's root; Absent / Kept / OtherRoot / Undecodable), logging the one WARN
that names why a voucher is withheld. Only `Kept` rides the first bind and
seeds `relay_auth`. The daemon acts on that judgment
(`MeshSupervisor::voucher_judgment`, ONE value: the verdict, the token judged
when it was withheld, and the pinned root) in
`entitlement::settle_cached_voucher`, removing a cached voucher it did not
present only while the file still holds exactly the token judged, and its
refresh task fetches for the root the supervisor pinned, never a second read.

**Policies.** A matching cache is presented and kept, and works with the
issuer offline (the relay verifies offline). Another root's: not presented,
removed. An undecodable one: not presented, removed — the operator's ruling
(2026-10-11), reaffirmed the same night when the PR's review asked to keep it.
Removal is by identity with the token judged: a cache rewritten since start is
left in place for the next start to judge. A cache file that is empty,
whitespace-only or not UTF-8 reads as no voucher at all: nothing is presented
and settling leaves the file in place (a later mint overwrites it). A failed
removal warns and presents nothing (that WARN has a test on Windows only,
`a_withheld_cache_that_cannot_be_removed_is_named`:
[`0216`](0216-the-voucher-caches-failed-removal-warn-has-no-privilege-free-test.md));
every start judges again. An unreadable pinned root still fails startup with
`MeshStartError::RootPub`. An overridden `root_pub_path` is the one path
`start` reads. Expiry is not screened; the live `RelayAuthClient::set` path,
reconnects and rebind triggers are unchanged. The root-switch runbooks keep
their manual clear (W2/W3, rollback, older binaries).

**Deviation.** The contract's "reuse existing decoding, cache removal and
refresh" holds, but the judgment moved from a daemon-side read into `start`,
and the refresh task takes the supervisor's judgment, root included, instead
of re-reading the file (the review's two-authorities finding). No wire field,
config key or audit kind; the new public surface is `CachedVoucher`,
`VoucherJudgment` and `MeshSupervisor::voucher_judgment`.

**Proofs.**
- Repro on the unmodified code (`6b54b1c0`): the agora twin's discriminating
  arm failed at its first assertion — the relay's first decision for the seat
  was `allow` into the OLD root's slot.
- CI on the accepted head `ab546e2e` (every lane green): in the agora `coord`
  binary, `a_root_switch_never_presents_the_old_roots_cached_voucher` (the
  first bind is not admitted into the old slot; the new-root voucher admits
  the seat into a new slot; the seat's coordinator fetch under the new root
  binds it), `a_root_switch_with_an_immediate_refresh_reaches_the_new_slot`
  and
  `a_matching_cached_voucher_rides_the_first_bind_with_the_issuer_offline`;
  in proxenos-mesh, `start_seeds_a_cached_voucher_only_for_the_pinned_root`
  (the root-read error included) and the `root_screen` table and proptests;
  in proxd, `settling_follows_the_supervisors_verdict`,
  `a_cache_rewritten_since_start_is_left_in_place`,
  `the_refresh_task_settles_the_cache_from_the_supervisors_verdict` (the
  empty and non-UTF-8 caches included),
  `an_unreadable_cache_path_is_left_in_place_and_holds_nothing` and
  `an_overridden_root_path_resolves_and_the_cache_passes_through_raw`.
- Discrimination on `ab546e2e`, collected after every lane accepted it
  (panoptest `discriminate`, each `met` with evidence strong and every
  selected test failing, files restored byte-identical): the guard removed
  (`start` presents a withheld token) fails the twin's discriminating arm
  and `start_seeds_…`; a verdict that is never `Kept` fails the
  matching-cache twin, `start_seeds_…` and the `root_screen` table; a daemon
  that never removes fails both settle tests; a judgment whose verdict is
  not the one that seeded the bind fails `start_seeds_…` and the
  refresh-task settle test; removal without the identity check fails
  `a_cache_rewritten_since_start_is_left_in_place`; a judgment that does not
  trim fails the `root_screen` table and its arbitrary-string property. (The
  first four were first collected on `73eb312c`, before the review's last
  round reshaped the judgment.)
