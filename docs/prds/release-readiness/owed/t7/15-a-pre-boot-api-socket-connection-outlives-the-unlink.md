# owed/release-readiness/t7/15 — A connection made to the Firecracker API socket before boot outlives its unlink
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A process that already runs as the user, or a sandbox given a bind
> reaching the state dir (WARNed at create), that connects to a Firecracker VM's API socket in the
> milliseconds before `InstanceStart` keeps the VMM's API for that VM's life. No new connection is
> possible once the VM runs (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), the residual of closing `owed/release-readiness/t7/09`; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: the stated exception is its own ticket)

## The gap

proxd unlinks `${state_dir}/fc/<id>/api.sock` right after `InstanceStart`
(`crates/proxenos-sandbox/src/backend/firecracker.rs`, owed t7/09, Fixed), so no new connection
reaches the VMM's API once the VM runs. The unlink removes only the name. A process that
connected in the boot window — from the VMM's socket appearing until `InstanceStart` — keeps its
connection, and through it the whole API (`PATCH /drives` re-pointing a drive, actions, machine
config) for the VM's life. proxd's own connections, one per PUT, are closed by then.

## Bounds

- Needs the same reach t7/09 named — a bind reaching `${state_dir}` (WARNed at create, N12) or a
  local process running as the user — and a connect inside the boot window (milliseconds; the
  VMM's socket appears in single-digit milliseconds and the boot PUTs follow at once).
- The window is per VM, at create; a VM already running cannot be reached anew.

## Candidate fixes (unverified)

- Boot from a config file (`--config-file`) with `--no-api`, so the VMM never listens; proxd's
  boot PUTs move into that file.
- Or run the VMM under the jailer, whose chroot keeps the socket out of any bind's reach (ADR 0023
  decision 6 keeps the jailer out today).
