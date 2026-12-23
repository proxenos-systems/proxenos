# Owed t9/43: the coordinator starvation runs of 2026-12-22, on odin and on a Mac

This is the run that `starvation-odin.md` beside this file left owed: the member now dials on a
fixed cadence, and an arm is judged by how long it ran. Valid on both hosts by the reading frozen
before the runs. One run on each host, none repeated.

## What ran

- `starvation_measure::a_member_beside_a_flood_from_another_address` and
  `starvation_measure::a_vanished_peers_share_comes_back`, two `#[ignore]`d measurements in
  `proxenos-agora`'s `coord` tests, as committed in 6aeee9a6d36506614b0855ebbe27176dccd6dc5e, in a
  release build at iroh 1.7.0, each run as the test binary itself.
- The coordinator and its relay run in a child process with two runtime workers. The member runs on
  its own thread and starts one fetch every 200 ms, 100 in an arm, each from a fresh endpoint, with
  a bound of 5 s a fetch. All 100 dial from one address, `::1`. 128 strangers on 127.0.0.1 dial the
  coordinator directly for 20 s.
- What the members send towards the relay is delayed by 50 ms, so that the direct copy of a first
  flight arrives first, as it does where the direct path is the shorter one. The times by relay
  include that delay.
- odin (a fleet box, not a relay box): Linux 7.3.7, 32 threads, a network namespace of its own that
  has only loopback. The Mac: macOS 27.2.1, 18 cores, nothing else heavy running.
- On the Mac the endpoints also asked the local router for a port when they bound (owed t8/21). The
  dials themselves were on loopback on both hosts.

## The reading (frozen before the runs)

It was written after short trial runs and with the figures of 2026-11-17 known. It says so: its
predictions and some of its thresholds were not made blind.

- **Valid only if** every arm ran at least 20 s and launched at least 95 fetches; every arm with no
  flood and no cap had 0 failures and a p95 of at most 50 ms (400 ms by relay); the flood connected,
  and with the cap off or at 64 took at least 20 s of child CPU; the flood at 16 and 4 was refused
  at least 1,000 times. All of it held on both hosts.
- **Starved:** at least 10 of 100 failed, or a p95 of at least 1 s. **Served:** at most 1 failed, and
  a p95 within 250 ms of the same dial's with no flood and no cap. **Between:** anything else.
- With no flood, refused above 0 would be the address's share; refused 0 with failed fetches is the
  coordinator's 64 handshake slots.

| Member dials | No flood, 16 | Flood, cap off | Flood, 64 | Flood, 16 | Flood, 4 |
|---|---|---|---|---|---|
| direct, odin | served | starved | between | served | served |
| direct, Mac | served | starved | starved | served | served |
| by relay, both hosts | served | served | served | served | served |
| both at once, odin | starved | served | between | starved | starved |
| both at once, Mac | starved | served | served | starved | starved |

## What the rows say

1. **The cap starves a member that dials by relay and directly at once, with no flood at all.** At a
   share of 16, 36 of 100 failed on both hosts, and the cap refused nobody. 64 dials were asked to
   prove their address, and 100 less 36 is 64: each left a handshake slot held for up to 30 s, until
   all 64 were taken. The slots are counted for the whole endpoint, not by address.
2. **At 16 and at 4 the cap trades one fault for another.** Under the flood, the direct member goes
   from starved to served, and the one that dials both ways goes from served to starved.
3. **A share of 64 does not get the direct member served on either host.**
4. **With the cap off, one address with 128 strangers starves a direct member** on both hosts. A
   member that dials by relay is served in every arm.

