# owed/release-readiness/t13/92 — A revoked static coordinator keeps its live connection until the seat restarts

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Fixed before the first public production release (a gate); the aim is a fix while
> the testing releases are still running (a goal, not a gate) (the operator's ruling
> rr-t13-92-blocking-1, 2026-11-14). The arbiter's reading: the beta and outside testers are not
> held on it.
> **Filed:** 2026-11-15 — proxenos-cf, on rr-arbiter-session's direction (from the
> coordinator-roles design's first read) and the operator's ruling rr-t13-92-blocking-1; number
> assigned by proxenos-cf
> **Fixed:** 4fe8d6e9, c8d42a05, 0c33ab60, 951695a8, 5fded34a, c078fc44, b1e4eb32 and 7ab7ea20 (2026-11-29), and
> 91809efd (2026-11-30) —
> shipped:
> each coordinator client, static or derived, checks before every dial and every request that its
> coordinator is a member at this instant (crates/proxenos-mesh/src/coordinator.rs, `Gate`); a
> removed coordinator's session closes revoked (2) before any further request and the client parks
> until a later member list names it; a derived client the seat cancels for non-membership closes
> revoked too (951695a8); a cancel ends a session even while a request waits on an answer
> (5fded34a); a session held in a read, a request's answer or a Notify stream, re-checks the gate
> once per poll interval and closes with the refusal's own code (c078fc44), so a static client,
> which nothing cancels, is closed within one poll interval of its coordinator's removal; a
> live session whose selected path transits a relay outside the ceiling closes relay-deauthorized
> (5) and redials, with a wait that grows after each such close to 60 s plus up to 15 s of jitter
> (0c33ab60), decided by the refusal that closed the session, never a fresh read of the path or
> the ceiling (b1e4eb32), and a session a refusal closed is not closed a second time when shutdown
> lands at the same moment (91809efd); a directory listing from a non-member is dropped, and a non-member static
> coordinator's session and directory slice are pruned (rr-k1-coordinator-gate-1); deviations: a
> valid newer member list that a removed coordinator already had in flight at the install still
> installs, since every source feeds the one install gate, which judges the list against the seat's
> own pinned root, and the seat sends that coordinator nothing after the install; the live-path
> relay check is pinned with a stub's path report, and a live connection through a dropped relay was
> NOT run (a hermetic relay needs a certificate the rig cannot make); after a whole-fleet
> certificate lapse no mesh path delivers a member list (`future/0120`); a coordinator that stays a
> member and never answers still stalls that client's polling, with no time bound (owed
> release-readiness/t13/116); the relay check reads the connection's path from the session's first
> request, right after connect, and what that path reads then was never measured (owed
> release-readiness/t13/118); pins, proved at 4fe8d6e9
> against the control 20261129-062659Z-71620-000000 (VIOLATED, 5 selected / 0 failed; a first
> control run recorded dirty from an untracked file):
> `a_static_coordinator_a_snapshot_removes_gets_no_request_and_is_closed_revoked` and
> `a_coordinator_removed_mid_session_gets_no_request_and_is_not_redialed` (splice T1, the
> per-request membership check removed: 20261129-062227Z-41848-000000 MET, 5 selected / 2 failed),
> `a_parked_coordinator_client_dials_again_once_its_target_is_a_member` (T2, the park returning:
> 20261129-062252Z-42869-000000 MET, 5 / 1; T6, the park's own check removed:
> 20261129-062338Z-45664-000000 MET, 1 / 1),
> `a_coordinator_session_on_a_relay_outside_the_ceiling_closes_relay_deauthorized` (T3:
> 20261129-062301Z-43467-000000 MET, 5 / 1), and
> `a_removed_static_coordinators_listing_adds_nothing_and_its_slice_is_pruned` (T4, the listing drop
> removed: 20261129-062310Z-43956-000000 MET, 5 / 1; T5, the prune removed:
> 20261129-062319Z-44532-000000 MET, 5 / 1); and at c078fc44 against the control
> 20261129-215015Z-5782-000000 (VIOLATED, 5 selected / 0 failed), one splice and one pin per run,
> each MET, 1 selected / 1 failed:
> `a_coordinator_only_reachable_over_a_dropped_relay_is_redialed_with_a_growing_backoff` (B, the
> wait reset after a relay-deauthorized close: 20261129-215121Z-8569-000000),
> `a_derived_client_cancelled_for_non_membership_closes_revoked` (R1, every cancel closing shutdown:
> 20261129-215139Z-9318-000000),
> `a_coordinator_request_that_is_never_answered_does_not_outlive_the_cancel` (R5, the cancel racing
> only the pass's branch futures: 20261129-215230Z-11406-000000), and
> `a_static_coordinator_that_never_answers_a_fetch_is_closed_at_the_next_recheck` and
> `a_static_coordinator_that_never_finishes_a_notify_is_closed_at_the_next_recheck` (P4, the re-check
> removed: 20261129-215304Z-13382-000000 and 20261129-215319Z-14317-000000); and at 7ab7ea20 against
> the control 20261130-023139Z-75703-000000 (VIOLATED, 12 selected / 0 failed), one splice and one pin
> per run, each MET, 1 selected / 1 failed:
> `a_relay_refusal_grows_the_wait_even_if_the_path_then_reads_direct` and
> `a_lost_session_resets_the_wait_even_if_the_path_then_reads_a_dropped_relay` (S5, the wait decided by
> a fresh read of the gate after the session: 20261130-023251Z-78348-000000 and
> 20261130-023258Z-79142-000000), and the eleven pins above again, each splice re-cut at 7ab7ea20: B
> 20261130-023304Z-79618-000000, R1 20261130-023312Z-80234-000000, R5
> 20261130-023320Z-80815-000000, P4 20261130-023328Z-81267-000000 and
> 20261130-023336Z-81910-000000, T1 20261130-023342Z-82304-000000 (the first pin) and
> 20261130-023533Z-86916-000000 (the second), T2 20261130-023753Z-94309-000000, T6
> 20261130-023809Z-95321-000000, T3 20261130-024101Z-16709-000000, T4
> 20261130-024117Z-17696-000000 and T5 20261130-024134Z-21259-000000 (the earlier runs stay their
> first proofs); one stated deviation from the frozen predictions: T1's first-pin run
> 20261130-023342Z-82304-000000 panicked at tests/coord_serving.rs:1067, the next line of the same
> statement, where the prediction said :1066 (a miscount inside the predicted statement); and at
> 05c1443b against the control 20261130-081246Z-24325-000000 (VIOLATED, 3 selected / 0 failed):
> `a_refused_session_is_closed_once_when_shutdown_lands_with_the_refusal` (the guard removed, so the
> shutdown branch closes again: 20261130-082109Z-63167-000000 MET, 1 selected / 1 failed).

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

*Where this gate is listed (2026-11-17, the owed triage): no REL-n in the release plan names this item. It is covered by
REL-9: T13 is a Gate-RELEASE track, and every owed item of such a track needs its fate by the cut. The
plan's lists hold the cut's conditions, not each item, so no line is added there.*

## The gap

Everything below is READ, not run, unless it says RUN. Anchors: origin/main `09a8ab52` (Rust) and
`release-readiness/beta-2` `0b80ceda` (the iOS and desktop apps as testers get them). One item,
two cases: a coordinator removed from the member list, and a relay dropped from the relay set.

### Case 1: a coordinator removed from the member list

A seat keeps two kinds of coordinator client: STATIC ones, from `[[mesh.coordinators]]` in its
config (`crates/proxenos-mesh/src/supervisor.rs` :5049, `static_coordinator_ids`), and DERIVED
ones, learned from members advertising the coordinator service. When a snapshot removes a member,
a derived client whose target no longer qualifies is cancelled, with its session entry and
directory slice (`supervisor.rs` :2714-2734, "derived coordinator dropped"). Static ids are
excluded from that pass (:2714). The every-tick revocation sweep does not reach a static client
either: those connections have no registry entry (`crates/proxenos-mesh/src/coordinator.rs`
:24-27, "deliberately NOT supervised presence connections: no keepalive, no presence machine, no
registry entry"), the sweep acts on the registry (`supervisor.rs` :13-27), and `ConnKind::Coord`
is the INBOUND served connection only (:873-876). Read by the coordinator-roles design session
(its first read, 2026-11-14) and by proxenos-cf; the arbiter spot-checked :2714-2734.

So after the member list drops a coordinator that a seat names statically, until that seat's
connection to it is lost or the seat restarts:
- **What the removed coordinator can still SEND** (read): root-verified snapshots, which the seat's
  one install gate verifies under its own pinned root and accepts only if strictly newer
  (`supervisor.rs` :1717-1746), and advisory, membership-filtered directory rows.
- **What it still RECEIVES** (read): every poll tick and every Notify, a Fetch carrying the root's
  public key and the seat's installed epoch, and the directory query (`coordinator.rs` :230-264,
  `poll_once`); the seat's own address once per session (`publish_self`); and, when the
  coordinator answers that it is behind, the seat's installed snapshot (:339-358, "re-feed it"):
  the newer member list, including the one that removed it.
- **When it ends** (read): a redial after loss is refused, because the admission hook is a
  membership lookup that also runs on the seat's own dials (`proxenos-ipc` `transport.rs`
  :425-447). The poll traffic keeps the connection from idling out.

