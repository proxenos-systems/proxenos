# owed/release-readiness/t13/104 — the mesh's fleet operations move off the a2a channel to a stoa channel in one cutover sitting

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-11-23 — docs-lane-h, on the operator's ruling rr-fleet-plan2-2 (2026-11-19);
> number assigned by the orchestrator
> **Blocking:** **Outside distribution**: before the first proxd build distributed outside the PBC
> (the operator's ruling rr-fleet-plan2-2, 2026-11-19).

Anchors: origin/main `67b376f2`. This item records the work as owed. It changes no code and no
normative document, and it writes no wording for one.

## What is owed

The mesh's fleet operations (`QueryAudit` and `QueryPools`, the audit and pool reads one seat
makes of another; `crates/proxenos-daemon/src/a2a.rs:171-182`) travel on the ALPN `proxenos/a2a/1`
(`crates/proxenos-mesh/src/lib.rs:194-200`, `A2A_ALPN`). The name says "agent-to-agent", and the
serving side handles those two operations only. The operator ruled that the fleet operations move to a
channel named `stoa`, and that the move is made once, by a hard cutover, while no one outside the
company runs a build that speaks the old name (rr-fleet-plan2-2). What the ruling fixes:

- **The new channel.** The ALPN is `proxenos/stoa/1` and the directory service string is `stoa`
  (today `a2a`, `crates/proxenos-mesh/src/lib.rs:272`). The frames, the capability envelope and
  the gates are unchanged.
- **The old string is left unbound.** Real agent-to-agent traffic, when it is built, reuses
  `proxenos/a2a/1`. Until then the string is bound to nothing. That is the arbiter's reading of
  the operator's answer, told to the operator and not corrected; it is not the
  operator's own wording. The operator's ground, paraphrased: the current binding is an
  implementation mistake being corrected while the company's own seats are the only ones using
  it, so a seamless swap is possible now and would be more awkward later. The plan's `/2`
  alternative is not taken.
- **One sitting.** The operator's own pick (rr-fleet-plan2-2) is a hard cutover in one sitting. The
  seat order and the window below are the fleet-channel plan's, as built from that ruling: mjolnir, mac-dev and odin-dev back to back, then the
  test mesh, inside a declared no-sandbox-git window. On each seat the config edit comes
  before the restart. A rollback restores the config first, then the binary, and covers every seat.
  The sitting does not depend on a protocol it cuts over: `proxenos/ssh/1` is untouched.
- **The ssh-agent channel is renamed.** `proxenos/agent/1` (`crates/proxenos-mesh/src/lib.rs:48`,
  `:251`) becomes `proxenos/ssh-agent/1`, and the config key `serve_agent`
  (`crates/proxenos-daemon/src/config.rs:303`) becomes `serve_ssh_agent` with no alias. The file's
  `deny_unknown_fields` (`:180-182`) means a seat still holding the old key refuses to start, so
  the operator edits each seat's config in the sitting. The Rust names and the live docs follow.
  The two `agent.*` audit kinds and the grant strings keep "agent".
- **Left out.** The change to the pool gate (a narrower read than `PoolManage`) is not part of
  this item; it waits for the `PoolObserve` split.
- **Audit kinds.** `mesh.stoa_requested` and `mesh.stoa_served` are added. `mesh.a2a_requested`
  and `mesh.a2a_served` (`crates/proxenos-audit/src/lib.rs:450-453`; markers at
  `proto/audit_events.proto:641` and `:657`) are retired: they stay registered and are never
  written again, because rows already in each audit chain keep those kinds and the names cannot
  take a new meaning. The registered count goes from 61 to 63. A one-line normative rule defines a
  retired kind; no registered kind is retired in the tree today.
- **Not decided.** The petname questions of the plan (its Q3 to Q6) wait for the petname plan.

## What the build lane touches

Code and tooling that name the old channel, read at the anchor and to be swept again by the build
lane:

- `crates/proxenos-mesh/src/lib.rs` (the registry tables at `:36-48` and `:262-275`, `A2A_ALPN`,
  `A2A_SERVICE`, `AGENT_ALPN`) and the supervisor's service list
  (`crates/proxenos-mesh/src/supervisor.rs:4978-4982`);
- the daemon's serving side (`crates/proxenos-daemon/src/a2a.rs`), its fleet-view puller
  (`crates/proxenos-daemon/src/fleet.rs`) and the test client
  (`crates/proxenos-test-client/src/cli.rs` at `:114`, `:139` and `:145`);
- the spike `spikes/iroh-mesh/src/bin/m74.rs` (`:124-126`, `:1149`, `:1161`) and the milestone tool
  `tools/gortyn-m24/g6-real-pair.mjs` (`:106`).

The count of registered kinds is a tested claim: the test at
`crates/proxenos-audit/src/lib.rs:2249-2280` requires every occurrence of the cited count in
`CLAUDE.md`, and `CLAUDE.md` cites it twice (`:45` and the wrapped bullet at `:142-143`).

## Wordings that are the operator's, by name, with the build lane

Each of these is normative or approval-surface text. This item writes none of it; each needs the
operator's own words before the build lane edits it:

- `docs/architecture/invariants.md`: the ALPN and service-string registry lines (`:4781` and the
  neighbouring registry text) and the "behind the ALPN version" lines (`:4737`, `:4786`), the
  `serve_agent` line (`:4789`), and the new sentence that defines a retired audit kind;
- `CLAUDE.md`: both `kinds total **61**` citations, the agent bullet that names
  `proxenos/agent/1` (`:285`), and one line for the retired-kind rule;
- `.claude/rules/mesh.md` (`:134`, `:141`, `:205`);
- `docs/decisions/0017-fleet-inference-data-plane.md`: an amendment note for the references at
  `:26`, `:36` and `:53`;
- the byzantion PRD forward notes that name `proxenos/a2a/1`
  (`docs/prds/byzantion/README.md` and phases 1 to 4);
- the crate registry tables named above.

`docs/naming.md` (`:26`) reserves Greek for codenames and doc flavor, and `stoa` is Greek. Whether
that file needs a line is a question for the build lane, to put to the operator.

## Evidence owed to the build lane

- A changelog fragment and its disclosure.
- A classified prose sweep over the repository for `a2a/1`, `A2A_ALPN`, `A2A_SERVICE`,
  `a2a_requested`, `a2a_served`, `query_pools`, `a2a`, `agent/1`, `AGENT_ALPN` and `serve_agent`,
  each hit classified, with line-wrapped hits searched for.

## Related

- Operator ruling rr-fleet-plan2-2 (the rulings ledger fragment).
- `owed/release-readiness/t13/89`: a member reading another member's audit on its own grant. Its
  Blocking line is a different one, and its fix and this move touch the same operation.
- The `PoolObserve` split, which the pool-read narrowing waits for.
