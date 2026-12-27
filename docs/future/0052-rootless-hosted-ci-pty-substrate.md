# future/0052 — Rootless hosted-CI in-container PTY substrate gap

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the container tier is
> gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)), and this test with it.
> The same drive runs on the micro-VM (`live_fc_pty_attach_interactive_session`), where the guest
> has its own kernel and its own `/dev/pts`. The text below is as it was filed.
> **Kind:** limitation
> **Severity:** low
> **Blocking:** Not blocking; a hosted-CI live-test coverage gap only — the
> PTY path is devbox-proven (v1.0/phase-10). Fix = a rootless-container
> devpts/landlock substrate hosted runners accept.
> **Note:** Live-test coverage gap on hosted CI only; the feature works on
> the devbox and macOS — recorded when nextest CI first ran the Linux PTY
> twin.

## What

`live_linux_pty_attach_interactive_session` (`crates/proxenos-daemon/tests/integration/attach_live_e2e.rs`)
— the v1.0/8.1 acceptance-#1 live PTY drive (`common::drive_live_pty_attach`) —
**fails on the GitHub-hosted `ubuntu-latest` rootless runner** while passing on
the x86_64 devbox. The sandbox *creates* fine (the unprivileged-userns container
boots; the other `native_linux` container tests pass on the same runner), but the
in-container PTY allocation dies during setup. The observed signature:

```
proxenos-agent-entrypoint: landlock: skipping absent device /dev/tty: failed to open "/dev/tty": No such device or address (os error 6)
proxenos-agent-entrypoint: peer closed or recv error: read length: failed to fill whole buffer
Error: connect attach session / i/o error: No such file or directory (os error 2)
```

The `/dev/tty` line is a **red herring**: it appears verbatim on the devbox too,
where the test PASSES even with no controlling terminal anywhere in the process
tree (the agent runs as the container PID-1 init, which has no controlling
terminal in either environment; the writable-device landlock rule for `/dev/tty`
is best-effort-skipped, harmlessly, in both). The real failure is downstream — the
agent dies setting up the ptmx/slave pair — and is specific to the hosted runner's
rootless devpts/landlock kernel substrate.

## Why it is not fixed now

It is **not reproducible on the devbox**, the only Linux host with a real base
image available here. The devpts mount (`oci_spec.rs`, added at v1.0/8.1, commit
`27a27de`) and the `/dev/pts` + `IoctlDev` landlock grant (`linux.rs`
`DEFAULT_WRITABLE_DEVICES`) are correct for the kernel-7.0 / landlock-ABI-5 devbox,
where the drive passes headless. The hosted runner differs in kernel version and
rootless devpts/landlock-ABI behaviour, and blind changes to the
security-sensitive `oci_spec.rs` / `linux.rs` for a gap that cannot be observed or
verified here would risk the seccomp/landlock posture — exactly what must not be
guessed at.

So the live PTY drive is gated **opt-in** behind `PROXENOS_LIVE_PTY_TESTS`
(`common::live_pty_skip_reason`, mirroring the `PROXENOS_LIVE_INTERNET_TESTS`
idiom): hosted CI leaves it unset and skips cleanly; the devbox exports it and
runs the full attach. The skip is loud (it prints the reason and this doc
reference) and never silently passes — the test either runs the real attach or
announces the skip.

## The fix when it lands

Reproduce the failure on the target kernel — on a self-hosted/privileged Linux
CI lane (the **root-mode / rootless-operationalization coverage** item in
`docs/release-engineering-followups.md`, ADR 0008) or by matching the
`ubuntu-latest` kernel + rootless userns mapping locally. Walk the agent's PTY
setup forward (ptmx open → `TIOCSPTLCK`/`TIOCGPTN` → slave open → `TIOCSCTTY`)
under that kernel, identify the layer that `EPERM`/`ENOENT`/`EACCES`s (most likely
a rootless devpts `newinstance`/`ptmxmode` behaviour or a landlock-ABI device-ioctl
difference), and apply the minimal substrate fix as a security-reviewed change.
Then drop the `PROXENOS_LIVE_PTY_TESTS` gate (or wire it into the same privileged
lane that runs the root-mode coverage), restoring the live PTY twin to the default
hosted gate.

This belongs to the same pre-1.0 rootless-operationalization bucket as the
degraded-host warn/ack and root-mode-coverage work (ADR 0008).