So the runs support no share. The cap stays off, and the coordinator's closed port is the
protection (ADR 0028's door amendment, rule 7; `crates/proxenos-agora/README.md`, "Keep the
coordinator's port closed").

**Predictions that were wrong:** both at once under the flood at 64 was predicted starved; it was
served on the Mac and between on odin. Direct under the flood at 64 was predicted starved; on odin
it was between. Neither is explained.

## Limits

- All members share one address. That does not matter where the cap refused nobody. Under the flood
  the rows do not say whether a failed fetch met full slots or the address's share, and a share of 4
  ran only under the flood.
- 5 new members a second from fresh endpoints is a restart or a busy hosted relay, not a small mesh.
- Both at once with the cap off under the flood is near the line for served: by 6.5 ms on odin and
  17.7 ms on the Mac.
- Not run: a flood from many addresses, a flood by relay, a real network, and, under a flood, the
  order in which a retried first packet arrives by relay before its direct copy. That order was run
  without a flood by `door_slots_measure` (2477d19ac60876a42133091966dae6b5622835f9, on the Mac): 40 of 40
  dials connected, at a p50 of 162 ms against 6.5 ms with no proof asked, and each left a slot held
  until its 30 s deadline.

## A peer that vanishes

At a share of 1, three rounds each, the same on both hosts:

- **killed:** its address's place was free after 30.0 s. Another peer at that address, redialing every
  500 ms, was admitted after 30.1 s, when 60 dials had failed.
- **closed in order:** free after 10.5 to 13.4 ms; the redialing peer was admitted in under 1 ms.

## Raw figures

p50, p95 and max are over the fetches that succeeded.

**odin**

| Member dials | Flood | Share | Failed of 100 | p50 | p95 | max | Flood connected/refused/timed out | Child CPU | Cap: retried / refused |
|---|---|---|---|---|---|---|---|---|---|
| direct | no | off | 0 | 1.9 ms | 2.2 ms | 2.3 ms | 0/0/0 | 0.1 s | 0 / 0 |
| direct | no | 16 | 0 | 1.9 ms | 2.2 ms | 2.4 ms | 0/0/0 | 0.1 s | 100 / 0 |
| direct | yes | off | 18 | 770.2 ms | 3.6 s | 4.5 s | 129,999/0/0 | 32.4 s | 0 / 0 |
| direct | yes | 64 | 0 | 129.2 ms | 422.2 ms | 760.0 ms | 124,181/0/0 | 31.6 s | 124,303 / 0 |
| direct | yes | 16 | 0 | 19.2 ms | 29.9 ms | 37.4 ms | 85,443/443,557/0 | 28.6 s | 529,129 / 443,614 |
| direct | yes | 4 | 0 | 5.9 ms | 10.6 ms | 13.9 ms | 47,398/923,070/0 | 26.0 s | 970,755 / 923,242 |
| by relay | no | off | 0 | 109.7 ms | 111.3 ms | 112.7 ms | 0/0/0 | 0.3 s | 0 / 0 |
| by relay | no | 16 | 0 | 109.6 ms | 111.0 ms | 111.4 ms | 0/0/0 | 0.3 s | 0 / 0 |
| by relay | yes | off | 0 | 243.2 ms | 338.7 ms | 1.5 s | 130,255/0/0 | 32.5 s | 0 / 0 |
| by relay | yes | 64 | 0 | 200.6 ms | 241.0 ms | 386.4 ms | 124,304/0/0 | 31.8 s | 124,327 / 0 |
| by relay | yes | 16 | 0 | 131.3 ms | 141.4 ms | 146.4 ms | 83,878/452,918/0 | 28.7 s | 536,833 / 452,963 |
| by relay | yes | 4 | 0 | 112.1 ms | 116.3 ms | 120.4 ms | 47,745/925,932/0 | 26.0 s | 973,879 / 926,100 |
| both at once | no | off | 0 | 1.9 ms | 2.2 ms | 2.4 ms | 0/0/0 | 0.2 s | 0 / 0 |
| both at once | no | 16 | 36 | 1.9 ms | 2.2 ms | 2.2 ms | 0/0/0 | 0.2 s | 64 / 0 |
| both at once | yes | off | 0 | 40.2 ms | 245.7 ms | 249.8 ms | 129,361/0/0 | 32.1 s | 0 / 0 |
| both at once | yes | 64 | 4 | 157.0 ms | 413.1 ms | 843.3 ms | 116,742/0/128 | 29.7 s | 116,882 / 0 |
| both at once | yes | 16 | 36 | 20.6 ms | 34.0 ms | 71.6 ms | 56,047/212,772/258 | 17.9 s | 268,959 / 212,795 |
| both at once | yes | 4 | 25 | 6.2 ms | 1.1 s | 1.5 s | 32,321/557,196/134 | 16.6 s | 589,792 / 557,292 |

**The Mac**

| Member dials | Flood | Share | Failed of 100 | p50 | p95 | max | Flood connected/refused/timed out | Child CPU | Cap: retried / refused |
|---|---|---|---|---|---|---|---|---|---|
| direct | no | off | 0 | 1.2 ms | 1.5 ms | 1.9 ms | 0/0/0 | 0.1 s | 0 / 0 |
| direct | no | 16 | 0 | 2.0 ms | 3.5 ms | 3.8 ms | 0/0/0 | 0.2 s | 171 / 0 |
| direct | yes | off | 71 | 2.1 s | 4.7 s | 4.9 s | 138,386/0/0 | 31.8 s | 0 / 0 |
| direct | yes | 64 | 72 | 2.2 s | 4.6 s | 4.8 s | 110,340/0/0 | 30.2 s | 115,824 / 0 |
| direct | yes | 16 | 0 | 14.1 ms | 18.0 ms | 19.8 ms | 233/587,308/2 | 21.6 s | 602,485 / 602,984 |
| direct | yes | 4 | 0 | 13.3 ms | 19.5 ms | 25.6 ms | 93/596,601/0 | 21.7 s | 612,369 / 612,081 |
| by relay | no | off | 0 | 114.0 ms | 164.4 ms | 166.7 ms | 0/0/0 | 0.2 s | 0 / 0 |
| by relay | no | 16 | 0 | 115.1 ms | 165.8 ms | 168.0 ms | 0/0/0 | 0.5 s | 0 / 0 |
| by relay | yes | off | 0 | 226.4 ms | 233.5 ms | 237.5 ms | 141,836/0/0 | 32.2 s | 0 / 0 |
| by relay | yes | 64 | 0 | 217.1 ms | 229.4 ms | 232.5 ms | 115,339/0/0 | 30.4 s | 120,827 / 0 |
| by relay | yes | 16 | 0 | 121.9 ms | 147.9 ms | 176.8 ms | 132/584,556/0 | 21.8 s | 600,331 / 600,673 |
| by relay | yes | 4 | 0 | 122.6 ms | 146.7 ms | 171.6 ms | 82/575,281/2 | 21.7 s | 590,577 / 591,088 |
| both at once | no | off | 0 | 1.3 ms | 1.6 ms | 4.5 ms | 0/0/0 | 0.1 s | 0 / 0 |
| both at once | no | 16 | 36 | 1.3 ms | 1.4 ms | 1.6 ms | 0/0/0 | 0.1 s | 64 / 0 |
| both at once | yes | off | 0 | 226.2 ms | 233.9 ms | 256.9 ms | 131,736/0/0 | 31.9 s | 0 / 0 |
| both at once | yes | 64 | 0 | 221.3 ms | 230.5 ms | 238.4 ms | 103,157/0/0 | 30.3 s | 107,850 / 0 |
| both at once | yes | 16 | 52 | 15.8 ms | 23.6 ms | 54.8 ms | 206/228,594/385 | 9.8 s | 237,193 / 236,709 |
| both at once | yes | 4 | 40 | 14.5 ms | 20.6 ms | 25.9 ms | 45/333,183/258 | 12.5 s | 341,960 / 342,264 |
