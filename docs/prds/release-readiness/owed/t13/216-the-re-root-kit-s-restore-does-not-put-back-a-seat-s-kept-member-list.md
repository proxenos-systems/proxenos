# owed/release-readiness/t13/216 — the re-root kit's restore does not put back a seat's kept member list

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** Gate After 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — mesh-client, found while planning t13/215; number assigned by the orchestrator

## The gap

Since t13/215 a seat keeps the newest member list it installed in `mesh/snapshot.kept.bin`. The re-root kit's capture
copies that file, because it copies the whole `mesh` folder except the keys (`tools/reroot/kit-capture.sh`,
`tools/reroot/reroot-kit.ps1`). Its manifest does not name the file, so the restore does not put it back.

After a switch to a new root and a rollback, the live kept file is the new root's. The seat ignores it with a WARN and
starts on the kit's `snapshot.bin`. If the old root's newest list had come over the mesh, that file can be older, and a
machine removed in between is accepted until the seat fetches the newer list. The kit is not needed for this: a seat
switched to another root and back by hand loses its kept list the same way, and `docs/architecture/invariants.md` names
that case in the rule.

The same holds for the seat's kept grant set, `mesh/grant-set.kept.bin`: the restore does not put it back, the new
root's is ignored with a WARN, and the seat starts on the kit's grant set, which can be older; a fix covers both files.

## Bounds

- For the kit: only a re-root that is rolled back, and only a seat whose `snapshot.bin` was behind when the kit was
  taken.
- The runbook's section 13 gives the step by hand: copy the kit's `mesh/snapshot.kept.bin` over the live one while the
  seat is stopped.
- Read in the scripts, not run.
- A switch to another root and back by hand is an accepted limit: the fix below covers the kits only.
- Neither kit knows `join.toml` (2026-12-29, #1172). It names the root it was written for, and proxd refuses to start on
  another one. A seat that `proxd join` set up needs no kit: `proxd leave`, then join the new mesh.

## Candidate fix

Both kits name the file in the manifest as a role of its own, absent allowed. The switch moves the live one aside, the
restore puts the captured one back, and the kits' tests cover a seat with one and a seat without. Both kits stop before
they change anything on a seat that has a `join.toml`, and name the way on: `proxd leave`, then a new join. Then the
runbook's sentence goes.
