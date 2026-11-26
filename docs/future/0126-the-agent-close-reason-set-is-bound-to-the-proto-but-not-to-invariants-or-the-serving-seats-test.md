# future/0126 — the `agent.connection_closed` reason set is held in lockstep with the proto, but not with `invariants.md` or the serving seat's test-local list

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. The set is append-only and its CODE-side list is
> guarded against the wire-side one; what is unguarded is two further copies of
> the same seven strings, which can go stale without anything going red — one
> of them already had (`invariants.md` stopped at `mesh_closed` until the
> gortyn/4.4 close added `door_closed` by hand).
> **First flagged:** gortyn/4.4 S5b adversarial review, 2026-09-20 (its closing
> item 5); written up at the 4.4 close.
> **Owner:** founder

## What

`agent.connection_closed.reason` is a closed, append-only vocabulary — today
`eof | framing | io | sandbox_closed | capability_denied | mesh_closed |
door_closed`. It is written down in FOUR places:

1. the proto's own reason comment (`audit_events.proto`) — the wire-side record;
2. `AGENT_CLOSED_REASONS` in the daemon — the code-side record;
3. the enumeration in `docs/architecture/invariants.md`'s `agent.*` bullet;
4. a test-local `const REASONS` in `crates/proxenos-daemon/src/mesh_ssh_agent/tests.rs`
   (the key-holding seat's served-close test), which lists the FOUR reasons
   that seat can author.

gortyn/4.4 added a guard for 1 ↔ 2
(`the_closed_reason_vocabulary_is_declared_in_lockstep_with_the_proto`, which
reads the proto from disk, and
`every_declared_close_reason_is_reachable_and_the_writers_are_counted`).
Nothing binds 3 or 4 to either.

## Why it is not done now

- 3 is prose. `tracker.mjs cite` checks that cited test and symbol NAMES
  resolve and that a doc-cited `` `CONST = N` `` equals the code's; it has no
  grammar for "this pipe-separated list equals that array". Teaching it one is
  a tracker change with its own review, not a rider on a milestone close.
- 4 is deliberately a SUBSET (the serving seat never authors
  `sandbox_closed`, `capability_denied` or `door_closed`), so the honest guard
  is "every entry is a member of the registered set", not equality — cheap,
  but it lives in `mesh_agent/tests.rs`, which the 4.4 close did not otherwise
  touch.

## Triggers — do it when any of these is true

1. The next reason is appended (the moment a fifth copy of the mistake is
   cheapest to prevent).
2. `tracker.mjs cite` gains any list-equality grammar for another reason.
3. `mesh_agent/tests.rs` is next edited for the served-close test.

## Shape when it lands

For 4: one assertion in that test that each `REASONS` entry is in
`AGENT_CLOSED_REASONS`. For 3: either a `cite` rule that reads the
`` `a | b | c` `` list following a marker, or — smaller — a daemon test that
reads `invariants.md` from disk and asserts each registered reason appears in
the `agent.*` bullet (the cross-tree `read_to_string` mould the proto guard
already uses).

## Half closed at gortyn/4.6 (2026-09-23)

The serving seat's test-local list is now held to the registered vocabulary:
`every_stream_end_maps_to_its_own_close_reason` scrapes `AGENT_CLOSED_REASONS`
and refuses a seat-side reason the vocabulary lacks (red under list drift,
`20260923-230544Z-90970-000000`; the pre-guard test stayed green on the same
drift, `20260923-230539Z-90872-000000`). The `invariants.md` copy is still
unguarded; this item stays open for it.

