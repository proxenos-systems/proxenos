# future/0129 — a moved door leaves the frozen `IdentityAgent` line pointing at nothing, silently

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking, and not reachable while a seat's runtime directory is stable.
> When it does happen the operator loses every key for `*.mesh` hosts with no
> message naming the cause, and the remedy (`proxenos-ssh enable --force
> --identity-agent`) is one they have to already know — which is why this is
> filed rather than left to the guide alone.
> **First flagged:** gortyn/4.4 independent correctness review, 2026-09-20 — follow-up round 1, Q3.
> **Owner:** founder

## The concrete failure

`proxenos-ssh enable --identity-agent` writes an absolute `IdentityAgent`
path into the managed include. That path is FROZEN at enable time, by
decision: the transport hooks re-read the daemon's socket path on every dial,
but this value does not.

The door is the sibling of the IPC socket, so it moves whenever the runtime
directory does — a daemon started from a login session one boot and a system
unit the next, or one boot with `XDG_RUNTIME_DIR` unset. The frozen line then
names a path with nothing at it.

MEASURED (gortyn/4.4 probe 2, OpenSSH 10.3p1 and 10.2p1,
`docs/prds/gortyn/results/M4.4-probes.md`): a dangling `IdentityAgent` does
**not** fall back to `SSH_AUTH_SOCK`. So the operator's own agent does not take
over — every key for `*.mesh` hosts simply stops being offered, and nothing in
ssh's output names the door.

## The cheapest mechanism that would actually fire

Carry the frozen door path as an internal argument in the generated `dial`
hook, and have the hook compare it against the door derived from the daemon's
CURRENT IPC discovery. On a mismatch, warn on stderr naming both paths and the
regeneration command. The hook already runs on every dial and already reads
the discovery file, so this needs no new state file and no second write.

## What does not work, and why

Comparing against the PREVIOUS IPC discovery at daemon startup. `Listener`'s
`Drop` removes the discovery file (`crates/proxenos-ipc/src/listener.rs:737`),
so a clean restart leaves nothing to compare and the check would miss exactly
the ordinary case.

## Triggers

- Any seat whose proxd can start under two different launch contexts.
- A packaging or unit change that alters where proxd's runtime directory
  resolves.
- Work on the `dial` hook for another reason — fold it in there.
