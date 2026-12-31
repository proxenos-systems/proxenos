# future/0020 — Stale-socket recovery steals a live daemon's socket

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking; dev-loop footgun, the common trigger fixed at
> v1.0/8.4.
> **Note:** Dev-loop footgun; the common trigger is fixed — recorded at
> v1.0/8.4.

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

## Test-harness manifestation (resolved in tests; production still open)

The same steal bit the e2e suite under cargo-nextest. The v1.0/8.4 isolation
set `TMPDIR` to each test's state dir, but `default_socket_path` resolves
`${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/proxenos-${uid}.sock` — XDG_RUNTIME_DIR
takes **precedence** over TMPDIR. On any host where XDG_RUNTIME_DIR is set
(the devbox and the GitHub `ubuntu-latest` runner both set it), the TMPDIR
isolation was silently bypassed: every concurrent test daemon for one uid
bound the same `${XDG_RUNTIME_DIR}/proxenos-${uid}.sock`, stole it from the
others, and deleted it on exit — surfacing as flaky `not_found` / "discovery
file did not appear" failures across the daemon e2e suite (reproduced locally
under a 2-core `taskset`; isolating XDG_RUNTIME_DIR made 5/5 contention runs
green). Fixed by also pinning `XDG_RUNTIME_DIR` to the per-test state dir at
every daemon-spawn site (`DBUS_SESSION_BUS_ADDRESS` is left untouched so the
rootless systemd-user bus stays reachable for container creates). The
**production** liveness-probe fix above is still the open item — the test
isolation just stops the suite from tripping over it.

## The host agent door inherits this (gortyn/4.4, 2026-09-20)

Since the socket-location ruling the host agent door is the IPC socket's
sibling (`proxenos_ipc::agent_door_socket_path`), so it lives under the same
one-daemon-per-runtime-directory model — and inherits its gap. Two shapes:

- **The door's own stale handling is NOT this defect**: it classifies, probes
  and WARNs when something answered before it unlinks
  (`host_door::clear_stale_socket`). But no lock covers the path any more —
  before the move the door sat under the state dir and the `StateLock`
  covered it.
- **New with the move:** a second proxd for the same uid with a DIFFERENT
  state dir, the same runtime directory and NO `ssh_agent_forward_seat`
  steals the first daemon's IPC socket (the defect above) and then, because
  its key is unset, runs `clear_leftover_door_socket` on the sibling path —
  unlinking the first daemon's LIVE door. Before the move the two doors were
  state-dir-scoped and could not collide. The first daemon's door then answers
  nothing for new clients, which reads as an unset key; its `DoorSocket::Drop`
  identity check leaves a successor's socket alone.

The liveness probe above fixes both at the root: a second daemon that refuses
to steal the IPC socket never reaches the leftover clear. Severity unchanged —
the trigger is still an operator starting a second daemon by hand.

## The app's switch reaches it too (2026-12-30)

"Launch at login" in Settings starts the daemon of the default state folder without a look at who
listens (`enable` in the app's `launchd.rs` and `systemd.rs`; read in the code, not tried). So where
another daemon runs from another state folder, one click is enough; nobody has to start a daemon by
hand. Setup's button looks first since PR #1193 (`daemon_socket_taken`). The liveness probe above
cures the switch too; Settings then needs a line that says why nothing started.
