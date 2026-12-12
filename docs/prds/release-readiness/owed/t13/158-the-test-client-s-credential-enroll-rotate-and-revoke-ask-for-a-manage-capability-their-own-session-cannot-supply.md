# owed/release-readiness/t13/158 — the test client's credential enroll, rotate and revoke ask for a manage capability their own session cannot supply

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-12)
> **Filed:** 2026-12-12 — docs-golive, from the standing-grant ceremony of 2026-12-11 (its key was
> enrolled through the app); arbiter ruling rr-docs-golive-t605-1; number assigned by the orchestrator

## The gap

`proxenos-test-client credential enroll`, `rotate` and `revoke` each require
`--manage-cap <id>`, a `CredentialManage` capability id
(`crates/proxenos-test-client/src/cli.rs`). Each invocation opens its own session; the daemon
mints the owner's session-bound `CredentialManage` at open (`run_session`,
`crates/proxenos-kernel/src/dispatch/mod.rs`) and revokes it at close, and a supplied capability
is checked against the calling session (`check_supplied_capability_value`,
`crates/proxenos-kernel/src/sandbox_create.rs`). So the session's own capability cannot serve:
it is revoked when the invocation that could name it exits.

The working path is a user-bound `CredentialManage` minted by
`proxenos-test-client cap issue --binding user`: session close does not revoke it, and the
binding check passes it (`check_binding`, `crates/proxenos-capabilities/src/engine.rs`). The
three commands never mention that path. It was read from the code, not run.

## Bounds

The daemon side is by design (a closed session mints nothing; its capabilities end with it). The
daemon's credential doors are unaffected: the app enrolls, and the daemon's own tests drive the
requests inside one session.

## Candidate fix

When `--manage-cap` is omitted, the test client takes its own session's `CredentialManage` from
`ListCapabilities` and passes that id; an explicit `--manage-cap` keeps today's behaviour.
