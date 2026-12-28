# owed/release-readiness/t9/66 — a hosted relay's coordinator holds state for every stranger it refuses

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE** of the release-readiness PRD (the operator's ruling, rr-t9-66-gate-1).
> **Filed:** 2026-11-17 — rr-join-r2b, measured during the relay door build (heap v5, H4 and H7); number assigned by proxenos-cf
> **Fixed:** PR #1148 (2026-12-28) — shipped crates/proxenos-agora/src/replace.rs::serve_hosted; deviation the bound is the coordinator's part only, a replacement of its endpoint after a count of arrivals, which frees what that endpoint kept for past arrivals (measured in live bytes on macOS and Linux, the records kept outside the repository), the size that the system shows for the process need not fall with it and on Linux still grew over many replacements, its cause is not established and nothing was measured at the shipped count, so that size stays open in owed t9/182 and is decided again before the public launch, the relay's key cache is bounded by its fixed size and no replacement frees it, the box-level memory ceiling with restart is the operator's setting on the box (docs/beta/operator-runbook.md) and nothing here sets it, and the door's rebuild, a seat's endpoint and a long idle are owed t9/182 too; pin proxenos-agora::the_coordinator_is_replaced_at_the_count_and_serves_its_member_again; run 20261228-192902Z-44412-000000 MET 0/1; applies when agora runs as a hosted relay

## The gap

Every iroh endpoint that completes a handshake registers the remote's id, and keeps state for it
after the connection is refused and closed. That state grows with the number of DISTINCT client
keys over time. A per-address count does not bound it.

Three kinds of endpoint complete handshakes with clients they then refuse:

- **The hosted relay's coordinator endpoint (measured).** Its after-handshake hook refuses a
  stranger with "unauthorized: endpoint not in mesh membership" (owed t9/43). It runs uncapped on
  every hosted relay today; this predates the relay door's PR.
- **The relay's snapshot door (measured).** Its hook admits every handshake; the door refuses at
  its application layer. Its count per source bounds live connections, not handshakes.
- **Each seat's transport endpoint in proxd (read, not measured).** `proxenos-mesh`'s supervisor
  binds it through `bind_endpoint` with the membership hook (`AdmissionHook::new`), so a stranger
  that reaches a seat is registered before the hook refuses it.

## Measured

On mac-dev (Darwin, loopback, one quiet window, 2026-11-17).

**The coordinator (H7, 17:52 to 18:05 PST).** The coordinator endpoint was bound as a hosted relay
binds it, uncapped, in a child process whose live heap was read by a counting allocator. It took
seven cycles of 4000 refused handshakes, each from a fresh key on a fresh port:
- Every handshake was refused by the coordinator's hook (4000 of 4000 per cycle, none other).
- After 90 s idle, live heap rose by 7.86 to 9.44 MiB per cycle, about 2.1 to 2.5 KB per refused
  stranger. It went from 1,024,453 B at the start to 62,879,397 B after cycle 7.
- That memory was not released within the run, about 13 minutes. Whether it is released later
  was not measured.

**The door (H4, 2000 refused handshakes per phase, rise per handshake after 90 s idle).**

| Phase | Rise per handshake |
|---|---|
| One key on one reused client endpoint | 770 B |
| One key on a fresh port each time | 6 B |
| A fresh key on one fixed port | 2351 B |
| A fresh key on a fresh port each time | 2256 B |

So the held state follows distinct keys, not ports. Phase 1's 770 B is unexplained.

**The door on Linux (the earlier live-heap leg, odin x86_64 in a container, 2026-11-17).** Cycles of
4000 refused fresh-key handshakes held 7.82 to 10.45 MiB of live heap per cycle after 90 s idle, the
same rate as on the Mac and on an aarch64 Linux container. With the door's endpoint rebuilt each
cycle, live heap returned to the same 7.23 MB every cycle: a rebuild frees the door's state.

**A per-address count does not bound it.** The per-source cap counts LIVE connections. A refused
connection closes, so one address can open handshake after handshake under any share, and each
fresh key adds to the held state. Under the door's cap of 4, one address completed 907 handshakes
in 20 s on loopback, holding 2701 B per connected handshake after 90 s.

## Read from source

iroh 1.4.1, re-read at 1.5.0 (the copy the workspace builds since #876), unchanged at each cited
line; read, not run:
- A finished handshake is registered with the socket BEFORE the after-handshake hook runs
  (`endpoint/connection.rs` :346-362).
- Registration inserts the remote's id into a two-way address map that has no removal function
  (`socket/mapped_addrs.rs` :317-366, called from `socket/remote_map.rs` :377).
- The per-remote actor itself ends after 60 s idle. Pruning inactive endpoints is a commented-out
  TODO (`socket/remote_map.rs` :48-51).
- That map's entries are far smaller than about 2.2 KB per id, so most of the held bytes are
  somewhere not yet located. No heap profile has been taken.

The upstream side is docs/future/0121, Part C.

## The relay boxes today

As far as the operator knows, the relay boxes have no memory limit with automatic restart; they
run under the hosting provider's defaults. An out-of-memory crash or a reboot is the only backstop (the operator,
rr-relay-box-memory-1). A box-level memory ceiling with restart is in this item's scope. Setting
anything on a relay box is the operator's own act; this item records it and changes nothing on
any box.

**Note, 2026-12-23:** the first sentence is out of date for production: its relay carries a memory limit
(`docs/beta/operator-runbook.md`). What this item owes does not change.

## Not measured

- The coordinator on Linux. Its figures above are from macOS; the door's were also measured on
  Linux (odin x86_64 and an aarch64 container).
- Whether rebuilding the coordinator's endpoint frees the state, and what connected seats see
  during such a rebuild.
- A seat's endpoint.

## What is owed

- The door's held memory is bounded by rebuilding the door's endpoint (rr-door-rule8-bound-1, ADR
  0028's door amendment, rule 8). A rebuild drains submissions in flight, each getting the one
  refusal. The trigger and size are proposed with measurements in the relay door's build. At the
  door's exact address a rebuild must close the old endpoint first: `IrohTransport::rebind` binds
  the new endpoint before it closes the old one, so at a fixed port it fails while the old one
  holds it (pinned by `a_fixed_address_binds_there_and_a_rebind_cannot_move_it`). The rebuild must
  also keep the door's relay mode off: `rebind` takes its relay mode from its caller, and the door's
  recipe does not carry one (#867's second security review). No production code rebinds the door
  today.
- Owed next steps, accepted by the operator with this item:
  - a long idle: whether the state is released after an idle longer than the 13-minute run;
  - the coordinator on Linux (H7's shape on odin x86_64);
  - whether rebuilding the coordinator's endpoint frees the state, and what connected seats see
    during that rebuild;
  - one attribution run: H7's shape with the allocator's stack logging on the child process, and
    no new dependency.
- Also owed, added when this item was widened to seats: one measurement on a seat's endpoint in
  proxd.
- Then the coordinator's bound, and the box-level memory ceiling with restart, designed from those
  results and put to the operator.

## Related

- docs/future/0121, Part C: the upstream iroh side.
- Owed t9/43: the relay coordinator endpoint handshakes before it refuses a stranger.
- The relay door build (join-ceremony R2b): the heap v5 measurement (H4 to H7) and the door's
  per-source cap.
