# owed/release-readiness/t13/214 — two handshake tests failed once each, in two full gates that ran side by side

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; the operator may set it).
> **Filed:** 2026-12-23 — the mesh-door lane, from two red full gates on one Mac

## The gap

Two full gates ran side by side on a Mac on 2026-12-23. Their test steps began within about 3 s of each other, and each
lost one test of `crates/proxenos-ipc/src/transport.rs`:

- `a_handshake_that_never_completes_frees_its_slot_by_the_deadline`: "a stalled handshake ended by the deadline". It
  passed at the same head in the next gate.
- `the_33rd_unproven_dial_is_asked_to_prove_its_address_and_the_32nd_is_not`: "never: 32 dials decided".
- 2026-12-23, a third test, in one full gate with no second gate beside it; other work ran on the Mac:
  `an_endpoint_whose_handshake_slots_are_all_held_says_so`, "never: the slots filled a second time". It uses the same
  helper, `stalled_dialers`. The same code had passed a full gate that day. No count of started handshakes was printed.
- The third test again, the same text, in one full gate on a Mac each time: 2026-12-26 (the next gate at that head was
  green); 2026-12-28 at 457b4de0ad597d1400c2a8f54f8d4c02d4a45850 (load 6.06, 21 s after another gate had ended there).
- 2026-12-29: the third test twice more, each time on a Mac: in a fast gate beside another lane's tests, and in a full
  gate with no second one beside it. It now prints the number: both times 127 of 128 handshakes had started after 5 s.

## Bounds

- **Not the product, by reading.** In the first, more than 64 handshakes had started and none had expired. The accept
  loop frees a slot without returning in one other way: a handshake that fails by itself, which is right and pinned.
- **Which error it was is not known.** It goes to a debug line that the test does not record.
- The first test was right to fail: a slot freed that way proves nothing about the deadline.
- Neither failed in the `linux` jobs of CI that were read (2026-12-22 and 2026-12-23): 170 with the first test, 43
  with the second.
- **A lead, not shown:** packets from another test's process on 127.0.0.1. It does not explain both in the same way.
  - The second test: `stalled_dialers`' forwarder passes one datagram and takes it from any sender. Any stray one uses
    up the pass, and one dial is missing. A datagram lost under plain load would do the same.
  - The first test: a used-up pass is not enough, since more than 64 handshakes did start. The stray packet must itself
    have started a handshake at the server, and that handshake must then have failed.

## Candidate fix

- First a measurement (made in part on 2026-12-28, see the next point): both tests alone, under load, and beside other iroh
  tests, with the accept loop's debug lines on. Both tests alone under load were not run; that is wanted only if what the test says of a missing dial (the last point) does not show the cause. Not on a developer's Mac where a test endpoint asks the local router for a port (t8/21); the run of 2026-12-28 asked for none.
- Measured on 2026-12-28 on a Mac: main's code at ab94860de72850e77fb5d9c6026db9fcb0d7ee5a, with recording added for this
  run and no port asked for. The three tests ran 102 rounds alone, 15 beside the other tests of three crates that open
  mesh endpoints, and 13 more so under load. No test failed, and none of 35,408 forwarders got a datagram from a
  stranger. The lead is neither confirmed nor refuted: the failures came in gates of the whole workspace, two of them
  a day later. The cause stays unknown, and nothing was changed for it.
- If the lead holds: the forwarder takes its first datagram from its own dialer only, and the first test tells its own
  dials from a stranger's. No retry and no longer limit.
- Since 2026-12-28 the third test says, when it fails, how many handshakes had started.
- Next, without a measuring run: the test says of a missing dial whether its forwarder saw no datagram, one from its own
  dialer or one from a stranger.
