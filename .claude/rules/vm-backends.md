---
paths:
  - "crates/proxenos-sandbox/**"
  - "crates/proxenos-hcs/**"
  - "crates/proxenos-avf/**"
  - "crates/proxenos-hcs-helper/**"
  - "crates/proxenos-ipc/**"
  - "crates/proxenos-agent-entrypoint/**"
  - "crates/proxenos-daemon/src/main.rs"
  - "crates/proxenos-daemon/tests/integration/windows_daemon_e2e.rs"
  - "crates/proxenos-daemon/build.rs"
  - "crates/proxenos-ssh/build.rs"
  - "crates/proxenos-ssh/src/main.rs"
  - "crates/proxenos-test-client/build.rs"
  - "crates/proxenos-test-client/src/main.rs"
  - "crates/proxenos-doctor/build.rs"
  - "crates/proxenos-doctor/src/main.rs"
  - "assets/firecracker-guest/**"
  - "assets/windows-guest/**"
  - "third_party/p9/**"
  - "proto/hcs_helper.proto"
  - ".github/workflows/ci.yml"
  - ".github/workflows/branch-bundles.yml"
---

# VM backends (Firecracker + Windows HCS) — invariant headlines (path-scoped)

Headlines only. Full normative text: `docs/architecture/invariants.md` §"Linux
micro-VM sandbox — Firecracker backend" + §"Windows native sandbox — HCS
Linux-UVM backend". Maintenance: a new headline for this subtree goes HERE,
never into CLAUDE.md; CLAUDE.md keeps only cross-cutting rules.

macOS AVF (`crates/proxenos-avf/**`) loads this file for the shared VM-backend
rules; its existing headlines live in CLAUDE.md's checklist (§Sandboxing: the
vsock split, AVF mounts, the binding pin), and a new AVF headline goes here.

### macOS AVF
- AVF (off behind `AVF_HARNESS_IMAGE`): the harness image attaches by path as `/dev/vdb` with
  named modes (`.full`/Automatic); the pre-check `LOCK_UN`s its descriptor before the attach and
  proxd confirms after the start that the judged file is held (by the framework, barring a
  same-uid holder of its descriptor: #804's recorded residual); D9 flushes images before proxd
  exits.

### Linux micro-VM sandbox — Firecracker
- The Firecracker backend (ADR 0023) is the third VM twin, and Linux's only one,
  behind the frozen registry — one external micro-VM per sandbox; its
  reconcile runs at every start, also without the tier, on rows and on records
  `fc/<id>/vmm`: identity-checked `killpg` then orphan (check-then-signal,
  `owed/release-readiness/t11/02`); `destroy` signals and observes the VMM
  only through the pidfd taken at spawn (a process, not its group — the group
  is the VMM alone, live-guarded; a jailer re-opens it); no `unsafe` but the
  one `pre_exec` that keeps the image lock's descriptor across exec. (2026-09-28:
  `create` gained the `SshDial` id, gortyn/phase-5 — by recorded ruling.)
  (2026-10-20: gained the sibling `exec_in_until`,
  `owed/release-readiness/t13/03` — by recorded ruling; `exec_in` unchanged.)
