# owed/release-readiness/t11/10 — a sandbox's handshake can complete before its create returns success
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** after 1.0: If the `sandbox.created` append fails and the guest's hello lands in
> the short window before the forfeit, a sandbox reported failed briefly holds a live channel and
> may have been sent its credentials; it has no egress, and no caller holds its id; t11/09 was the
> case where the forfeit never happened, on Firecracker, and is fixed (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — PR #773's narrow delta review (`/review f9878d74.. medium fable`, finding at native_linux.rs:1047); arbiter ruling rr-t11-07-10; number claimed by proxenos-cf

## The gap

`create` arms a sandbox's pending handshake before it appends
`sandbox.created`: the nonce, the credentials, and on the VM tiers the client
files and notice slot. The entrypoint can say hello as soon as its listener
runs. `accept_control_handshake` then:
1. pops the nonce (`control_host.rs:246`);
2. sends `SandboxControlReady` (`:301`) and spawns the channel (`:327`);
3. pops and delivers the credentials (`:333`), and on the VM tiers the
   client files;
4. exposes the channel to `exec_in` (`:387`).

None of that waits for `create` to succeed.

When the `sandbox.created` append then fails (future/0155), the rollback
forfeits whatever is still pending. On native Linux, #773 does this before
the stop. But a hello that already took the nonce keeps a live, exec-able
channel (step 4 runs whatever the forfeit removed). If it reached step 3
before the forfeit, it was sent its `CredentialEnv` too.
That happens for a sandbox whose create was reported failed, and whose
pre-issued grants `recipe_launch` then revokes.

## Bounds

- Reaching it needs the `sandbox.created` append to fail. The hello must also
  land in the window between the listener starting and the forfeit.
- The append is an awaited store write, so the window is real but short.
- The sandbox stays confined. Its egress policy is unregistered before the
  stop, and on a stop that observes the death it is torn down.
- Credential resolution goes through `use_handle_from_sandbox`, which
  re-validates the handle's authorizing capability on every use. Whether the
  revoke covers that capability is assumed, not checked.

## Candidate fixes

- Gate the handshake's later steps (`SandboxControlReady`, the credential
  delivery, the channel's exposure to `exec_in`) on `create`'s completion. For
  example, hold them until `create` marks the sandbox committed after the
  append.
- Or append `sandbox.created` before the pending maps are armed. future/0155's
  "The fix it wants" rejected that, because it would record a created row for
  a sandbox that may still fail to start; this would need that reconsidered.
