# Harness home as a per-recipe disk image — HCS measurement (2026-10-20, mjolnir)

The HCS half of the harness-image measurement. It is a measurement only: product changes lived on the
scratch splice branch `scratch/harness-image-splice-hcs`, which was never pushed.

Arms (all on the HCS backend, the seeded pi recipe or its `--tier container` copy):
- **IMG:** `NativeVm` with the splice on: the harness role is an ext4 filesystem on a dynamic VHDX at SCSI
  controller 0 LUN 1 (`/dev/sdb`).
- **NVM:** `NativeVm` today: the harness role is a 1 GiB guest tmpfs.
- **NATIVE:** `Native` today: the harness role is the managed harness folder over vp9fs, with a host
  workspace.

The design's PROPOSED margins are references, not gates:
- against NVM: image ≤ max(1.5× NVM, NVM + 1.0 s);
- against NATIVE: image ≤ max(1.1× NATIVE, NATIVE + 0.3 s).

Nothing here says "adopt" or "reject".

## Files

- `summary.txt`: `method/analyze.py hcs` over `hcs-rounds.log` (rounds 2-6 counted, round 1 the pilot).
- `hcs-rounds.log`: every sample line of the timing rounds, scrubbed.
- `hcs-feas.log`: F-4 (M5 and the auto-grant probe), F-5 (X1-HCS), the F-6 loss window, W6 with a sync, and
  W8a recovery.
- `hcs-x1b.log`: the X1.3 re-run (proxd killed with its VM alive).
- `hcs-f7.log`: the F-7 runs (helper as LocalSystem; as its virtual account, without and with Hyper-V
  Administrators).
- `hcs-feasibility.txt`: F-1..F-3, the lock-shape probe, the F-4 control, the filtered-token side check and
  the torn-image probe, with the Hyper-V worker events each cites.
- `hcs-verify-report.md`: the fresh verifier's instrument report.
- `hcs-build.txt`: the splice heads, the guest archives and the binary digests.
- `method/`: the exact scripts.
  - `runner-hcs.sh` (git-bash on mjolnir; Windows `python -I` stands in for jq) drives a scratch release
    proxd through `proxenos-test-client recipe launch --exec`.
  - `daemon.ps1` starts each scratch proxd UNELEVATED: `limited.ps1` gives it a Safer NORMALUSER token at
    Medium integrity. `start.ps1` detaches a phase via WMI so it outlives the ssh session.
  - The stages are the FC/AVF ones (`stages/`), with the HCS prelude (`/dev/sdb`, and `HH_DISK` read from
    `/dev/.proxenos-disk.txt`, since `/run` is the read-only rootfs there).

Scrubbing: ANSI codes are stripped, the machine SID's domain part reads `S-1-5-21-<mjolnir>`, and
`C:\Users\Dustin` reads `%USERPROFILE%`.