**The hosted case** (read): a hosted relay's coordinator is agora. A member's newer root-signed
publish installs on a filled slot (RUN by the join design's host spike, the join spike branch at
`ec20d556`, case 2; the self-inclusion check runs only on an empty slot, `store.rs` :270-284,
read). Nothing read in agora refuses a snapshot that no longer names agora itself. So a hosted
coordinator a mesh has removed keeps receiving, and holding in RAM, each newer member list and the
mesh's directory traffic until each seat's connection drops or the seat restarts. ADR 0028
(`beta-2` :292-297) discloses that a departed mesh's root public key and membership linger in RAM
until pruned; continued receipt of newer lists goes past that.

**A tester build can make case 1 happen** (read): the phone signs member removals with no build
gate (`ios/ProxenosRoot/ProxenosRoot/MembershipDiff.swift` :12-14, :151; `CeremonyEngine.swift`
:562-568, at `beta-2`) and imports any `.json` request (`ContentView.swift` :147-151). No composer
a tester holds emits a removal (the desktop composer keeps membership verbatim,
`app/src-tauri/src/ceremony.rs` :4-17, :121-160), but a request edited by hand does.

### Case 2: a relay dropped from the relay set (its coordinator stays a member)

With the tools testers hold, "dropping a relay" is a relay-SET change: the desktop composer can
take a relay out of the signed relay set but keeps the membership verbatim (`ceremony.rs` :4-17).
The relay's coordinator then stays a MEMBER, the seats' static `[[mesh.coordinators]]` entry still
names it, and each seat keeps a normal coordinator session with it (everything listed under case
1) until a person edits the seat's config (or, if the join-owned settings file is approved,
rr-join-q1-dir-1, a direction, that file). No revocation happens, so neither the sweep nor the
admission hook applies. UNREAD: whether losing the relay from the seat's relay ceiling ends a
connection to the coordinator that runs through that relay (the client's relay hint is
ceiling-filtered, `coordinator.rs` :52-60).

