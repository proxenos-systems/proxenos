# owed/release-readiness/t9/53 — the relay door's debug lines name no source address, and their route, switch and retention are unsettled

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** before the relay door serves testers (R3), as the operator approved with plan 2.
> **Filed:** 2026-11-17 — rr-join-r2b, in the relay door's build, on the operator's ruling rr-door-debug-defer-1; number assigned by proxenos-cf. It folds in the unnumbered owed item "debug-log retention", so the two are one item.

## The gap

The relay's snapshot door ships its decision lines (`door_installed`,
`door_refused`) at `debug`, off by default, naming the submitter's endpoint and
the slot only. Turning debug on is the relay operator's deliberate act, for a
diagnosis. Four things the operator asked for are deferred to this item:

1. **The source address** on a door debug line. No line at any level names it
   today; a diagnosis that needs it has nothing.
2. **Its route.** Today an event goes to the opt-in JSONL sink (which names
   endpoints and slots) and to the process log, whose journal prints no
   identifying field at any level and is widened only by a rebuild
   (`crates/proxenos-agora/src/logging.rs`; the close of `docs/future/0188`).
   So turning debug on would not show an address in the journal: the hatch has
   to be built. Two routes: the opt-in event sink gains the source address on
   door lines; or the journal's allow-list is loosened, which reopens the
   close of `docs/future/0188` (a release gate for the free relay tier) and
   weakens the "relay keeps nothing" claim it protects.
3. **The switch** that turns those lines on.
4. **The retention:** how long such lines are kept, and where (the former
   unnumbered item "debug-log retention").

While debug is on, each such line is a record of that machine in the log (ADR
0028's door amendment, rule 8, carries this as an OPEN bracket).

## What is owed

A design for the four, each the operator's to pick (the route, the switch and
the retention), then the build and its pins: a door line names the source
address only when the switch is on, only on the chosen route, and is kept no
longer than the chosen retention; with the switch off, no line names it at any
level (the pin the door build already relies on).

## Sources

- Plan 2 of the join ceremony, `docs/prds/join-ceremony/README.md` at
  `cf42a4c5132c22113f30561e9ceb676932ddd3ff`: :2317 (the "It logs" row of the
  new-port table), Still open C4 in its behaviour list, and §Deferrals :2859.
- Operator ruling rr-door-debug-defer-1.
- ADR 0028, the snapshot-door amendment, rule 8.
