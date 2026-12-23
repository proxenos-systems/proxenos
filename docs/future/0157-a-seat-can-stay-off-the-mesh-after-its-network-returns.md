# future/0157 — A seat can stay off the mesh after its network returns

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Does not block a beta or the release (operator ruling rr-recheck-gates-2,
> 2026-12-23, in the terms of rr-t13-02-gate-1 for its near twin,
> `owed/release-readiness/t13/02`): it stays open and is watched. A new sighting is fixed when it is
> seen and does not make it a blocker again. A decision on it is due by the full public app store
> release. It was **Gate BETA** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Not blocking the
> 0.27.2 rollout (operator ruling 2026-09-28: the rollout continues). Seen once,
> on mac-dev, in 2 Wi-Fi drops on 0.27.2 (the 1 drop on 0.27.1 recovered). The
> seat stays off the mesh until proxd restarts, at ~0 % CPU. That is far cheaper
> than the future/0121 spin 0.27.2 removes, and a restart cures both. Cause
> unknown. The coordinator dial is bounded since 2026-10-12 (our own gap,
> closed whatever the cause); the bound alone does not cure the stall.
> **First flagged:** the 0.27.2 rollout's drop test on mac-dev, 2026-09-28.
> **Owner:** founder.

## What happened

mac-dev on `cdd25b1` (0.27.2: iroh 1.2.0 vendored with the future/0121 dedup),
up 8 h. A scripted drop turned its Wi-Fi off at 17:42:40Z and back on at
17:45:42Z. The default route was back 5 s later.

| time (Z) | mac-dev (`proxd.out.log`) | fsn1 (agora journal, `events.jsonl`) |
|---|---|---|
| 17:42:41 | `Lost connection to relay server: Local IP no longer valid` | relay `disconnect` 17:43:01 |
| 17:42:41 → 17:45:33 | relay `Failed to connect … Resolve failed` every ~25 s; peers `gone` (17:43:13–14, `timed out`); `coordinator_disconnected` 17:43:14 | `coord_conn_closed` 17:43:14.97 |
| 17:45:59 | nothing | relay `allow` (connection 3060), held from then on |
| 17:46:00.56 | nothing | `coord_conn_opened` for mac-dev |
| 17:46:30.56 | nothing | `coord_conn_closed`, exactly 30 s later, never reopened |
| to 18:10 | no iroh or mesh line at all: no relay retries, no net_report probes, no presence transitions; IPC `Broken pipe` ×5 every 18 s (365) | — |

20+ minutes after the network returned, `fleet status` still read the
coordinator disconnected and every peer `gone`. Meanwhile:
- proxd was at 0.0 % CPU, answered IPC (`fleet status`, `/healthz` 200) and
  routed local inference;
- it held an ESTABLISHED TCP connection to fsn1:443 from its current LAN address;
- the host resolved `fsn1.relay.proxenos.systems` normally.

A 5 s stack sample showed every tokio worker parked and no thread inside
iroh: something is waiting, not blocked. `launchctl kickstart -k` of the same
binary recovered in 5.4 s: `coordinator_connected` 0.6 s after
`mesh_started`, all three peers `up`, the `Broken pipe` bursts gone.

## The comparison runs (same script, same seat, same afternoon)

| drop | build | recovery after the network returned |
|---|---|---|
| 1 (17:42Z) | 0.27.2 `cdd25b1` | never (20+ min); restart cured it |
| 2 (18:14Z) | 0.27.1 `5de83ef7`, iroh 1.0.1 | peers +17 s, coordinator +18 s |
| 3 (18:33Z) | 0.27.2 `cdd25b1` | peers +16 s, coordinator +17 s |

One stall in two drops on 0.27.2, none in one drop on 0.27.1. That is not
enough runs to call it a regression. 0.27.1 has a sibling failure of its own:
on 2026-09-26, after a LAN IP change, its relay DNS stayed stuck (`Resolve
failed`, 84 times over 66 min) until a restart. The shapes differ: there the
relay never came back; here the relay came back and the dials did not. In none
of the three runs did proxd's CPU pass 12 % or log an `ENOBUFS`.

