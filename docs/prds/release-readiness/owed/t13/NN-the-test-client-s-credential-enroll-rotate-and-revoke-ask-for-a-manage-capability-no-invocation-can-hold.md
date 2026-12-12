# owed/release-readiness/t13/NN — the test client's credential enroll, rotate and revoke ask for a manage capability no invocation can hold

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-12)
> **Filed:** 2026-12-12 — docs-golive, from the standing-grant ceremony of 2026-12-11 (its key was enrolled through the app); arbiter ruling rr-docs-golive-plan-1; number placeholder until assigned

## The gap

`proxenos-test-client credential enroll`, `rotate` and `revoke` each require `--manage-cap <id>`, a `CredentialManage` capability id (`crates/proxenos-test-client/src/cli.rs`). Each invocation opens its own session, and the daemon mints the owner's `CredentialManage` for that session at open (`run_session`, `crates/proxenos-kernel/src/dispatch/mod.rs`) and revokes it at close. A supplied capability is checked against the calling session (`check_supplied_capability_value`, `crates/proxenos-kernel/src/sandbox_create.rs`).

So the only id a user can pass comes from an earlier session, whose capabilities were revoked when it closed: none of the three commands can succeed as built. The daemon side is by design (a closed session mints nothing; its capabilities end with it).

## Bounds

The daemon's credential doors are unaffected: the app enrolls, and the daemon's own tests drive the requests inside one session. Not checked: whether a `cap issue` mint with another binding would work around it.

## Candidate fix

When `--manage-cap` is omitted, the test client takes its own session's `CredentialManage` from `ListCapabilities` and passes that id; an explicit `--manage-cap` keeps today's behaviour.
