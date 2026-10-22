# owed/release-readiness/t9/06 — fleet-lock releases while the wrapped command's descendants run
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-10-21 — the rr-prepush-lock adversarial reader (lens: deadlock / skipped suite / overlap), on the prepush-macdev-lock branch (commits 175027dc..0d491ad1)
> **Fixed:** 86ee731f, 1431204e, 2f66fafd, dabb7c2c (2026-10-21) — `fleet-lock.sh` launches the wrapped command under `set -m` (its own process group, SIGINT no longer ignored), sends INT/TERM/HUP to the whole group and holds the lock until the group is empty, after a normal exit too, and a live group keeps a SIGKILLed wrapper's lock from going stale; deviation: the group route the item named as the design question, taken after measuring its job-control cost on both bashes (output to the pty unaffected; a wrapped command that prompts on the terminal stops), with no KILL escalation and no timeout (a stopped group is sent SIGCONT after the signal), and Ctrl-C, which this item called unaffected, found broken and fixed by the same change; pinned by self-test rows 9a–9f, each red under a splice in a fresh temp dir (the signal sent to the child only: 9a 9b 9c; no `set -m`: 9a 9b 9c 9d 9f; the stale check ignoring the group: 9d; no wait after a normal exit: 9f; the pre-fix script with the rows grafted in: 9a 9b 9c 9d 9f), by the adversarial read's rows (no SIGCONT to the group: 9g; no `set +e` on the signal path: 9h; messages not best-effort: 9i), and by the PR review's (zombies counted as members: 9j; the release's redirect order: 9k; a fixed `--help` range: 10), 40/40 on macOS and odin; residuals: a process that leaves the group (`setsid`, nextest's per-test groups, which nextest stops itself) is not waited for; a wrapped command that prompts on the terminal stops, and the run waits silently until a signal, which the wrapper CONT-backs (owed t9/09); and a SIGKILL to the caller's group kills only the wrapper; the work keeps the lock until it ends (both kept by the operator's ruling of 2026-10-21 on the PR review).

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

**Measured correction (2026-10-21, odin trace, rr-fleet-lock-lifetime):** Ctrl-C WAS affected.
It reaches the whole foreground group, but bash starts a background command with SIGINT and
SIGQUIT ignored when job control is off (the wrapped tree showed `SigIgn 0x6`), so nothing under
the wrapper stopped; the wrapper forwarded the ignored INT and waited. A terminal hangup reaches
only the session leader (the wrapper, on a remote gate), and goes no further while it lives.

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
