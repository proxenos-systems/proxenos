# owed/release-readiness/t13/24 — a sleep fragmented by dark wakes never retires the ssh cache

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** second-opinion
> **Filed:** 2026-10-29 — release-readiness t13-12 builder (#779's `/review` high round on the D2 commit, finding at `crates/proxenos-mesh/src/supervisor.rs` `retire_ssh_cache_after_sleep`; filed as a measurement item by arbiter ruling rr-t13-12-16; the number assigned by the release-readiness coordinator)

## The gap

owed/release-readiness/t13/12's D2 fix retires the cached outbound ssh connections when proxd
reports a host sleep longer than the QUIC idle timeout (`QUIC_MAX_IDLE`, 30 s). It tests ONE
detected gap, and proxd's detector (`proxenos-daemon` `host_clock`) reports only gaps over
`MIN_SUSPEND_GAP` (10 s).

A lid sleep that macOS breaks into several shorter sleeps between DarkWakes can add up to more
than 30 s of the peer hearing nothing, without any single gap passing the bound. If the dark
wakes send nothing to the peer, it discards the connection while our end survives as a corpse.
That corpse is the shape the dial leg's silence test cannot see (t13/12's arm 2: a dead
connection still receives datagrams), so a dial would wedge for the client's 30 s.

## Evidence so far: not observed

On 2026-10-29, three attended lid-sleep arms on mac-dev (build 13aebf0e) ran exactly this
fragmented shape. Every one had DarkWakes 8-16 s apart from the Wi-Fi/Bluetooth chip (`wifibt`),
and no detected gap over 30 s.

| Arm | Wi-Fi | Dials, all succeeded | The old connection |
|---|---|---|---|
| 3 | on | 33 | closed TimedOut on its own |
| 3b | on | 6, warm | stayed alive |
| 3c | **off** | 8, under 1 s | stayed alive |

So no wedge was produced. The likely reasons:
- dark wakes with Wi-Fi up exchange the transport keepalives;
- with Wi-Fi down, our own idle timer runs during the awake slices and closes the connection
  locally.

The captures and `pmset` excerpts are in the t13-12 builder's worktree (`pmset-arm3-3b.log`,
`pmset-arm3c.log`).

## Bounds

- Only a seat that sleeps in fragments, where no single gap passes 30 s, AND whose dark wakes
  send nothing to the peer. That second condition is the reviewer's case and was not seen.
- macOS and Linux only. Windows has no sleep detector at all (`docs/future/0154`).

## Candidate fix

**Accumulate sleep per cached entry.**
- Each `HostResumed` adds its gap to the entry's total since its last decided exchange.
- The entry is retired once the total passes `QUIC_MAX_IDLE`.
- The cost: a live connection that rides through many short sleeps is cut, along with its
  sessions.
- Measure it first: a fragmented sleep whose dark wakes do NOT reach the peer, then the first
  dial after the wake.