The `Broken pipe` bursts appear during every outage (45 in each of the two
drops that recovered) and stop once the mesh is back. They follow the fault
rather than cause it.

## What we know, and what we do not

- **The relay recovered and the dials did not.** fsn1 re-admitted the relay
  session 17 s after the network returned. Every later attempt to reach a peer
  or the coordinator failed without a log line.
- **Presence redials were bounded; the coordinator dial was not** (it is since
  2026-10-12, below). The redial
  task wraps its dial in a 30 s `tokio::time::timeout`
  (`crates/proxenos-mesh/src/supervisor.rs`, "Bound the attempt"), and logs a
  failure at `debug` only, so 20 minutes of failing redials would print
  nothing at `info`. The coordinator loop (`crates/proxenos-mesh/src/coordinator.rs`)
  awaited `transport.dial_with_relay(…)` with no bound. A dial that never
  resolves parks that loop for good: no retry, no log. That fits the single
  `coord_conn_opened` at fsn1, closed 30 s later, and nothing after. Why the
  dial never resolved is the open question.
- **Not the future/0121 spin:** CPU stayed at ~0 %, and the patch keeps the
  path-open queue deduplicated.
- **Not host DNS:** the host resolved fsn1, and the relay reconnected.
- **Not a blocked thread:** the stack sample shows nothing inside iroh or noq.
  Whatever waits is a future, so debug logs or a task dump are the next
  instruments, not a stack sample.

## Next steps

1. **Done 2026-10-12** (below). Bound the coordinator dial the way the presence
   redial is bounded (a timeout, then the existing backoff). This is our own hardening whatever
   the cause, and it makes a hung dial retry instead of parking.
2. Reproduce with iroh at `debug` on mac-dev (`RUST_LOG=info,iroh=debug`,
   `noq_proto=info`) and repeat the drop until it stalls. The
   drop script sits beside its evidence:
   `~/.proxenos/selfhost/logs/drop-test-2026-09-28/drop-test.sh` (with
   `DROP_AFTER_S=480` for a 13-minute run).
3. Run the same count of drops on the last 1.0.1 build before calling it an
   iroh 1.2 regression or a pre-existing one.
4. If it is iroh's: an upstream report, with the "relay reconnected, connects
   hang" timeline above.

## Evidence

Operator-local on mac-dev, `~/.proxenos/selfhost/logs/drop-test-2026-09-28/`:
- `run-20260928T174039Z/`: the stalled run. `summary.txt`, `samples.tsv`,
  `events.txt`, `proxd-since-start.log`, `proxd-stuck.sample.txt` (the stack
  sample), `fleet-status-after.json`.
- `run-20260928T181238Z/`: the 0.27.1 control.
- `run-20260928T183109Z/`: the 0.27.2 repeat.

fsn1's side is in `/var/lib/proxenos-agora/events.jsonl` and the
`proxenos-agora` journal for 17:40–18:11Z.

## Closing this note

Resolved when:
- the coordinator dial is bounded, AND
- either a stalled drop reproduces under debug logging and the cause is fixed
  (here or upstream), or a run of drops on the current build recovers every
  time.

Declined if the cause proves to be upstream and unfixable here, with the
bounded dial as the mitigation.

## 2026-10-04: three sleeps on 0.28.2 recovered (hermes-daily S4)

mac-dev on `proxd-a0fa773` (0.28.2), lid closed during an unattended run:
three sleeps of 36, 77 and 169 s (`pmset -g log`). proxd logged
`host_resumed`, the relay reconnected on its own, and the run continued with
no inference error (`docs/prds/gortyn/results/hermes-daily.md` §S4, event 4).
This is a sleep, not the scripted Wi-Fi drop above, so it does not count
toward "a run of drops recovers every time"; it is one more recovery of the
shape that stalled. The `pmset` lines and proxd's `host_resumed` and relay
lines are in `hermes-daily-s5-evidence.txt`.

## 2026-10-12: the coordinator dial is bounded (next step 1)

