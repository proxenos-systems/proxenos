# owed/release-readiness/t9/90 — two closed texts still say bun's share install fails

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from #856's delta review (run 45715353894), on the
> arbiter's ruling rr-856-delta-routing-1; number assigned by the orchestrator

## The gap

Two closed texts describe bun 1.3.14's `file:`-dependency install on a 9p share as failing:

- `docs/prds/byzantion/phase-9-writable-workspace.md:726` (byzantion/phase-9, CLOSED): "Bun is the
  worse of the two: it prints \"Failed to install\" and still **exits 0** …".
- `docs/decisions/0027-9p-symlink-creation-containment.md:191` (ADR 0027, Accepted): "its install
  reports \"Failed to install\" for a bun-specific reason left undiagnosed here".

Since #869 the pinned bun is 1.4.4 (`.bun-version`), and the Firecracker live test pins
`BUN-SHARE-BIN: USABLE` for it (`crates/proxenos-sandbox/tests/integration/firecracker.rs:3739`;
rulings rr-bun-bump-fc-share-1 and rr-bun-bump-c4-1). That pin checks the `.bin` entry with `-x`
only, without running it through the share (owed/release-readiness/t9/78).

Both texts are closed records and are not edited. Nothing dated and findable says that today's pin
reads otherwise, so a reader of either text takes bun's share install to fail.

## What is owed

A dated statement, findable from both texts' subjects, that from #869 on the pinned bun (1.4.4)
leaves a `.bin` entry that passes `-x` on the share, with the `-x`-only limit of owed t9/78. Its form
is open, for example:

- a dated note in the release-readiness README beside the bun pin's close text, naming both closed
  texts by path and line;
- a dated amendment line under ADR 0027, if ADR amendments are the place for it (an ADR's text is
  the operator's);
- an entry in `docs/future/` or this item itself as the statement, cited from the next text that
  names bun's share install.

## What closes it

The statement exists where a reader of either closed text finds it, and names the run that shows
1.4.4's behaviour.
