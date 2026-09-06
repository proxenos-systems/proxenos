# future/0107 — dimension-level deny reasons for `ssh-signing` refusals

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The phase-3 PRD's checkpoint counts deny
> reasons by "uncovered key" and "unbound destination" as separate
> outcomes, and the phase-3 build plan (the 2026-09-04 planning session's)
> listed `destination_not_covered`, `unbound_destination_refused` and
> `namespace_not_covered` among the refusal reasons the agent broker would
> emit. gortyn/3.1 emits NONE of
> the three, honestly: `proxenos_grants::verify` reports every binding miss
> as one `DenyReason::NoMatchingGrant` (its `binding_covers` is a single
> predicate over all dimensions), and the broker crate sees only a
> covered-KEY set (`Coverage { keys, advisory }`), not the bindings — so it
> can name `key_not_covered` before any plane call (the one dimension it
> can see) but cannot say WHICH other dimension failed without
> re-implementing `binding_covers`, which ADR 0029 decision 3 forbids (one
> verify path, three consumers). The refusal byte is the same (5) and the
> row still carries the parsed `SignContext` (key, kind, user, namespace,
> destination, `bound_by`), so a reader can reconstruct the dimension by
> hand; what is missing is the machine-readable reason.
> **Trigger:** gortyn/3.2 wiring the daemon door (it must pick one of the
> two routes below), or the gortyn/3.4 keep/scale decision needing the
> "unbound destination" count as a number rather than a manual tally.

## Two routes, for 3.2 to pick

- **(a) A `KeyCoverage` hint beside `Coverage`, daemon-derived.** The
  daemon already reads the installed set to build the covered-key list; it
  can derive, per key, the covered destinations, `allow_unbound_destination`
  and the covered namespaces, and hand them to the driver. The driver then
  names the failing dimension BEFORE `verify` — the mirror of today's
  `key_not_covered`. Cheap, no grants-crate change, but a partial second
  copy of `binding_covers` in the daemon: any drift between the hint and
  the verdict shows as a reason that disagrees with the byte.
- **(b) Dimension-level `DenyReason` variants in `proxenos-grants`.**
  `binding_covers` returns WHY it missed (the first failing dimension in a
  fixed order) and `verify` relays it as three new append-only reasons
  (`destination_not_covered`, `unbound_destination_refused`,
  `namespace_not_covered`) beside the twelve. One implementation, one
  vocabulary, consistent with the byte by construction — but a change to
  the shared verify path's public vocabulary that the other two consumers
  (`proxenos/ssh/1` admission, hosted egress) never emit, and the
  `grant.denied` reason set grows for one class.

The plan for gortyn/3.1's second session leans (b) for the reason ADR 0029
gives — the verify path is the one place a "why" can be computed without
a second definition — but did not build it, because its consumer is
3.2's.