The coordinator loop now wraps each dial in the same 30 s bound as the
presence redial (`DIAL_BOUND`, `crates/proxenos-mesh/src/supervisor.rs`); a
timed-out attempt logs `coordinator dial timed out` at INFO and backs off into
a redial. Pinned by `a_hung_coordinator_dial_is_bounded_and_redialed`
(`crates/proxenos-mesh/src/coordinator.rs`). This meets the first closing
condition only: the cause is still unknown, and the presence redials were
already bounded during the stalled run yet never recovered, so the drop runs
under debug logging (next steps 2–3) are still owed. The note stays Open.

**Correction to next step 2:** proxd ignores `RUST_LOG`. Its filter comes only
from `--log-level` or `log_level` in `<state_dir>/config.toml`
(`crates/proxenos-daemon/src/config.rs`, "`log_level` and `backend` have no env
var"), so the debug run sets
`log_level = "info,mesh=debug,iroh=debug,noq_proto=info"` there and restarts.

**A lead from reading iroh 1.2.0 (unconfirmed until a stall is traced):**
once noq's handshake resolves, iroh's `Connecting` waits on
`register_connection`'s reply from the socket actor without watching for a
close, and that actor awaits each per-peer actor's inbox (capacity 16) inline.
One per-peer actor parked in a datagram send would stall every dial and accept
on the endpoint, and a restart would cure it — the stalled run's shape. iroh
1.3.0 makes that per-peer send non-blocking (n0-computer/iroh#4512); the
`Connecting` wait is unchanged there, which the dial bound covers.

## 2026-11-05: the workspace moves to iroh 1.4.1 (not a close)

The workspace dropped the vendored 1.2.0 for registry iroh 1.4.1 (`future/0121` part A; record
T13n), so the next build carries #4512, the non-blocking per-peer send in the lead above. That
answers the lead only if the lead is the cause, which no traced stall has shown. The closing
condition is unchanged: a stalled drop traced under debug logging, or a run of drops that
recovers every time on a build that ships 1.4.1. No seat runs one yet: the fleet rollout is a
separate operator decision.

## 2026-11-24: the workspace moves to iroh 1.5.0 (not a close)

The floor rises to iroh 1.5.0 (PR #876), whose 1.4.2 part closes three ways the relay actor could
stop all outbound relay traffic, by the bump lane's read of the 1.4.1 to 1.5.0 diff: a relay
connection waiting to reconnect now reads its inbox (a 64-slot channel,
`src/socket/transports/relay/actor.rs:1410` in 1.5.0); an unreachable relay connection other than
the home relay now exits; and a graceful close is now bounded in time and answers route queries.
The home relay drains its inbox once it is connected, so for these fixes to explain a stall that
outlasts the network's return, a second relay connection would have to stay unreachable or stuck
closing, and this note's evidence does not show one. What would show it: a test that makes more
than 64 `network_change()` calls with an unreachable relay in the relay map, expecting 1.4.1 to
wedge and 1.5.0 not to; or a run across a real drop with `iroh=debug`. Neither was run. The closing
condition is unchanged, read with 1.5.0 for 1.4.1: the coordinator dial is bounded, and either a
stalled drop reproduces under debug logging and the cause is fixed (here or upstream), or a run of
drops on a build that ships 1.5.0 recovers every time.

## Ships open for Gate BETA (2026-12-12)

The line under which the beta ships with this item open, as the operator accepted it
(rr-0157-shipopen-1):

future/0157 ships open for Gate BETA (operator, 2026-12-12). Shipped: the coordinator dial is
bounded (F1, #590), and the workspace carries iroh 1.5.0 (#876), whose relay fixes close three ways
outbound relay traffic could stop. Not shown: that a seat whose network drops and returns always
recovers; no stalled drop has been traced and no run of drops is recorded on a 1.5.0 build. The
beta's residual: a seat can stay off the mesh after its network returns, until proxd restarts.

*Note (2026-12-13):* "Shipped" in that line means merged to `main`; the relay fixes are as the
2026-11-24 section above reads them from the 1.4.1 to 1.5.0 diff, with no test run; and the one
recorded beta DMG (2026-11-15, the PRD's BETA-4) predates #876, so a tester has them only from a
DMG built after it.

The tester notice says so (`docs/beta/README.md`, "Joining, and keeping your mesh alive"). The
item still closes by the condition above: a run of real network drops on a build that ships 1.5.0,
recovering every time, or a stalled drop traced and its cause fixed.
