# future/0164 — Restarting a seat's proxd over the mesh drops the ssh that asked

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; the work completes, only the carrying session
> is lost. A mesh-only seat is reached over `ssh <seat>`, which rides the
> seat's own proxd, so anything that restarts that proxd cuts the session
> that asked for it. This covers a `selfhost update`'s swap, an arming
> restart and a disarm. At the gortyn/5 fleet-ops window, odin-dev's
> `selfhost update` swap completed (`current` moved, the service active,
> 0 restarts) and only the update's own tail was lost. gortyn/5.4's leg B
> therefore scheduled its two restarts from a transient unit
> (`systemd-run --user --on-active=2 … restart`) and reconnected. The
> reconnect probe after the disarm restart read the OLD daemon: its
> first `ActiveEnterTimestamp` was the arm restart's, and a later read
> showed the new one. A reconnect probe must check that the timestamp
> CHANGED, not that the unit is active.
> **Trigger:** the next `tools/selfhost` change, or a runbook step that
> restarts a seat over the mesh.
> **Related:** `docs/prds/gortyn/results/M5-fleet-ops.md` (finding 4),
> `docs/prds/gortyn/results/transcripts/M5.4-b-disarm.txt`,
> `docs/prds/gortyn/phase-1-grant-arming-runbook.md`.

## Why the timer can fire late

A transient timer's `AccuracySec` defaults to one minute, so
`--on-active=2` may fire several seconds after it was scheduled. The disarm
probe's first read came before the restart, which is consistent with that.
Cross-machine clocks were not compared: the scheduling stamp is the Mac's,
the timestamp odin-dev's.

## Options

- **`selfhost update` detaches its own restart** and prints the new
  daemon's `ActiveEnterTimestamp` on the next connect.
- **Update the arming runbook** to use `systemd-run --user --on-active=2
  --timer-property=AccuracySec=100ms`, then poll until `ActiveEnterTimestamp`
  differs from the pre-restart read. The
  [timer-property option](https://github.com/systemd/systemd/blob/v259/man/systemd-run.xml)
  configures the timer; `-p` configures the service instead.
