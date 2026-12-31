# future/0137 — a mesh-configured proxd spends its whole shutdown drain

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. On SIGTERM a `proxd` with a `[mesh]` table waits
> out the full 30 s graceful drain and then aborts its remaining tasks, with or
> without an agent door configured. Shutdown always completes and nothing is
> lost; every stop and restart of a mesh seat is 30 s slower than it needs to
> be. Measured during the gortyn/4.6 review's minors batch (2026-09-23) and
> filed by the operator's ruling of the same day.
> **Related:** [future/0128](./0128-an-idle-pre-handshake-connection-holds-graceful-shutdown-for-the-full-drain.md)
> (the same symptom from an idle IPC connection — not yet shown to be the same
> cause), `crates/proxenos-daemon/src/main.rs` (the shutdown drain),
> `crates/proxenos-mesh/src/supervisor.rs` (`MeshSupervisor::run`),
> `crates/proxenos-daemon/tests/integration/host_door_e2e.rs` (the rig that
> measured it).

## What was measured

The hermetic real-daemon host door test (`host_door_e2e`, gortyn/4.6 review
F-70) starts a memory-backend `proxd` with a relay-less, discovery-less
`[mesh]` table and no snapshot, then sends SIGTERM. The daemon logs
`drain timeout; aborting remaining tasks` after the 30 s drain, and iroh logs
`Endpoint dropped without calling Endpoint::close`. The same rig without the
door configured behaves the same, so the door is not the cause. The test waits
45 s for shutdown because of it.

The iroh line says the mesh endpoint was dropped by the abort rather than
closed during the drain, which points at the mesh supervisor's task not
finishing when the shutdown token is cancelled. That is an inference from the
log, not yet traced.

## What the endpoint fix changed (2026-12-21, read, not run)

- **The iroh line proves less than it seemed to.** Before #1001, `MeshSupervisor::run`
  never closed its endpoint, so a supervisor that ended normally left the same
  `Endpoint dropped without calling Endpoint::close`. The measurement above does
  not show that its task outlived the drain. Since #1001, `run` closes the endpoint
  itself after its tasks have ended, so the 30 s should be measured again before
  anything is traced.
- **One task that does not watch the stop is known.** A redial that waits out its
  backoff (the task `reconcile_redials` spawns, `crates/proxenos-mesh/src/supervisor.rs`)
  sleeps without watching the shutdown token. A seat with a peer it cannot reach
  can therefore use the whole 5 s that `run` gives its tasks, and its endpoint's
  close is then started but not waited for. The closes `run` queued for its
  connections have had those 5 s to go out.
- **The likely fix** is a shutdown arm on that sleep. It explains 5 s, not the 30 s
  measured above.

## The dial, and an old login item on a Mac (2026-12-28, read, not run)

- **An arm on the sleep is not enough.** After the sleep the same task dials, for at
  most 30 s (`DIAL_BOUND`), and the dial does not watch the stop either. It needs a
  shutdown arm too. Six tests that now and then take just over 5 s fit this wait
  ([t13/221](../prds/release-readiness/owed/t13/221-a-test-of-the-kept-member-list-takes-five-seconds-on-windows-now-and-then.md)).
- **On a Mac with an old login item, 5 s is all the time there is.** launchd kills
  `proxd` 50 s after its SIGTERM (`ExitTimeOut` in both plists), but 5 s after it on an
  install registered before that setting, until it is registered again. A seat there
  with a peer it cannot reach can spend all of it on this wait, and the store's close,
  which comes after the drain, may not be reached.

## Relation to future/0128

0128 is an idle pre-handshake IPC connection holding the drain, because the
dispatch loop's first-frame read has no shutdown arm. This rig holds no idle
IPC connection of its own once the daemon is up, and the iroh warning is
specific to the mesh, so the two look different; showing that is part of this
item. If they prove to be one cause, fold this into 0128.

## Shape of a fix

Trace which task survives the shutdown token on a mesh seat (the supervisor
loop, its relay-op executor, or a transport task), give it a shutdown arm,
and close the endpoint explicitly in the drain. Then shorten the rig's wait
back to the usual 10 s, which becomes the regression pin.

## Triggers

- Any restart-sensitive work on mesh seats (fielding, upgrades).
- A fix to future/0128, which should re-measure this.