- Host `Bind`s ride the in-daemon 9p share plane (a read-only one is refused
  every change host-side: the server's `EROFS`, then landlock);
  each share takes one connection for its VM's life, served on a
  dedicated landlocked thread, refused at create where landlock cannot be ARMED
  (the LSM's answer, never a kernel-version parse) or the source is missing, no
  folder, a link or gives no answer in 30 s; names, attribute changes and the
  symlink policy (ADR 0027: no link or folder moves nearer to the root, `EXDEV`)
  are the vendored `p9`'s own checks.
- The share ceiling and the descriptor budget are ONE change: the bounded fid
  table, the per-share reservation and `NOFILE_TARGET` move together, and a
  create that cannot reserve refuses with the existing `unavailable` code.
- The per-VM mux accept loops (control/egress/inference/drop/9p) share the
  IPC listener's fault classification (`proxenos_ipc::UnixAcceptSupport`);
  only a fatal `accept(2)` ends one, and never silently (WARN); the 9p one also
  ends with its one connection.
- A Firecracker guest's relays send their bytes in length-marked pieces, greeting
  first, an empty piece as the end (Firecracker swallows a half-close); proxd
  refuses a data connection without the greeting; both sides change together
  (`pieces.rs`).
- VM-OOM evidence is the per-VM SLICE's `memory.events`, never the scope's
  (systemd GCs the scope ~10 ms after exit and the kernel's notify throttle
  drops the `oom_kill` wake — no watcher works); the supervisor samples the
  slice at exit. On unsuccessful exits, unreadable evidence adds the
  `BackendError` suffix, or WARNs when a destroy hint preserves `Killed`.
  Reconcile stops the slices of surviving sandboxes; its EMPTY-leftover sweep
  holds the same per-uid flock as placement.
- Pre-placement cgroup failures degrade; from the request to systemd onward,
  failure kills/reaps the VMM and rolls back the scope/slice before create
  fails, a scope without its limits included. As root nothing is placed (WARN).
  Lock acquisition failure never proceeds unlocked. Failed spontaneous
  child waits record `BackendError`, never a fabricated successful exit.
- The harness role is a second drive (the recipe's harness image, rw, never root,
  `Writeback`); the VMM inherits proxd's flock descriptor and is its ONLY holder,
  the drive attached through it. A future jailer that closes inherited fds or
  chroots the drive path breaks this (N4). `api.sock` is unlinked after
  `InstanceStart`.

### Windows native sandbox — HCS Linux-UVM
- One Hyper-V micro-VM per sandbox via HCS behind the frozen registry (ADR
  0013, the AVF twin; 2026-09-28: `create` gained the `SshDial` id, gortyn/5;
  2026-10-20: gained the sibling `exec_in_until`,
  `owed/release-readiness/t13/03` — by recorded ruling; `exec_in` unchanged.);
  three per-UVM HvSocket ports mirror the vsock split; `proxenos-hcs` is the
  tier's sole NEW allowed-`unsafe` crate (Windows-only).
- Privilege split: the per-user daemon NEVER runs as SYSTEM/elevated for HCS —
  the narrow `proxenos-hcs-helper` (LocalSystem floor) owns the lifecycle over
  a scoped named pipe it owns (its own token user), which the daemon's
  `connect_pipe` owner check admits; HvSocket bind is SDDL-principal-gated.
  The helper refuses a VM document that lists a share or names a RAM disk.
- The helper ends a VM by its id only if Windows lists it with the owner `proxenos`,
  or without an owner while this helper process made it and holds it; any other is
  left alone with an error, and "gone" is said only of a VM that Windows does not list.
- The Windows programs (the helper, `proxd`, `proxenos-ssh`, `proxenos-test-client`,
  `proxenos-doctor`) start Windows' own programs by full path and take DLLs from the
  system folder only, never from beside themselves. The helper installs no helper
  and registers no `proxd.exe` that another account can change.
- The HOST named pipe is SDDL-scoped too (owner SID + `LocalSystem`, never the
  default DACL); `PeerInfo.sid` carries the client principal and the `"0"`
  placeholder is retired — an unreadable credential drops the client; a living
  listener keeps its last instance open until the next one stands, an instance
  past its connect takes no second client, and an empty slot claims the name only
  as a first instance.
- Windows reconcile shuts helper-owned UVMs down BEFORE orphaning; a pass that
  keeps failing is a bounded-retry DEGRADED START (rows stay active, one loud
  WARN, the daemon starts) — never a refusal to start.
- The guest boots a read-only ext4-in-VHDX rootdisk over SCSI (1 GiB floor).
  Reached by `NativeVm` only: harness role = the
  recipe's harness image on SCSI LUN 1 (per-VM write ACE set by proxd, never
  the helper; READ handle + `LockFileEx`); workspace = vp9fs share when
  supplied (the one 564 port; the helper adds it after the start with the
  user's own token, never without), guest tmpfs otherwise.