## Disclosure meanwhile

Tracked as a known issue; no disclosure line is added for it to the tester notice
(`docs/beta/README.md` on `beta-2`, whose row "The relay's memory | which meshes and machines are
connected | memory only | while the relay runs" is the one that bears on it) or to the website's
privacy page (the operator's ruling rr-t13-92-disclose-1, 2026-11-14).

## What is owed

Run both cases first: a loopback rig with a seat naming a static coordinator, (1) a snapshot that
removes it and (2) a relay-set change that drops its relay, recording what crosses the live
connection afterwards in each direction. Then a plan with its Warrant: close (or stop feeding) a
static coordinator's client when the installed snapshot no longer names it as a member (the
derived path's precedent), and say what a dropped relay's coordinator entry means afterwards (an
entry naming a non-member, or a member whose relay is no longer in the set). Close with pins
proved to discriminate: after a removing snapshot installs, the seat sends the removed coordinator
nothing and accepts nothing from it; after a relay is dropped, the seat's behaviour toward its
coordinator is the one the plan approves.

## Related

- The coordinator-roles design (part 2: the coordinator on by default) and the join-owned settings
  file that would hold the one coordinator entry (to be `<state_dir>/join.toml`, rr-join-p1-d-1; its
  normative wording approved by name, rr-join-p1-approve-1, and landing with its build).
- `owed/release-readiness/t13/89` (what a member can reach over the mesh).
- ADR 0028 (the relay's RAM-only state and what a departed mesh leaves behind).
