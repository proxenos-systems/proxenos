# owed/release-readiness/t13/12 — a pre-move ssh connection wedges new dials

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-10-21 — release-readiness mesh-reconnect builder (t13/02's arm A6, a coffee-shop round trip on mac-dev); the slot was assigned by the release-readiness coordinator the same day

## The gap

After a seat moves networks, `ssh <seat>` through the mesh can fail for minutes while the fleet
status reads the target `up`. On A6 every dial to odin-dev failed for about 2 min 9 s after the
laptop came home, and the vllm-mgr tray (which dials the same way) lost odin too. Nothing had to be
restarted: the dials worked again once an old connection timed out.

This is not t13/02's shape: there were no relay resolve failures, and the relay and coordinator
were back within 5 s of wake.

## Seen once on mac-dev (2026-10-21, build 106b22a; log `~/.proxenos/selfhost/logs/proxd.out.log`)

- 22:32:49Z, at the coffee shop: a `proxenos/ssh/1` connection to odin opened (conn_id
  533331575056).
- 23:31:06Z, home again: lid wake, `host_resumed`, home Wi-Fi at once. The coordinator reconnected
  at 23:31:11Z. Odin's presence read `up` / `direct` throughout.
- 23:31:31Z to 23:33:15Z: every `ssh odin-dev` failed. Two dials timed out at the banner (3 s,
  20 s). One at 23:33:09Z ended `proxenos-ssh: unavailable: peer unreachable: coord stream io:
  connection lost` at about 23:33:15Z. None of these dials logged a new `proxenos/ssh/1` connect.
  Meanwhile the old connection's new paths were abandoned `TimedOut` one after another, while the
  `proxenos/a2a/1` connections to odin connected in about 0.1 s every 30 s.
- 23:33:15.93Z: the old connection closed `TimedOut`. A dial at 23:33:27Z reached odin in about 1 s.

## Mechanism (a hypothesis; consistent with the code, not proven)

The ssh dial leg reuses the peer's one cached connection (`crates/proxenos-mesh/src/ssh.rs`,
`SshClient::open` docs and `dial`). It falls through to a fresh dial only when `open_stream` on the
cached connection fails. A connection whose paths died in the move but which QUIC has not yet
closed can still open a stream, so the leg proceeds to the decision-frame read (bounded by
`FIRST_FRAME_TIMEOUT`, 30 s) on a dead path, and the client gives up first. The agent tenant's leg
has a test for a wedged cached connection that falls through
(`a_wedged_cached_connection_falls_through_instead_of_parking`, `crates/proxenos-mesh/src/agent.rs`);
the ssh leg has the dead-connection fall-through test only. Unverified: whether `open_stream`
succeeded on this connection, and where each dial's time went.

## Bounds

- Any seat whose network changes while it holds a cached `proxenos/ssh/1` connection; seen on
  macOS only.
- It lasts until QUIC's idle timeout closes the old connection (about 2 min here).
- Every ssh dial to that peer is affected, including tools that ride the mesh alias (vllm-mgr).

## Evidence the close needs

A repro (a network move while holding an idle ssh connection) that fails without the fix and dials
within a few seconds with it, plus a test that pins a cached connection that opens a stream but never
answers falling through to a fresh dial in the same request.
