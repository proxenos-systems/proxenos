# owed/release-readiness/t13/06 — `recipe.updated` is appended after the update commits

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** after 1.0: A crash or a failed append between a recipe update's commit and its
> `recipe.updated` row loses the trace of that edit. The window is stated in invariants.md and the
> caller is told. The fix touches every audited write (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — release-readiness T13 / 0268 PR 1 builder (the design's label `t13/03`; the operator's 2026-10-19 Q4 (a) answer)

## The gap

`SqliteRecipeRegistry::update_recipe` commits the `UPDATE` and only then
appends `recipe.updated` (`AuditLog::append` takes its own connection and
`BEGIN IMMEDIATE`, so it cannot join the store's write). A daemon crash between
the two, or a failed append (a busy or full database), leaves the change
committed with no row; the caller is told "the change persisted but its audit
write failed". The compare-and-swap delete has the same window for
`recipe.removed`, as every `recipe.*` kind always has.

## Bounds

Q4 (a) kept the window and states it (`docs/architecture/invariants.md`, the
recipe-kinds bullet). It loses the trace of an ordinary edit.

## The candidate fix

An audit append that joins the caller's SQLite transaction, so the row and the
write commit together (option (b)): a change to the hash-chained append path,
cross-cutting (every audited write has this shape), and beyond T13's size.
Write-ahead (append before the CAS write) was rejected: a lost CAS would leave
a forever row for a change that did not happen.

## Trigger

The operator wants the trace unconditional.
