# owed/release-readiness/t9/08 — a remote gate whose client dies without exiting keeps the box's lock until its gate ends
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing for a user or tester. It is the developers' fleet box lock: a remote
> gate whose client dies without exiting keeps the lock until its gate ends, other sessions wait
> or exit 75, and the holder can be stopped by pid (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-fleet-lock-lifetime builder, by the operator's ruling of 2026-10-21 (the lease owed, not built in the t9/07 fix)

## The gap

Since `owed/release-readiness/t9/07` was fixed, a remote gate cancelled from the Mac stops on the
box and releases its lock whenever the Mac's ssh EXITS: the session closes, the box's
`fleet-lock.sh` gets SIGHUP, and it stops the gate's process group. A client that dies without
exiting closes nothing: `remote-gate` SIGKILLed, the laptop asleep, the VPN gone. The trace on odin
(2026-10-21) saw no hangup for 95 s and 240 s after a `kill -9` of the Mac's ssh, while the local
mesh dial proxy stayed up (one plain-ssh run did hang up in about 4 s; the difference is untraced). Context: odin's sshd sets
no `ClientAliveInterval`, so it does not itself hang up a client that stops answering.
The box's gate then runs to its end and keeps the lock; other sessions wait up to their `--wait`
or refuse with exit 75.

Bounds: the busy message names the holder's pid, the commands that check it on the box, and that a
vanished client holds until its command ends; its owner can stop it with `kill -TERM <pid>`, and the
wrapper then stops the whole group and releases.

## The fix this would take (candidates, unverified)

- A lease: `remote-gate` refreshes a heartbeat on the box (a file in the lock dir) while its ssh is
  up, and the box's wrapper stops the group and releases when the heartbeat is older than a bound.
  New mechanism, so not inside t9/07's simplest fix (rule B); its interval and bound need
  measurements, including a laptop that sleeps briefly and wakes.
- The box hanging up dead clients itself (an sshd keepalive): a box contract, owned outside this
  repo, which the operator is deciding separately; if adopted, the repo states the contract (the
  box hangs up a client that stops answering within a bound) and `fleet-lock.sh` already cleans up
  on that hangup.

A self-test row either way: a wrapped remote stub whose client is killed with SIGKILL; the remote
lock dir and the stub must both be gone within the bound.
