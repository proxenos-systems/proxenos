# future/0196 — an exec cut by a `wall_time` stop or a destroy replies `internal error`, and `--exec` carries on

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. The audit log has the real cause; the client does not. Every exec in
> flight when its sandbox is force-stopped or destroyed gets `code=internal message=internal error`,
> and a multi-step `recipe launch --exec` runs its remaining steps against the dead sandbox.
> **Trigger:** the next change to the sandbox error mapping or to the test client's step driver.
> **Related:** [future/0143](0143-wall-time-force-stops-a-vm-counted-from-create.md);
> `docs/prds/gortyn/results/hermes-daily.md` §S4 event 2.

## What was observed

hermes-daily S4, 2026-10-04, AVF on mac-dev (0.28.2): a recipe with a 15-minute `wall_time` was
force-stopped at exactly 15:00 with Hermes mid-run. The audit log is right:
`sandbox.exec_failed reason=entrypoint_disconnected`, then `sandbox.unexpected_termination
termination_reason=wall_clock_exceeded` (`hermes-daily-s4-events.txt`). The launch CLI got
`daemon error: code=internal message=internal error`, with no exit code or reason, then started the
next `--exec` step on the dead sandbox, which failed the same way.

## Why

- When the control channel closes before an exit frame, `exec_in` audits `entrypoint_disconnected` and
  returns `SandboxError::Backend("control channel closed before exit_frame")`
  (`crates/proxenos-sandbox/src/backend/control_host.rs:588-597`).
- `sandbox_error_wire_code` maps every unlisted variant, `Backend` included, to
  `(INTERNAL, "internal error")` (`crates/proxenos-kernel/src/dispatch/sandbox.rs:870-875`).
- `drive_exec_steps` records a daemon error on the step and continues by design
  (`crates/proxenos-test-client/src/main.rs:3916-3988`).

## Options, none chosen

1. **Name the cause on the wire.** A typed `SandboxError` for "the sandbox stopped under this exec",
   mapped to one of the existing IPC codes (the code set is append-only and closed at 8) with a message
   carrying the termination reason when it is known.
2. **Stop the step driver** after a step whose sandbox is gone (or after any daemon error, with a
   flag to continue), so a launch does not run steps on a dead sandbox.

Both are small; (2) stands alone.
