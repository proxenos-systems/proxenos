# Harness-image measurement — the operator's rulings (2026-10-20)

The operator ruled on the findings of this measurement (`README.md` for Firecracker and AVF,
`hcs/README.md` for HCS) on 2026-10-20. Each ruling is paraphrased here; the verbatim record is
private. These are design rulings for the harness-image build. None of them changes shipped
behaviour.

## Firecracker and AVF findings (F1–F5)

- **R1 — flush before every stop (F1).** Every stop path flushes the image before the kill:
  destroy, wall-clock expiry, the last exec ending and an app stop. The flush is `syncfs` on the
  image mount only, bounded by a deadline set from measurement; on timeout the backend kills
  anyway and logs at WARN, so a hung guest never hangs a destroy. The user sees no prompt; the
  next launch's `e2fsck -p` repairs, and the docs say recent writes may be lost after a crash. The
  window the flush cannot cover (a proxd crash, reconcile of an orphan, power loss) is to be
  shrunk, measured first. The image lock is released only after the flush and the VMM's exit.
- **R2 — a follow-up measurement.** It measures the flush under write load and the window-shrink
  options (both required), plus an FC virtio-pmem/DAX arm and an AVF disk sync-mode arm.
- **R3 — FC `cache_type` is Writeback.**
- **R4 — AVF adopts the image through a format-naming attach (F3).** First check whether a newer
  `arcbox-vz` exists, or whether the vendored patch is fixed upstream; otherwise patch the vendored
  crate (a security review). The virtio-fs folder on AVF is the fallback only if the experience
  is too poor. The direction is a per-sandbox file, consistent across tiers.
- **R5 — AVF lock shape (F2).** proxd takes `try_lock` as a pre-check (a typed refusal), releases
  it, and lets VZ's own exclusive lock cover the run. The residual is documented; VZ's error text
  is not mapped.
- **R6 — FC lock shape.** The VMM is the only lock holder, with a test that the running VMM
  holds the lock.
- **R7 — the image on every tier.** Harness data is a distinct concept from the workspace: FC
  adopts now, AVF per R4, HCS on its numbers (`hcs/`).
- **R9 — one docs PR** carries the transcripts and this record.
- **Encryption.** Not in the first build; owed `t4/04` stays owed.
- **File name (amends design Q6).** HCS uses `harness_image.vhdx`: the Hyper-V worker takes the
  format from the extension and refuses the extensionless file (`hcs/`, F-3). FC and AVF keep the
  extensionless `harness_image`.

## HCS findings (H1–H5, F-7)

- **H1 — a failed setup keeps its sandbox.** As today for the managed harness folder: when recipe
  setup fails, the sandbox stays up for inspection and keeps the image, and a relaunch is refused
  until it is destroyed. The relaunch refusal gains the holding sandbox's id and the destroy
  command. R1's flush removes the main cause (a torn install after an unflushed stop).
- **H2 — no error mapping for the Hyper-V worker's sharing violation**, following R5. The
  opaque `internal` reaches no shipped configuration: a second launch in one daemon is refused by
  the harness-folder guard, and a restarted proxd reconciles orphans before it serves. Only two
  proxd processes on one account sharing the per-account collection reach it (`future/0250`). The
  design's lock residuals record this.
- **H3 — the per-VM ACE is revoked on every exit path.** Reconcile also removes ACEs of VMs that
  are not running, and each path has a test.
- **H4 — HCS lock shape.** proxd holds a READ-access handle on the image (sharing read and write,
  not delete) plus an exclusive one-byte `LockFileEx` at `0x7FFFFFFF_FFFFFFFE`, for the daemon's
  life. A read-write handle makes the worker refuse the attach. Design §2.2 gains the open mode.
- **H5 — Defender flags the unsigned helper.** Filed as owed `t9/05` (gates the public release).
- **F-7 — the helper stays LocalSystem.** Narrowing it to Hyper-V Administrators was dropped for
  now; the least-privilege work is owed `t6/01`.
