# future/0120 — mesh membership is time-blind between snapshot installs

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** Not blocking. A member cert's `not_after_unix` is judged ONCE,
> when a snapshot installs: `AuthorizedSet::from_snapshot` takes `now_unix` and
> an individually-expired cert simply never enters the set. After that the
> membership predicates are time-blind — `AuthorizedSet::contains`,
> `endpoint_of` and `sole_device_uuid_of` take no clock, the supervisor's
> membership sweep asks only "did this peer leave the set", and
> `not_after_of`'s one consumer is the seat's OWN aging warning
> (`GrantPlane::seat_cert_not_after`). So a member whose cert lapses while the
> daemon runs stays authorized until a newer snapshot installs or the daemon
> restarts — and a path attacker who can delay snapshot delivery (coordinator
> fetch and push ride the mesh) can hold a DETACHED seat's authorization open
> the same way, bounded only by grant TTLs and the 90-day set staleness
> ceiling. Surfaced 2026-09-17 by the gortyn/phase-4 threat-model review
> (relay lens) and verified against the tree at `6e468555`.
> **Resolved:** release-readiness, a872dd2d, c8d42a05 and 0c33ab60 (2026-11-29), and 91809efd, e02de1da, 9bc3be38, ebe55212 and 390b4918 (2026-11-30) —
> membership is judged at the seat's clock: `AuthorizedSet::contains_at` (in until the end of the
> cert's `not_after_unix` second, no skew tolerance, rr-k1-lapse-handling-1) backs the transport
> gate and its early refusal, the supervisor's sweep, dial targets, redials, the coordinator
> reconcile, the registration and agent re-checks, and the grant plane's `peer_is_member`; since
> 91809efd (rr-891-review2-1) also the grant plane's proof of the seat's own membership, so a seat
> whose own cert has lapsed denies `subject_seat_not_member`, and the capability envelope's clauses 2
> and 4, so a lapsed issuer is refused `unknown_issuer` and a seat whose own cert has lapsed refuses
> every envelope addressed to it that reaches clause 4 `audience_mismatch`; the sweep judges at its tick's own instant, and
> a member that lapses again in one epoch after a backward clock step is reported again; a lapsed
> member's connections close revoked (2); each lapse is a WARN, and every other member's lapse is
> one ERROR naming the remedy; deviations: agora's relay access control and slot checks are
> unchanged (single-mesh agora's new coordinator handshake does judge at the clock, through the
> transport hook it shares with the seat), and so are the
> directory checks of a seat's embedded coordinator, which share agora's code (the operator's
> pick; both owed release-readiness/t13/111), no warning comes before a lapse (owed release-readiness/t13/110), the
> mesh-status read's membership flag stays advisory and time-blind, and after a whole-fleet lapse no
> mesh path delivers a member list, so the new one installs from each seat's snapshot file; pins, at
> a872dd2d against the controls 20261129-054429Z-56447-000000, 20261129-054456Z-57402-000000 and
> 20261129-054511Z-58047-000000 (VIOLATED, clean): `contains_at_ends_a_member_at_its_own_expiry` and
> its proptest twin `contains_at_is_contains_within_the_cert` (splice S1, `contains_at` without the
> clock: 20261129-054523Z-58478-000000 MET, 3 selected / 3 failed, with the grant-plane pin),
> `the_single_mesh_view_refuses_a_member_whose_cert_lapsed_after_the_install` (S3:
> 20261129-054551Z-60842-000000 MET, 1 / 1; S1: 20261129-054539Z-59479-000000 MET, 1 / 1),
> `the_sweep_closes_a_member_whose_cert_lapsed_since_the_install` (S2: 20261129-054546Z-60348-000000
> MET, 2 / 1; S1, with the lapsed-members table: 20261129-054541Z-59877-000000 MET, 2 / 2),
> `peer_is_member_ends_a_dialer_at_its_cert_expiry` (S4: 20261129-054555Z-61300-000000 MET, 3 / 1),
> and the ERROR's wording at c8d42a05 by `lapsed_members_names_each_lapse_and_the_whole_fleet_lapse`
> (U1: 20261129-063438Z-28310-000000 MET, 1 / 1; control 20261129-063430Z-27853-000000); the
> proptest twin moved at 0c33ab60 to crates/proxenos-mesh-cert/tests/membership_clock_proptest.rs
> (same name, assertions and cases), its seed beside it at 46065f2e, and was proved again at c078fc44
> against the control 20261129-215001Z-5197-000000 (VIOLATED, 1 selected / 0 failed): S1
> 20261129-215028Z-6311-000000 MET, 1 / 1 (the a872dd2d run above stays its first proof); and at 05c1443b
> against the controls 20261130-081237Z-23557-000000 (4 selected / 0 failed) and
> 20261130-081246Z-24325-000000 (3 / 0, `--features mesh`), both VIOLATED and clean, one splice and one
> pin per run, each MET, 1 selected / 1 failed: `a_lapsed_issuer_is_refused_unknown_issuer_at_the_verifiers_clock`
> (clause 2 without the clock: 20261130-081724Z-45979-000000),
> `a_verifier_whose_own_cert_lapsed_refuses_audience_mismatch_at_its_clock` (clause 4 without the clock:
> 20261130-081812Z-50041-000000), `the_seats_own_lapse_denies_subject_seat_not_member_at_the_clock` (the
> seat proof without `contains_at`: 20261130-081911Z-56844-000000),
> `the_tick_sweeps_at_its_own_instant_not_a_second_clock_read` (the sweep reading the wall clock again:
> 20261130-082047Z-62318-000000), `a_second_lapse_in_one_epoch_is_reported_again` (the member and fleet
> resets removed: 20261130-082124Z-63949-000000; the own-lapse reset alone: 20261130-082140Z-65073-000000),
> and `low_order_capability_key_cannot_be_forged_under`, whose hand-built set now carries an in-window
> expiry so clause 2's clock does not refuse its issuer first (`verify_strict` made the permissive
> check: 20261130-082156Z-65955-000000).
> Since e02de1da and 9bc3be38 (rr-891-delta1-1), a seat that is not a member at its own clock (its cert
> lapsed, or the installed set no longer binds it) labels the closes its grant and agent clauses and the
> record-time re-check make `revoked`, not `grant-revoked` (at ssh grant enforcement `audit` the ssh
> handler retains every connection, so the grant clause closes nothing); it closes nothing the sweep did
> not close before, and the seat's proof of its own membership reads its own record's expiry; pinned at
> 9bc3be38
> against the controls 20261130-180927Z-76139-000000 (2 selected / 0 failed, `--features mesh`) and
> 20261130-181012Z-77272-000000 (1 / 0), both VIOLATED and clean, one splice per run, each MET, 1
> selected / 1 failed: `a_seat_that_is_not_a_member_closes_its_covered_conns_revoked` (the grant
> clause's label: 20261130-181023Z-77930-000000; the agent clause's: 20261130-181050Z-78801-000000; the
> record-time re-check's seat: 20261130-181108Z-79468-000000; the removal case, grant and agent:
> 20261130-181140Z-80291-000000 and 20261130-181156Z-81036-000000; the label forced on a member seat:
> 20261130-181212Z-81632-000000) and `the_seats_own_lapse_denies_subject_seat_not_member_at_the_clock`
> (the seat proof without its clock, re-cut: 20261130-181228Z-82220-000000). A verifier whose own
> certificate has lapsed records each refused envelope that reaches clause 4 as `audience_mismatch` with the presenting peer's
> endpoint and the claimed issuer, and nothing in the row says the cause is the verifier's own lapse (a
> stated limitation; no reason string is added). A peer closed `revoked` by a seat cannot tell from the
> reason alone whether its own membership or the closing seat's ended; a lapse is named in each side's
> lapse report, a removal in none.
> Since ebe55212 (rr-891-delta2-1), one instant decides a sweep and the record-time re-check: the ssh and
> agent retention handlers judge at the instant they are passed and read no clock of their own, and the
> peer's membership, this seat's own membership and every close label are judged at that instant, from
> the set the handler reads. Pinned at ebe55212 against the control
> 20261130-205107Z-18927-000000 (VIOLATED and clean, 4 selected / 0 failed, `--features mesh`), one
> splice per run, each MET, 1 selected / 1 failed:
> `a_seat_that_is_not_a_member_closes_its_covered_conns_revoked` (the six splices above, re-cut: the
> grant clause's label 20261130-205125Z-22468-000000; the agent clause's 20261130-205143Z-26946-000000;
> the record-time re-check's seat 20261130-205200Z-27524-000000; the removal case, grant and agent,
> 20261130-205215Z-28191-000000 and 20261130-205245Z-35738-000000; the label forced on a member seat
> 20261130-205259Z-36274-000000), `the_sweep_asks_both_handlers_and_labels_at_its_given_instant` (at the
> wall clock: the ssh handler's instant 20261130-205314Z-38535-000000; the agent handler's
> 20261130-205329Z-44306-000000; the grant clause's own membership 20261130-205344Z-44885-000000; the
> agent clause's 20261130-205358Z-45546-000000) and
> `the_record_time_recheck_asks_and_labels_at_its_given_instant` (at the wall clock: the re-check's own
> membership 20261130-205413Z-46117-000000; its handler call 20261130-205427Z-46609-000000; its peer's
> membership 20261130-205441Z-47104-000000); the seat proof's clock pin stands from 9bc3be38
> (20261130-181228Z-82220-000000; crates/proxenos-grants unchanged since).
> Since 390b4918 (rr-891-delta3-1), the agent clause's label function derives this seat's own membership
> itself, from the set and the instant it is given, at both of its callers. Pinned at 390b4918 against
> the controls 20261201-052805Z-5067-000000 (4 selected / 0 failed, `--features mesh`) and
> 20261201-052821Z-5513-000000 (1 / 0), both VIOLATED and clean, one splice per run, each MET,
> 1 selected / 1 failed: the own term dropped,
> `the_lapse_attribution_holds_at_its_boundaries_and_at_the_handlers_instant`
> 20261201-052829Z-5818-000000 and `a_seat_that_is_not_a_member_closes_its_covered_conns_revoked`
> 20261201-052838Z-6230-000000; the own term judged at the wall clock,
> `the_sweep_asks_both_handlers_and_labels_at_its_given_instant` 20261201-052848Z-6622-000000 and
> `the_record_time_recheck_asks_and_labels_at_its_given_instant` 20261201-052857Z-7031-000000.
> `an_expired_record_retains_nothing_without_any_install` judges at the record's last live second and at
> its end, with no wall-clock wait; its two splices, each MET, 1 selected / 1 failed: the window's end
> term dropped 20261201-052907Z-7444-000000; the end made inclusive 20261201-052923Z-7985-000000.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (locked decisions 3 and 7; P4-13),
> [the phase-4 threat-model review](../prds/gortyn/phase-4-threat-model-review.md)
> (operator ruling 3), [ADR 0019](../decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
> (the snapshot format), [ADR 0012](../decisions/0012-zero-knowledge-boundary.md)
> (the relay sees and can delay, never forge).

## What phase 4 does about it, and what it leaves

`proxenos/agent/1` closes the gap for itself: the key-holding seat refuses a
requester whose cert, per the request's own membership snapshot, has expired
(`peer_not_member`), at open and per request — an offline check on the seat's
own clock that no path attacker can influence. That makes a member cert's
expiry a hard upper bound on admitting NEW requests while a detach is
delayed. It also bounds, one sweep tick late, the COMPLETION of a request
admitted before expiry. The tenant's retention predicate resolves the
requester through the same expiry check (`KernelAgentHandler::retains_key`
calls `resolve`, which compares `not_after_of` with the clock), so once the
cert lapses a connection that recorded a key retains nothing, and the
every-tick sweep closes it. A pending sign always has a recorded key, because
the key is recorded before any upstream contact (decision 7). The bound is
expiry plus at most one poll tick: nothing wakes the sweep at the expiry
instant, which is decision 7's residual (iii). A connection with no recorded
key (identities only) is not swept for this reason, and its next request is
refused `peer_not_member`. The PRD's other in-flight residuals still apply.
*Corrected 2026-09-23 (the gortyn/4.6 whole-branch review, F-15).* This
paragraph said retention "does not re-check the requester's cert expiry", so
completion was unbounded. That was wrong in the safe direction. What the
review did find is the close's LABEL. The agent clause closed such a
connection `grant-revoked`, which ruling 2 reserves for omission, whereas
ruling 3 classes an expiry as membership (`revoked`). The code fix is the
review's F-15.
*Corrected 2026-12-16 (coordinator-roles part 1,
`rr-coord-roles-refusal-log-1`).* The mesh layer now refuses a lapsed
requester before the agent handler is asked, at open and per request. It gets
no answer in place of `peer_not_member`, and no refusal row is written: the
daemon's log has one WARN per connection. The bound on new requests is
unchanged: the cert's expiry, on the seat's own clock.

Every OTHER consumer of membership keeps the time-blind behaviour:
the membership gate at connection accept (and its symmetric dial-side twin),
the epoch sweep, `proxenos/ssh/1` admission (`peer_is_member` in the shared
verify path), and the envelope-gated `a2a` and `inference` planes (whose
envelopes carry their own short TTL, which bounds them differently).

## The shape of a fix

One time-aware predicate, applied where membership is judged rather than per
tenant: the accept gate and the sweep treat a member whose `not_after_unix`
has passed as having left the set (close code and `GoneReason` as for a
revocation — or a distinct observation-based reason, since "expired" and
"revoked" call for different operator actions), and `peer_is_member` in
`proxenos-grants` takes the clock it is already handed. Verifier policy stays
strictness-only, so this is a tightening the policy rule permits.

Two things to settle before building it: a fleet whose certs all lapse at once
(the October re-mint is exactly this shape) must fail LOUDLY rather than as a
silent partition — the aging warning is the existing instrument and
[`future/0116`](0116-aging-band-warning-names-only-the-set-age.md) is its known
gap; and the seat's own clock becomes a liveness dependency for every
connection, so clock skew needs a stated tolerance.

## Triggers

A second tenant whose authority is a standing grant rather than a short-lived
envelope; coordinator carriage of grant sets
([`future/0102`](0102-grant-set-coordinator-carriage.md)), which would put
grant-set OMISSION on the attacker's path too; or any deployment whose relays
are not the operator's own.

*2026-12-27:* future/0102 was built otherwise: no coordinator carries a grant set. Sets
also travel from seat to seat now, so an attacker on the path can delay that way; the
file way stays.
