# owed/release-readiness/t9/25 — the box-side splice staging for odin and mjolnir is a pointer, not a procedure
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing for a user or tester: evidence integrity only, no runtime effect
> (the item's Bounds). A builder staging a splice on odin or mjolnir works from a pointer, not a
> procedure (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-panoptest-process, #783's review and pre-check rounds, at the stopping point ruled in rr-panoptest-process-19

## The gap

The testing skill's "Discrimination proofs" section tells a builder to run Linux-only pins on odin
and Windows-only pins on mjolnir, and to "stage the tree exactly as `tools/fleet/remote-gate` does
(sync, touch every source file skipping `target/`, then apply)". It does not spell out the steps. Four
consecutive review and pre-check rounds on #783 each found a sequence in the spelled-out version
that let a `discriminate` run or the batch's control use a tree or a build other than the one the
text claimed:
- the splice left applied on the box across a batch;
- `rsync -a` restoring an older mtime over a reversed splice, so cargo reused the spliced build;
- `tar -xf` doing the same on mjolnir;
- a touch that also touched `target/`, keeping a stale build fresh (the T7e failure
  `tools/fleet/remote-gate:131-134` records).

By the ruled stopping point, the step-by-step was cut to the pointer and the rest filed here.

## Bounds

- **Evidence integrity only:** no runtime effect.
- **The local half is fully specified and mechanical:** apply in the worktree, `git diff -- <path> |
  cmp -s - <patch>`, record the spliced file's sha256, reverse before syncing.
- **The box-side checks stand:**
  - the spliced file's sha256 must equal the local one (case-insensitive);
  - the splice is reversed on the box before the next splice or the control.
- **The gap is build state, not source state.** The hash checks prove what sources are in the
  tree, not what cargo compiled.
- **This session's runs were right:** its odin wrapper re-synced and touched every file before each
  run, and the native script reversed and re-hashed.

## Candidate fixes (unverified)

- **A wrapper script in `tools/fleet/`:** for example `remote-splice`, which stages the tree with
  remote-gate's own promote-and-touch code, applies one patch, runs one `discriminate`, reverses,
  and re-hashes. One splice per invocation removes the batch sequencing from prose.
- **panoptest's own splice step:** the launch input in the session's notes, which would apply,
  record, run and reverse inside one run record.
- **A fresh tree per splice:** extract into an empty folder each time, so no `target/` survives.
  This trades rebuild time for certainty.
