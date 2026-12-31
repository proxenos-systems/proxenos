# owed/release-readiness/t13/97 — The relay picker needs a typed `[mesh]` table on a joined machine

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it):
> it does not block public release. (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-15 — proxenos-cf, on the operator's ruling rr-join-p1-c-1 (relayed by
> rr-arbiter-session); number assigned by proxenos-cf

## The limit

The operator picked C1 for the join's own settings file on 2026-11-15, with a relay picker that
needs no `[mesh]` table planned after it (paraphrased). The pick sits among the PROPOSED
options in plan 1 of the join-ceremony design (its PRD on the join design branch at `694fe653`,
§The app, choice C).

READ, not run (the design's read of today's app, not re-read by cf):
- The Fleet pane's relay picker reads and writes `[mesh].relay_selection`, and both treat a
  `config.toml` with no `[mesh]` table as the mesh being off.
- The write refuses with "mesh isn't configured in this file" (`app/src-tauri/src/mesh_config.rs`
  :93-99, :162-172).
- When the daemon reports a mesh, the pane says the running daemon read a different config
  (`app/src/lib/panes/FleetRelays.svelte` :163-165).

A machine joined through the settings file has no such table. Its mesh is on, the picker is
unavailable, and that sentence would be untrue.

Under C1 the first build keeps the app writer and its refusal, and changes the pane's copy.
- An absent selection means every authorized relay, which is what a machine on one ring wants.
- A person who wants to choose relays types a `[mesh]` table with that key. That table keeps the
  mesh enabled after a leave, and once its root is gone the daemon will not start.
- The pane's corrected copy goes to the operator before it ships.

**Update (2026-12-29, #1172):** the join's settings file and the pane's new text have merged. On a machine with no
`[mesh]` table the pane now says that relays can't be chosen there, that a machine set up by `proxd join` uses all of its
mesh's relays, and that a person can add the table by hand. The limit stands.

## What is owed

A plan with its Warrant, as UX work, for a relay selection that a joined machine can make
without a typed `[mesh]` table. It must say:
- where the selection lives, given that the app is `config.toml`'s only writer and its write
  surface is enumerated;
- what a leave does to it;
- that a table or key nobody typed can never keep a machine's mesh enabled, or stop its start,
  once its root is gone.

The PRD's C2 (the app core creates the table) is one direction and carries exactly that
startup risk; it is not approval-ready. Close with pins proved to discriminate: on a joined
machine with no typed table, the picker changes the effective relay set; after a leave, nothing
it wrote keeps the mesh enabled.

## Related

- The join-ceremony design's plan 1, choice C (C1 picked; C2 a direction).
- The C1 copy change in the first build (`FleetRelays.svelte` :163-165), whose wording goes to
  the operator.
- `owed/release-readiness/t13/92`, whose Fleet-pane copy carry touches the same lines.
