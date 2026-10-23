# owed/release-readiness/t9/07 — a cancelled remote gate keeps the fleet lock on the box
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-21 — release-readiness odin-gate-cache (observed while stopping a gate), raised by that session at the operator's request
> **Fixed:** 86ee731f, 71a5a9ba, 1431204e, 2f66fafd, dabb7c2c (2026-10-21) — traced on odin first (the box's wrapper DID get SIGHUP when the Mac's ssh exited, forwarded it to its direct child only, and that bash deferred it behind its foreground command, so the wrapper blocked holding the lock: t9/06's cause), then fixed by t9/06's group lifetime in `fleet-lock.sh` plus `remote-gate` running ssh in the background and forwarding INT/TERM/HUP to it while ssh is still in the job table (a signal to remote-gate itself had been deferred until ssh exited), a cancel exiting 130 as before when ssh ended on a signal (a gate that had already finished keeps its own status), and the busy message naming the holder, how to check it on the box, and that a vanished client holds until its command ends; deviation: a client that dies without exiting (SIGKILLed, a laptop asleep, a VPN gone) still holds the box's lock until its gate ends — the trace saw no hangup for 95 s and 240 s after a kill -9 — owed to t9/08's lease by the operator's ruling of 2026-10-21 (no lease in this fix); pinned by `test-remote-gate.sh`'s cancel row (TERM to remote-gate: the box's work stopped, its lock released, and remote-gate itself exiting within 10 s with 130; red with remote-gate's foreground ssh spliced back in, re-run against this row, and red without the 130 mapping, each in a fresh temp dir) and fleet-lock self-test 9b (a HUP to the wrapper over a trapping, deferring child; red with the signal sent to the child only, and red on the pre-fix script) and 9h (a failed write on the signal path, as to a hung-up terminal, must not release early; red without `set +e` there), green on macOS and odin, and the trace re-run live on odin with the fixed script (TERM and ^C: no lock and no stub within 6 s).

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

Since the fix: a cancel that ends the Mac's ssh (Ctrl-C, TERM to `remote-gate`) stops the box's
gate and releases the lock. A busy message names the holder's pid and the commands that check it on
the box; a holder whose client vanished without exiting keeps the lock until its gate ends
(`owed/release-readiness/t9/08`), and its owner can stop it with `kill -TERM <pid>`.
