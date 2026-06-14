# 0020 — Stale-socket recovery steals a live daemon's socket

**Severity:** low (dev-loop footgun; the common trigger is fixed — recorded
at v1.0/8.4)

## What

`Listener::bind` (`proxenos-ipc/src/listener.rs`) treats `AddrInUse` as a
stale socket left by a dead daemon: it unlinks the path and rebinds. It never
checks whether the previous owner is still alive. A second proxd for the same
uid therefore *steals* the socket from a running daemon — the live daemon
keeps serving its established connections on the orphaned listener fd, but no
new client can connect, and when the second daemon exits its `Drop` removes
the socket file entirely. The live daemon's own discovery file keeps pointing
at the now-missing path, so the failure reads as "daemon not running" while
the daemon is, in fact, running.

Observed live 2026-06-12 (v1.0/8.4): `cargo test --workspace` with a dev
daemon up — the daemon e2e suites spawn proxd with tempdir state dirs but
(then) inherited `TMPDIR`, so every spawned daemon collided with the dev
daemon's `${TMPDIR}/proxenos-501.sock`.

## Why it is not fixed now

The common trigger is gone: the e2e harnesses now pin `TMPDIR` to the test's
own state tempdir (v1.0/8.4), so the suite never touches the per-uid dev
socket. What remains is the narrow case of an operator starting a second
daemon by hand — which today silently disables the first instead of failing
loudly.

## The fix when it lands

Before stealing on `AddrInUse`, probe liveness: try connecting to the
existing socket. If the connect succeeds (something answers), **fail the bind
loudly** ("a daemon is already running for this uid") instead of unlinking;
only an ECONNREFUSED (a true corpse) justifies the steal. An flock-based
pidfile beside the socket is the belt-and-braces variant if connect-probing
proves racy. Pre-1.0 nice-to-have; pairs naturally with the launchd-helper
work (v1.0/8.6), where double-start protection becomes an actual product
concern rather than a dev-loop one.
