# owed/release-readiness/t13/158 — the test client's credential enroll, rotate and revoke ask for a manage capability their own session cannot supply

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-12)
> **Filed:** 2026-12-12 — docs-golive, from the standing-grant ceremony of 2026-12-11 (its key was
> enrolled through the app); arbiter ruling rr-docs-golive-t605-1; number assigned by the orchestrator

## The gap

`proxenos-test-client cred enroll`, `rotate` and `revoke` each require
`--manage-cap <id>`, a `CredentialManage` capability id
(`crates/proxenos-test-client/src/cli.rs`), and the claude-code-api steps in
`docs/architecture/harness-recipes.md` pass one. Each invocation opens its own session; the
daemon mints the owner's `CredentialManage` at open, bound to that session (`run_session`,
`crates/proxenos-kernel/src/dispatch/mod.rs`), and revokes it at close. The credential doors check
a supplied capability against the calling session (`check_supplied_capability`,
`crates/proxenos-kernel/src/dispatch/shared.rs`), so an id from an earlier invocation is refused:
it is bound to another session, and revoked. A user-bound one minted by
`proxenos-test-client cap issue --binding user` passes the binding check (`check_binding`,
`crates/proxenos-capabilities/src/engine.rs`) and outlives session close, but the three commands
never mention it. That path was read from the code, not run.

## Bounds

The daemon side is by design (a closed session mints nothing; its capabilities end with it). The
daemon's credential doors are unaffected: the app enrolls, and the daemon's own tests drive the
requests inside one session.

## Candidate fix

When `--manage-cap` is omitted, the test client takes its own session's `CredentialManage` from
`ListCapabilities` and passes that id, as `pool_manage_cap` and `recipe_manage_cap` already do
for their grants (`crates/proxenos-test-client/src/main.rs`): one helper that takes the grant
kind, not a third copy. An explicit `--manage-cap` keeps today's behaviour. The claude-code-api
step in `harness-recipes.md` drops the flag in the same change. The same change corrects that
file's `credential enroll` spellings (the verb is `cred`) and updates `README.md`'s Getting started
step 4, which sends hosted keys through the desktop app and names this item.
