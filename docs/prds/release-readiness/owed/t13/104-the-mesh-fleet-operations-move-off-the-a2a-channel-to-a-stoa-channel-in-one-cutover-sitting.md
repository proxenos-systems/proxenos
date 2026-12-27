# owed/release-readiness/t13/104 — the mesh's fleet operations move off the a2a channel to a stoa channel in one cutover sitting

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-11-23 — docs-lane-h, on the operator's ruling rr-fleet-plan2-2 (2026-11-19);
> number assigned by the orchestrator
> **Fixed:** PR #878 (2026-11-27) — shipped crates/proxenos-mesh/src/lib.rs::STOA_ALPN; deviation the company's seats were not moved in one sitting, and the test mesh is taken out of the item; pin proxenos-mesh::a_seat_refuses_the_unbound_a2a_literal; run 20261126-210218Z-76523-000000 MET 0/1; applies when a seat runs a build that holds #878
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
  (today `a2a`: the registry row at `crates/proxenos-mesh/src/lib.rs:272`, `A2A_SERVICE` at
  `:281`). The frames, the capability envelope and the gates are unchanged.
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

*2026-12-26: the change is on `main` (#878), and each of the company's three running seats has a build
that holds it. They were not moved in one sitting, as the ruling had planned: one of them followed
later. The test mesh is taken out of this item (rr-operator-177-180). Two of its three seats ran, when
last read on 2026-12-16, a build that speaks only the old name; until such a seat is updated, fleet
reads between it and a newer seat do not work. No one outside the company is affected: a new build
offers and dials only the new names (`crates/proxenos-mesh/src/supervisor.rs`, the tests on the two
former names).*

## What the build lane touches

The command `git grep -l -E 'A2A_ALPN|A2A_SERVICE|proxenos/a2a/1|a2a_requested|a2a_served'
67b376f2 -- . ':!docs'`, run at the anchor, prints 19 files. Every one is named below, with every
line the pattern matches in it or, where the lines are many, their count. The build lane sweeps
again at its own base.

- `crates/proxenos-mesh/src/lib.rs` (the registry tables at `:36-48` and `:265-274`, `A2A_ALPN`,
  `A2A_SERVICE`, `AGENT_ALPN`; the lines the pattern matches are `:25`, `:45`, `:200` and `:281`)
  and the supervisor's service list (`crates/proxenos-mesh/src/supervisor.rs:4978-4982`);
- the mesh crate's dialing side and the rest of the supervisor:
  `crates/proxenos-mesh/src/a2a.rs` (six lines: `:4`, the `A2A_ALPN` import at `:47`, `:282`, the
  dial at `:385-386` and the `mesh.a2a_served` filter at `:439`), the supervisor's 14 lines
  (`crates/proxenos-mesh/src/supervisor.rs`: `:59` the ALPN import, `:299`, `:2879` the dispatch
  on `A2A_ALPN`, `:4954` the ALPN it offers, `:4980` in the service list above, and nine lines in
  its tests (`:5858`, `:5899`, `:5960`, `:6053`, `:6164`, `:6228`, `:6240`, `:11022` and `:11846`;
  `:5960` and `:11022` assert the literal string)), and `crates/proxenos-mesh/README.md` (`:39`);
- the daemon's serving side (`crates/proxenos-daemon/src/a2a.rs`, 24 hits), its fleet-view puller
  (`crates/proxenos-daemon/src/fleet.rs`, the `mesh.a2a_requested` coalescing at `:21`, `:44` and
  `:111`) and the test client (`crates/proxenos-test-client/src/cli.rs` at `:145`, and the
  `mesh.a2a_served` lines at `:1143` and `:1156`);
- the kernel: `crates/proxenos-kernel/src/a2a.rs` (`:32`, `:122`, `:128`),
  `crates/proxenos-kernel/src/dispatch/mesh.rs` (`:17`) and
  `crates/proxenos-kernel/tests/integration/handshake.rs` (six hits, `:1477` to `:1732`);
- `crates/proxenos-mesh-cert/src/envelope.rs` (`:6`), `crates/proxenos-types/src/lib.rs` (`:288`)
  and `crates/proxenos-audit/src/lib.rs` (the two kinds at `:450` and `:453`, comments at `:443`,
  `:444` and `:460`);
- `proto/audit_events.proto`: the two `// AUDITED:` markers at `:641` and `:657` and a comment at
  `:704`; the two new kinds need markers of their own;
- the spikes: `spikes/iroh-mesh/src/bin/m74.rs` (six lines: `:126`, `:1134`, `:1149`, `:1161`,
  `:1366` and `:1377`), and `m34.rs` (12 hits, `:9` to `:1830`), `m44.rs` (4 hits,
  `:1028` to `:1999`) and `m55.rs` (`:2539-2540`) in the same directory;
- `spikes/iroh-mesh/results/M3.4.jsonl` (`:1`) is a spike's results file, a closed record. It names
  the old string and is unchanged;
- the milestone tool `tools/gortyn-m24/g6-real-pair.mjs` (`:106`) uses the plain word `a2a`, so the
  command does not print it.

The count of registered kinds is a tested claim: the test at
`crates/proxenos-audit/src/lib.rs:2248-2282` requires every occurrence of the cited count in
`CLAUDE.md`, and `CLAUDE.md` cites it twice (`:45` and the wrapped bullet at `:142-143`). The same
test also requires `docs/architecture/invariants.md` to hold the audit-kind progression ending in
the count (`:2275-2281`; the line is `docs/architecture/invariants.md:176`).

## Wordings that are the operator's, by name, with the build lane

Each of these is normative or approval-surface text. This item writes none of it; each needs the
operator's own words before the build lane edits it:

- `docs/architecture/invariants.md`: the ALPN and service-string registry lines (`:4781` and the
  neighbouring registry text) and the "behind the ALPN version" lines (`:4737`, `:4786`), the
  `serve_agent` line (`:4789`), the new sentence that defines a retired audit kind, and the
  audit-kind progression line (`:176`, which ends in the registered count);
- `CLAUDE.md`: both `kinds total **61**` citations, the agent bullet that names
  `proxenos/agent/1` (`:285`), and one line for the retired-kind rule;
- `.claude/rules/mesh.md` (`:134`, `:141`, `:205`);
- `docs/decisions/0017-fleet-inference-data-plane.md`: an amendment note for the references at
  `:26`, `:36` and `:53`;
- the byzantion PRD forward notes that name `proxenos/a2a/1`
  (`docs/prds/byzantion/README.md` and phases 1 to 4);
- the crate registry tables named above.

`docs/naming.md` gives the generation codenames to Greek poleis (`:34-35`) and keeps `πρόξενος`
to doc flavor (`:26`); `stoa` is Greek. Whether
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
