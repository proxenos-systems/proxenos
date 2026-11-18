# owed/release-readiness/t9/09 — a terminal prompt inside a fleet-locked command stops it until a signal
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing for a user or tester. A prompt inside a fleet-locked command stops
> it until a signal; no wrapped command prompts today, by the item's own list
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-fleet-lock-lifetime builder, by the operator's ruling of 2026-10-21 on the PR review of the t9/06 fix

## The gap

Since `owed/release-readiness/t9/06` was fixed, `fleet-lock.sh` runs the wrapped command in a
process group of its own, which is not the terminal's foreground group. A command in it that opens
the terminal to prompt stops: SIGTTIN on a read, and SIGTTOU on the `tcsetattr` a passphrase prompt
makes even with `tostop` off (measured on macOS, 2026-10-21). The wrapper's `wait` does not see the
stop, so the run waits silently, holding the lock, until a signal; the wrapper sends SIGCONT after
forwarding any signal, so Ctrl-C or `kill -TERM <wrapper pid>` ends it.

What prompts under the lock in practice:
- a `git push` wrapped in the mac-dev lock, if ssh asks for a key passphrase or a host-key
  confirmation, or git asks for credentials. Today's pushes do not prompt: the origin is https and
  the credential helper is `osxkeychain`, and ssh keys are agent-served;
- `sudo` asking for a password inside a wrapped command (nothing in `scripts/gate.sh`,
  `.githooks/pre-push` or `remote-gate` calls it today);
- `pinentry-curses` or any other curses prompt.
The pre-push path (`gate.sh avf` taking the lock itself) runs nothing that prompts, so it is not
affected as long as its suites stay non-interactive.

## The fix this would take (candidate, unverified)

While the wrapper holds the terminal's foreground, hand the foreground to the work group for its run
(`tcsetpgrp`, for example through `perl -MPOSIX`, on both macOS and Linux) and take it back
afterwards: prompts then work, and Ctrl-C goes to the work group directly. Every path that ends the
run (a normal exit, each forwarded signal, a SIGKILLed wrapper leaving the terminal pointed at a
dead group) needs restoring and its own self-test row. New mechanism and a new tool dependency, so
not inside the t9/06 fix (rule B).
