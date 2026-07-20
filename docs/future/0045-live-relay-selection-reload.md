# future/0045 — Live relay-selection reload (the A′ upgrade to the phase-6 write path)

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking; the recorded A′ upgrade to the
> byzantion/phase-6 relay-selection write path (ADR 0021, ratified with the
> phase-6 PRD — the operator's rider: "err toward A′ unless something more
> elegant emerges"). The app keeps writing `[mesh].relay_selection` in
> `config.toml` (the file stays the single source of truth); a new
> capability-gated RPC re-reads the key and reconciles live through the 5.3
> machinery (the 0→n rebind floor stands). Building it needs its own ADR
> (the launch-defaults invariant recast — the one live-reloadable key), a
> deliberate grant decision, and probably one audit kind. Triggers: the
> multi-seat/org era (seats that can't be hand-restarted); demonstrated
> restart pain.
> **Note:** Recorded upgrade path — ratified with the byzantion/phase-6
> PRD (ledger entry 1) and ADR 0021 (2026-07-10). Nothing here is
> implemented; nothing here is a defect. The operator's sign-off rider is
> the note's charter: *"document the upgrade path prominently — err toward
> the A′ side unless something more elegant emerges."*
> **Date:** 2026-07-10.
> **Related:** [ADR 0021](../decisions/0021-fleet-ui-daemon-contract.md)
> (the contract this upgrades; the full alternatives analysis),
> [`future/0043`](0043-authorized-relay-set-and-relay-entitlement.md) §2
> (selection as mutable policy beneath the ceiling), the byzantion/phase-5
> PRD ledger entries 5–6 (the selection semantics + the 0↔n rebind floor),
> `invariants.md` "Control-plane app + distribution" (the `config.toml`
> launch-defaults invariant an A′ build must recast).

## Context

byzantion/phase-6 ships the relay-selection UX the reversible way (ADR
0021): the app edits `[mesh].relay_selection` in `<state_dir>/config.toml`
(key-scoped, format-preserving) and offers the restart that applies it —
because `relay_selection` is read once at daemon startup, no live-mutation
plumbing exists, and a restart is tolerable in the single-operator era.
The honest cost: a selection change recycles the daemon, killing running
sandboxes/PTYs/in-flight inference on that seat.

## The upgrade (A′)

The app KEEPS writing the file — the file stays the single source of
truth, which is what kills the persistence fork that sank the
live-write-RPC alternative (ADR 0021 "Alternatives") — and a new
capability-gated RPC tells the daemon to **re-read `relay_selection` from
`config.toml` and reconcile live**:

- Re-parse the one key (strict; a malformed file refuses the reload and
  keeps the running selection — fail-closed, loudly).
- Recompute effective = authorized ∩ selected and reconcile through the
  existing live machinery (`insert_relay`/`remove_relay` via the ordered
  reconcile executor — the byzantion/5.3 plumbing, which already applies
  selection changes that arrive via epoch advance).
- The 0→n posture floor STANDS: a seat bound `RelayMode::Disabled` has no
  relay transport to insert into; a reload that would flip 0→n stages
  until rebind, WARN-logged (the recorded phase-5 floor, unchanged).

## What building it requires (recorded so the session inherits the list)

1. **Its own ADR.** This is an invariant recast, not a feature toggle:
   `config.toml` is "launch defaults only" today — A′ makes
   `relay_selection` the ONE live-reloadable key, and the invariant text
   plus CLAUDE.md checklist line must be recast to say exactly that (the
   as-built-beats-staged discipline applies).
2. **A grant decision, deliberately not defaulted** (phase-6 ledger entry
   6): reuse `PoolManage` (one rule with tags 97/98) vs a first
   mesh-policy grant. Decide with the ADR, not by inheritance.
3. **Probably one audit kind.** An APPLIED live policy change is a
   consequential daemon operation (unlike the phase-6 file edit, which
   the daemon only ever reads at launch); pairs with the org-era
   relay-policy evidence trigger recorded in the phase-5 audit-kinds
   rider. Kinds count + citations move with it.
4. **The wire tag** (append-only, next free), the supervisor `Event` arm,
   and the reload's interaction with a concurrent epoch advance (the
   ordered executor serializes — verify, don't assume).
5. **UI recast**: the staged configured-vs-effective badge (phase-6.3)
   collapses to an "apply now" affordance; the restart affordance remains
   for the 0→n floor.

## Triggers

- **The multi-seat / org era** — seats an operator cannot hand-restart
  (the moment the restart cost stops being a local inconvenience).
- **Demonstrated restart pain** — the operator hitting the
  selection-change-kills-my-sandboxes edge in real use.
- **The operator's standing rider**: a more elegant shape appearing
  supersedes A′ — bring it to the ADR instead of building this note
  verbatim.
