# owed/release-readiness/t9/06 — fleet-lock releases while the wrapped command's descendants run
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-10-21 — the rr-prepush-lock adversarial reader (lens: deadlock / skipped suite / overlap), on the prepush-macdev-lock branch (commits 175027dc..0d491ad1)

## The gap

`tools/fleet/fleet-lock.sh`'s signal path (`on_signal`) forwards INT/TERM/HUP to its DIRECT child
only, waits for it, and releases the lock. Since `scripts/gate.sh avf` (and the full/fast tier with
`PROXENOS_LIVE_AVF_TESTS` set) runs under the mac-dev lock, that child is `gate.sh … --under-lock`,
a bash script running `cargo nextest` in the foreground. A TARGETED signal to the wrapper's pid kills
that bash, `wait` returns, and the lock is released while nextest and its AVF VMs keep running as
orphans; the next acquirer (another gate, a measurement chunk) then overlaps them. A push wrapped in
the lock has the same shape one level up (the child is `git push`; the hook, gate.sh and nextest
outlive it). The same root cause covers a command started in the background inside a wrapped
command (`gate.sh avf &`): it passes through by the nesting rule and outlives the wrapper.

Not affected: Ctrl-C and a terminal hangup, which reach the whole foreground process group. Not
checked: how a tool timeout or an agent harness's task stop delivers its kill (pid vs group).

Demonstrated by the reader with a stub (`gate-like.sh`: bash running `sleep 30` in the foreground):
after TERM to the wrapper, the lock dir was gone and the grandchild alive.

A related note: on a host where `ps -o ppid=` is denied, ancestry is invisible, so a push wrapped in
the lock waits the full `--wait` in its hook and then refuses 75, as before the nesting rule.

## The fix this would take

Before releasing, `on_signal` signals the child's whole descendant tree (or runs the child in its own
process group and signals the group) and keeps the lock until those processes are gone, with a
self-test row: a wrapped bash whose foreground grandchild must be dead before the lock dir is.
The process-group route changes terminal job control for the wrapped command (cargo's progress on the
pty), which is why the existing comment chose a same-group child; that trade-off is the design
question.

## See also: the opposite half (rr-odin-gate-cache, 2026-10-21)

Killing the LOCAL `tools/fleet/remote-gate` does NOT stop the remote gate: the remote
`fleet-lock.sh` reparents to pid 1 and keeps both the lock and its cargo running, and the session
had to kill the process group on odin by hand. That is the opposite failure to the gap above (the
lock held after its owner is gone, rather than released while the work runs); both are "the lock's
lifetime is not the process tree's". Filed on its own as `owed/release-readiness/t9/07`
(2026-10-21): the fix above does not reach it, since no signal reaches the remote lock at all.

## Note: a dead holder's pid reused by an ancestor (PR #702 delta review, 2026-10-21)

The same family, lock identity vs process identity: when a holder dies and its pid is reused by a
long-lived ancestor of the caller (a login shell, tmux), the lock is never judged stale (a live pid
never is, before #702 and after), so every acquire from under that ancestor refuses (since #702 at
once, with a message that tells the person to remove the lock). Automatic detection would compare
the lock's `started` with that ancestor's start time (`ps -o lstart=`); not built (review rule B).
