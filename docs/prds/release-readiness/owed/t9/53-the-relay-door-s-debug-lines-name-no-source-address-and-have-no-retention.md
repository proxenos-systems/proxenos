# owed/release-readiness/t9/53 — the relay door's debug lines name no source address, and their route, switch and retention are unsettled

> **Status:** Accepted
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None. It was: before the relay door serves testers (R3), as the operator approved
> with plan 2. The operator's ruling below puts a recipe in the place of the address logging.
> **Filed:** 2026-11-17 — rr-join-r2b, in the relay door's build, on the operator's ruling rr-door-debug-defer-1; number assigned by proxenos-cf. It folds in the unnumbered owed item "debug-log retention", so the two are one item.
> **Accepted:** "The close" below — the operator's decision, 2026-12-22 (rr-door-watch-port-1): no
> door line names a source address and no such logging is built; whoever runs the relay watches the
> door's port instead, on the screen only (the agora README, "The snapshot door")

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

## The close

The four points, as they stand with the ruling:

1. **The source address.** No door line names it, at any level, and no such logging is built. To see it, whoever
   runs the relay watches the door's port with tcpdump while the machine tries again. The recipe is
   in the agora README. Nothing is saved, and it is never used on a free relay.
2. **The route.** Unchanged. The journal prints a door line's event and reason and never the
   machine's or the mesh's id, whatever the level (`crates/proxenos-agora/src/logging.rs`). The
   opt-in event file names the machine, and the mesh once the door has found its slot, and no
   address.
3. **The switch.** No new one. The door's lines show in the journal at `debug`, which takes a
   restart; the event file is on where `events_jsonl` is set.
4. **The retention.** No new limit. A door line in the journal is kept as long as the box keeps its
   journal, and names nobody. An event file is kept until the relay's operator deletes it: agora
   never does. The beta relay is set up without one (`docs/beta/operator-runbook.md`, B5); on
   the production relay, turning it off is owed in `owed/release-readiness/t13/65`. No
   relay runs the door yet.

The recipe's command was tried once, on 2026-12-22, with tcpdump 4.99.5 in a Linux container: it
printed the time and the source of a packet to the watched port, nothing for a packet to another
port, and no content. It has not been tried against a running door. It does not give the machine's
mesh id or the reason for a refusal, and it does not tell apart two machines behind one address.

## Sources

- Plan 2 of the join ceremony, `docs/prds/join-ceremony/README.md` at
  `cf42a4c5132c22113f30561e9ceb676932ddd3ff`: :2317 (the "It logs" row of the
  new-port table), Still open C4 in its behaviour list, and §Deferrals :2859.
- Operator ruling rr-door-debug-defer-1.
- ADR 0028, the snapshot-door amendment, rule 8.
