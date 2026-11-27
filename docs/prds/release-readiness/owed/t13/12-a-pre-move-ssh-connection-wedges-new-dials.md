# owed/release-readiness/t13/12 — a pre-move ssh connection wedges new dials

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-10-21 — release-readiness mesh-reconnect builder (t13/02's arm A6, a coffee-shop round trip on mac-dev); the slot was assigned by the release-readiness coordinator the same day
> **Fixed:** PR #779, 056f4e6d, d33ac9e4, 13aebf0e and 625d097b (2026-10-29) — merged 85286b1a (2026-10-30); a cached connection that opens a stream but stays silent for `CACHED_ANSWER_TIMEOUT` (10 s) is abandoned and the same request falls through to a fresh dial, and a host sleep past QUIC's idle timeout retires the cached ssh and agent connections at wake; the close text and its residuals are T13d's (README). The awake network move the item asks for did not reproduce (T13d arm 1, 31 of 31 dials fine); the wedge reproduced after the A6 lid sleep on the pre-fix build (arm 1b); the silence test alone was MIXED (arm 2); and the fix dialed in 0.2-2.3 s after a 184 s sleep (arm 3d, macOS only). So the close rests on S2 and D2 together; no new live repro (rr-owed-verify-plan-1). Pinned by `ssh::dial_tests::a_cached_conn_without_a_decision_is_abandoned_at_the_cached_bound` and `supervisor::tests::a_host_sleep_past_the_quic_idle_timeout_retires_only_the_dial_caches` (`proxenos-mesh`, feature `mesh`), proved to discriminate at main 024850cb (record T13s): splice S2 (`a9bc0439415786a7`, a silent exchange answers "timed out" instead of falling through) discriminate `20261118-001909Z-61619-000000` MET at `ssh.rs:2635`; splice D2 (`de0ff75936db0603`, the after-sleep retire never fires) `20261118-001917Z-62156-000000` MET at `supervisor.rs:13775`; each 1 selected / 1 failed; control `20261118-001720Z-38725-000000` VIOLATED, 2 selected / 2 passed. The pin shows the fresh dial attempted in the same request, not completed; a completed fresh dial is pinned for the open-failure shape only. Deviations: D2 retires the caches at the wake, not at first use (rr-t13-12-12; the operator saw it and did not veto it, rr-owed-verify-fates-1); the awake network-move repro was not reproduced (arm 1). Dated (2026-11-17): the operator, told that the awake move was not reproduced, kept the fate and will reactivate the item if the wedge recurs.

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
