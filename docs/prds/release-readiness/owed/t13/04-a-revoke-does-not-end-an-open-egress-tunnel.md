# owed/release-readiness/t13/04 — a revoke does not end an open egress tunnel

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness sandbox-lifecycle builder (the adversarial plan read for future/0073's T13 batch; the operator confirmed it owed in session the same day, and the coordinator schedules its fix into the next T13 egress-hardening batch)
> **Fixed:** 56818343, 99efad29, 3e69bb43, 56b67e6e, e27a676c, #761 (2026-10-26) — every egress tunnel, TCP and `.mesh` on all four backends, now re-judges the authority it was admitted under for its whole life: the capability engine keeps a revocation generation (a `watch` counter) that both writers of `revoked_at` (`revoke`, `revoke_session_capabilities`) move once per revocation (each root of a cascade), after its store write and its `capability.revoked` rows, on every exit (a drop guard), exposed as the new trait method `CapabilityEngine::revocations` (operator ruling, 2026-10-25); the proxy subscribes before the CONNECT's check, and on a move, or once the wall clock passes the earliest capability expiry, re-runs `check` on the `NetworkPolicy` and the seat's `SshDial`, cutting the tunnel on a refusal as an unclean `network.connection_closed` after the engine's `capability.denied` (`revoked` or `expired`) and the existing once-per-capability WARN, with no new kind, reason or field; deviations: the expiry arm is folded in (arbiter ruling); the expiry is read from the CONNECT's own passes, the new getter `CapabilityCheckPass::expires_at` (operator ruling, 2026-10-25), never a second read; a move during the dial or connect is judged before the `200` (403 after `allowed`); the expiry wait sleeps in ≤ 1 s slices and re-reads the wall clock, because on macOS and Linux tokio's timer stops across a host suspend (cited: `proxenos-daemon`'s `host_clock`, which relies on that gap; on Windows `Instant` counts sleep, `docs/future/0154`, so there the slices are only redundant; the suspend arm was measured on Linux only (macOS unmeasured) 2026-10-26, by a throwaway test outside the tree (odin, Linux 7.2.11-200.fc44.x86_64, S3 `deep`, an in-process test rig (egress proxy, engine and audit log in one process; client an in-process duplex), a ~242 s suspend with the expiry 165 s into it: the cut landed on resume, 0.48 s before `PM: suspend exit` (journald's mapped kernel stamps put it 4 ms before `Waking up` and 32 ms before `Restarting tasks`, which a frozen process cannot do, so that mapping is off by tens of ms), while the connection's monotonic duration read 14.8 s across 257 s of wall clock (owed/release-readiness/t13/16); the no-suspend control cut 2.5 ms after the expiry; with vLLM holding 92.7 GiB (94,895 MiB) of VRAM, odin's pre-freeze stall ran 82-88 s and once was still unfrozen at 639 s (rebooted), cause assumed, so the measured run had the GPU empty, after a fresh boot, stall 5.3 s; macOS: a full-sleep figure is unmeasured — the one lid-sleep attempt (thor, macOS 27.0.1) fell in a network DarkWake, so the process was running at expiry and cut +3.7 ms; the monotonic clock read 116.0 s of 120.0 s wall)); pinned by seven tests in `egress/mesh_tests.rs` (`a_live_tcp_tunnel_is_cut_when_its_network_policy_is_revoked`, `a_live_mesh_tunnel_is_cut_when_its_ssh_dial_is_revoked`, `a_session_close_cuts_tcp_and_mesh_tunnels`, `a_revoke_elsewhere_leaves_a_live_tunnel_up`, `a_live_tunnel_is_cut_when_its_network_policy_expires`, `a_revoke_during_the_dial_refuses_before_the_200`, `revoking_the_parent_of_the_held_capability_cuts_the_tunnel`) and the engine's `the_revocation_generation_moves_on_both_revoke_paths`, `the_revocation_generation_moves_after_the_revoked_rows` and `a_failed_revoked_append_still_moves_the_generation`, each red under a splice (the cut arm made `pending()`: 5 of 5; the bump a no-op: every egress test but the expiry one, and all three engine tests; the pre-200 re-check off: the dial test alone; the pass's expiry dropped: the expiry test; the bump before a revocation's rows, in `revoke` or in a cascade root, or once per whole cascade: the after-the-rows test; no bump on the error exit, or two moves for one revoke: the failed-append test), the inflight permit and mesh slot asserted released on the cut and on the pre-`200` refusal; residuals: a cut tunnel records 0/0 bytes like the shutdown and copy-error closes (owed/release-readiness/t13/13); a cut closes the streams with FIN, not a reset, so bytes already handed to the kernel may still arrive; the subscribe-before-check order, constant-traffic fairness, the streams dropped before the close audit on every exit, and the one-poll back-off after an expiry wake whose re-check passes are argued, not tested; only the egress route is fixed: the host's tag-102 ssh door still checks once (owed/release-readiness/t13/14).

## The gap

A sandbox's egress capabilities are checked once per CONNECT. Revoking
them, whether by an owner's `RevokeCapability` or by the session close that
cascades a launch's grants (future/0073), refuses every LATER connection
but leaves every open one running:

- A TCP tunnel is spliced with no stop token
  (`crates/proxenos-sandbox/src/egress/proxy.rs` ~357-360, `stop = None`),
  and `copy_bidirectional` has no deadline (~494-500).
- A `.mesh` SSH tunnel's only stop is `mesh_shutdown` (~338-343), which
  `with_mesh_dial` sets once to the daemon's shutdown token
  (`egress/mod.rs` ~225-229). An SSH session into another fleet seat that
  was opened under a live `SshDial` outlives that grant's revocation.
  *Later (2026-12-22, PR #1009): the field is now `shutdown`, and a plain
  tunnel sees it too. The text above describes the code before this item's
  fix.*
  *Later (2026-12-24, PR #1068): a `.mesh` tunnel that is cut is now reset, so
  the target drops what it had not read. A TCP tunnel still ends with a FIN, as
  the close line says of both.*

Neither the revocation's audit rows nor option 3's WARN
(`warn_if_revoked`, proxy.rs ~570) says a tunnel is still open; the WARN
fires only on a later refused CONNECT.

Nearby mechanisms that do cover their case, for contrast:

- the CONNECT-time check, pinned by `denied_when_capability_revoked`
  (`crates/proxenos-sandbox/tests/integration/egress_uds.rs:709`): a NEW
  connection after a revoke is refused;
- mesh-peer live-connection teardown on a grant revocation (byzantion/1.3;
  future/0097 §"The gap"): the supervisor's sweep closes revoked live mesh
  connections;
- the ssh-agent door's per-request re-check on a held connection
  (`docs/architecture/invariants.md`, the SSH-agent bullets ~1984: "the
  per-request revocation on a connection HELD from inside the guest").

## Bounds

- The tunnel ends when either side closes it, when the sandbox is destroyed
  or reaches its `wall_time`, or when the daemon stops.
  *Later (2026-12-30): the sandbox's end itself now ends a tunnel, at the latest 5 s
  after proxd has seen that end.*
- Only connections admitted while the capability was live: nothing new is
  admitted after the revoke, and the open tunnel keeps its admitted host and
  port.
- Every backend: the egress proxy is shared by all four.

## Candidate fixes (unverified)

- A per-capability (or per-registered-policy) cancellation token that every
  splice admitted under that capability selects on, fired from the revoke
  path (the session-close cascade included), each cut recorded through the
  existing `network.connection_closed` row. The `.mesh` branch already
  selects on a token; the TCP branch gains one.
- Or a sweep that re-checks each live splice's capabilities on a tick, the
  mesh supervisor's pattern; it bounds the window by the tick instead of
  closing it.
- Either needs its own design and adversarial read ("a revoked capability
  still carries bytes"). It tightens, never loosens.
