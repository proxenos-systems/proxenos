# future/0019 — PTY reattach after client disconnect

> **Status:** Open
> **Kind:** deferred-feature
> **Severity:** low
> **Blocking:** Not blocking v1.0 (deliberate scope cut, v1.0/8.1); client
> disconnect = SIGHUP hangup, no daemon-side reattach. Since #459
> (2026-10-01) `sandbox attach --tmux` keeps a session guest-side on the
> macOS AVF, Linux container and Linux micro-VM tiers; the Windows HCS
> guest has no tmux. Trigger (daemon-side reattach) = an operator-facing
> reattach need tmux cannot meet (the app's pane, scrollback, a guest
> without tmux).
> **Note:** Deliberate v1.0 scope cut, recorded at v1.0/8.1.

## What

A `SandboxAttach` (IPC tag 91) session is bound to its connection: when the
client disconnects — deliberately or by crash — the daemon hangs the guest
terminal up (`PtyClose` → the entrypoint closes every master fd → SIGHUP to
the child's session) and the interactive exec dies. There is no way to
reattach to a still-running interactive exec, and no daemon-side scrollback
buffer to replay on a later attach.

## Why deferred

The v1.0 consumer set is the operator's own terminal (`proxenos-test-client
attach`) and the phase-8 app's xterm.js pane — both local, both short-lived
relative to the sandbox, and both fine with "disconnect = hang up" (it is
exactly what closing a terminal-emulator window does to a local shell). A
reattach needs three new pieces, each with real design weight:

1. **Session identity decoupled from the connection** — an attach handle that
   outlives its transport, with an authorization story for the re-claimer
   (today the mode-switched connection IS the session; no handle exists to
   steal or leak).
2. **Daemon-side output buffering** while detached (size/eviction policy, and
   what "missed output" means for a TUI that repaints from escape sequences).
3. **Hangup policy split** — distinguishing "client vanished, keep the exec"
   from "client closed it on purpose," which today is structurally one event.

## Trigger to revisit

A remote-operator surface (v2 territory: the app talking to a non-local
daemon) or a v1.x request for long-lived interactive sessions that survive a
laptop sleep. If it lands, the natural shape is an attach-handle table beside
`active_attaches` plus an explicit `Detach` client frame — the wire tags for
both extend append-only (AttachClientFrame/AttachServerFrame oneofs are clean
extension points).

## 2026-10-01: tmux is a partial answer, guest-side, on every Unix tier

**What #459 gives.** `proxenos-test-client sandbox attach --tmux[=SESSION]`
starts or rejoins a tmux session in the guest. A dropped attach still hangs
up what it attached, but that is the tmux client; the session's shell lives
on, and the next `--tmux` attach rejoins it. tmux and `ncurses-term` ship in
all three Unix guest images: the macOS AVF guest (`assets/macos-guest/`),
the Linux base image the container tier (`native_linux`) runs on
(`assets/base-image/`), and the Firecracker guest (`assets/firecracker-guest/`).
The socket goes in each tier's writable tmpfs, chosen by the client from the
sandbox's kind: `/run` in the AVF guest (`-S`), and on Linux tmux's own 0700
`/tmp/tmux-<uid>/` (`-L proxenos-<session>`) on the container tier (its OCI
`/tmp` tmpfs, now in that tier's landlock write set) and in the Firecracker
guest (a `/tmp` tmpfs the backend now mounts, at half the guest's RAM, unless
the recipe mounts anything at or under `/tmp`; the same PR made PTY attach
work there at all: devpts and `/dev/ptmx` in the guest's init). The
live test `drive_live_tmux_reattach` runs on each tier
(`live_macos_tmux_session_survives_a_dropped_attach`,
`live_linux_tmux_session_survives_a_dropped_attach`,
`live_fc_tmux_session_survives_a_dropped_attach`): the shell's variable
survives a dropped attach, exactly one client remains after the reattach, and
UTF-8 draws. tmux needs no syscall outside the container profile or the
Firecracker in-guest allow-list: traced on x86_64, the three it touches that
neither list allows (`rseq`, and ncurses' `setfsuid`/`setfsgid` around its
terminfo opens) are denied with EPERM and tmux carries on.

**2026-12-28.** The Linux container tier and its base image are gone (ADR 0039). tmux ships in the
two Unix guests that are left, the macOS and the Firecracker one. What this section says of the
container tier, its image, its `/tmp`, its live test and its syscall profile, is a record.

**What remains.**
- The Windows HCS guest (`assets/windows-guest/`) ships no tmux, and the
  client refuses `--tmux` there before minting anything. Not ruled a
  pre-release item.
- The daemon-side reattach this item describes: an attach handle that
  outlives its connection, daemon-side scrollback, and a hangup policy that
  tells "vanished" from "closed". tmux is a guest-side workaround: it needs
  tmux in the guest, any process in the sandbox can drive its session, and
  the app's terminal pane gets nothing from it.

## Daily use through the app's pane (hermes-daily S4, 2026-10-04)

The trigger above names the app's pane; this is that case, measured
(`docs/prds/gortyn/results/hermes-daily.md` §S4, event 3):
- Closing the pane hung Hermes up; reattaching started a fresh `hermes` on an
  empty screen.
- Hermes's own `/resume <id>` brought the conversation back in place, with
  the same session id. So the harness's state survives; the terminal's does
  not.
- **A pane closed mid-turn loses that turn.** The prompt and the tool call
  were saved and the tool result never was; after `/resume` the unanswered
  prompt was not shown. Recovery is to ask again.
- The hangup was audited as `sandbox.exec_failed reason=child_spawn
  detail=exit_code=120`, the wrong reason for a hangup (below).
- S3's interactive runs went through the CLI's `sandbox attach
  --tmux=hermes` instead, which keeps the session across a dropped attach;
  the app's pane gets nothing from it.

**The hangup's audit reason.** Both exec paths audit `child_spawn` for any
exit other than "no signal and exit code 0" (pipe:
`crates/proxenos-sandbox/src/backend/control_host.rs:647-654`; PTY:
`crates/proxenos-sandbox/src/backend/control_channel.rs:221-256`), so a
closed pane or a quit app reads as a spawn failure. The 120 is the child's
own exit status after SIGHUP (the entrypoint reports `status.code()`,
`crates/proxenos-agent-entrypoint/src/linux.rs:2028-2035`); a genuine spawn
failure arrives as `(-1, 0)` (`linux.rs:1996-2003`). S1b's two `attach
--tmux` detaches were likewise `exec_failed`, not `exec_completed`. The
`sandbox.*` reason set is append-only, so a fix adds reasons rather than
renaming one: a `child_exit` for a nonzero exit, keeping `child_spawn` for a
spawn that failed, and, on the PTY path, a hangup reason when the exit
followed a `PtyClose`, which the daemon knows it sent. Trivial; it belongs
with whichever change next touches exec auditing.
