# future/0217 — The re-root kits need python3

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The bash re-root kits (`tools/reroot/`) need a
> python3 that runs on every Mac and Linux seat they touch. On a Mac an
> unagreed Xcode licence stops `/usr/bin/python3`. The kits now refuse that
> case up front, and the runbook checks it before the ceremony. Removing the
> dependency spares the operator that step.
> **Related:** the re-root runbook (`docs/prds/release-readiness/reroot-runbook.md`
> §2, §3, §8, §13).

## What needs python3 today

All three are in `tools/reroot/lib.sh`:

1. **The flock probe** (`state_lock_free`). It tells a stopped seat from a
   running one by trying `daemon.lock`'s exclusive flock without blocking.
   bash has no flock, and macOS has no `flock(1)`.
2. **The lock holder** (`hold_state_lock`). The switch and the restore
   re-exec themselves under a python3 parent. The parent takes `daemon.lock`
   and hands the locked descriptor down, so a service manager cannot
   relaunch proxd on half-switched files.
3. **The authority-claim decode** (`authority_claim_hex`). It reads the root
   that a signed snapshot or grant set claims (protobuf field 3 inside field
   1). The switch's root-binding check compares that root with `--root-pub`.

`rehearse-loopback.sh` and `test-kits.sh` use python3 as well. They run on
the operator's Mac, not on a seat.

## The misreport this item started from

A dead python3 used to show up as another fault. The probe read the failure
as "held by a running proxd", the decode read it as "does not decode", and
the lock holder's re-exec exited with only python3's own error. The commit
that filed this item added a preflight to `lib.sh`. It runs before any of
the three, and on failure it refuses as itself:

    python3 does not run — on a Mac an unagreed Xcode licence does this (sudo xcodebuild -license)

`test-kits.sh` pins that refusal with a `PATH` stub `python3` that exits
non-zero.

## Shape

The design is open. The operator ruled 2026-10-12: keep python3 for now and
"fix it later for a better experience". Candidates: a subcommand of a binary
the seat already has (proxd, or the spike's `mesh_root`) for the probe, the
lock holder and the decode; or `flock(1)` on Linux, with a macOS-only
helper. Whatever replaces python3 must keep the lock held through every
write, which `test-kits.sh`'s `cp` shim proves today, and must keep the
root-binding check structural.
