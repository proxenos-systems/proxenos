# owed/release-readiness/t9/07 — a cancelled remote gate keeps the fleet lock on the box
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-21 — release-readiness odin-gate-cache (observed while stopping a gate), raised by that session at the operator's request

## The gap

Stopping `tools/fleet/remote-gate` on the Mac does not stop the gate on the Linux box. The
remote side runs under `ssh -tt` as `tools/fleet/fleet-lock.sh … scripts/gate.sh …`
(`remote-gate`'s final `ssh -tt`); when the local `remote-gate` and its `ssh` were sent TERM
(2026-10-21 ~06:59Z, odin), the remote `fleet-lock.sh` was reparented to pid 1 and kept both
`/tmp/proxenos-fleet.lock.d` and the running `cargo clippy`. They stopped only when the session
ran `kill -TERM -- -<pgid>` on odin by hand.

`fleet-lock.sh` traps HUP and forwards it to its child before releasing, so the observation implies
no HUP reached it when the ssh session went away. Why is untraced (the pty hangup's target, or
the shape of the remote command line, are the candidates).

Who is in the state: every session or person sharing the box. A gate cancelled with Ctrl-C on the
Mac, or one whose session dies (the Mac sleeps, the VPN drops, a harness kills the task), keeps the
box busy until its cargo finishes on its own; other sessions' heavy steps wait up to their
`--wait` (an hour by default) or refuse with exit 75, and nothing tells them the holder is
orphaned.

## Relation to t9/06

`owed/release-readiness/t9/06` (fleet-lock releases while the wrapped command's descendants run)
records this as its "See also" half: both are "the lock's lifetime is not the process tree's".
t9/06's fix (signal the child's descendant tree before releasing) does not settle this one, because
here no signal reaches the remote `fleet-lock.sh` at all. Build the two together.

## The fix this would take (candidates, unverified)

- `remote-gate` traps INT/TERM/HUP and, over a second ssh, signals the remote process group the
  lock's recorded pid names (what the session did by hand).
- On the box, `fleet-lock.sh` notices its parent or ssh session is gone and tears down its group;
  this also covers a Mac session that dies without running any trap.
- At minimum, the busy message names the holder's pid and start time and how to check it, so a
  waiting session can tell an orphaned lock from a live one.

A self-test row either way: cancel a wrapped remote stub (`sleep`) from the Mac side; the remote
lock dir and the stub must both be gone.

Interim, for anyone who finds the box busy after a cancel: read the lock dir's `pid` file on the
box and check that process before waiting the lock out.
