# ADR 0018 — The cross-node model namespace (native IDs verbatim, alias-mediated)

> **Status:** Accepted
> **Date:** 2026-07-07
> **Ratified:** 2026-07-07 — with the byzantion/phase-4 PRD
> ([`phase-4-fleet-aware-routing.md`](../prds/byzantion/phase-4-fleet-aware-routing.md));
> discharges the `future/0041` Track A requirement ("its own ADR BEFORE any
> beta exposure") ahead of the first external read of a fleet-merged
> `/v1/models`.
> **References:**
> [`future/0041`](../future/0041-phone-app-packaging-and-third-party-surfacing.md)
> Track A (the quasi-freeze rationale + the September phone-adapter splice
> this feeds), the byzantion/phase-2 PRD non-goals (the deferral this
> resolves), [ADR 0017](0017-fleet-inference-data-plane.md) (the data plane
> the namespace rides), `docs/architecture/routing.md` (aliases, class
> targets, `AliasTarget::Any`).

## Context

The moment any external client reads a fleet-merged `/v1/models`, the model
namespace is quasi-frozen: model IDs escape into saved client configs,
presets, and chat histories, and cannot be renamed without breaking them
(`future/0041` Track A — which is why the namespace was barred from the
directory and from any spike aggregation until "the phase-4 ADR").
byzantion/phase-4 merges remote pools into routing and into `/v1/models`,
so the decision is due now. The as-built local namespace is the
`model_variant_id` string as each backend engine reports it (oMLX HF-style
`org/model` paths; LM Studio catalog keys) — slash-delimited, `:`-free,
engine-owned.

## Decision

1. **The fleet namespace is the union of native `model_variant_id`
   strings, verbatim.** No node qualifiers, no synthetic aggregation IDs,
   no proxenos-invented delimiters or prefixes. proxenos introduces no `:`
   into the canonical namespace (slash-delimited vendor-style IDs are
   proven across clients; an Ollama-flavor surface can later render
   `name:tag` without a lossy bijection — 0041's constraint honored by
   construction).
2. **The same string on N nodes is ONE model with N candidates.** The
   routing engine ranks them (locality, distance, headroom); this is the
   desired semantics, not a collision — a fleet serving the same engine
   catalog on two seats offers genuine redundancy under one name.
3. **Different engines' IDs for the "same" weights are DIFFERENT namespace
   entries.** Cross-engine equivalence is operator-expressed via the alias
   table (class targets, `AliasTarget::Any`, exact-model aliases) — the
   alias layer is the stable, operator-owned surface; the native layer is
   engine-owned and truthful. proxenos never rewrites or unifies IDs.
4. **`/v1/models` lists the flag-gated union** (local pools always; remote
   pools IFF `use_fleet_inference`), deduplicated by exact string. With the
   flag off the surface is byte-identical to the single-node one.
5. **Node topology never enters the namespace.** A node-qualified ID would
   leak fleet topology into saved client configs and break the moment a
   pool moves seats — the exact quasi-freeze hazard this ADR exists to
   avoid.

## Consequences

- Namespace stability now rests on native-ID stability, which is
  engine-owned (an engine renaming its catalog entries breaks saved client
  configs exactly as it does for that engine's own direct clients). The
  alias layer is the mitigation proxenos owns.
- `ExactModel` fleet routing across DIFFERENT engines is unrepresentable by
  design (item 3); the byzantion/4.4 locality capstone arm exercises the
  alias surface for exactly this reason.
- The `future/0041` Track C splice (the phone adapter re-pointing onto the
  bound `proxenos/inference/1`) inherits this namespace as-is — "native
  model IDs verbatim, no aggregation" is now normative, not just the
  spike's guard-rail.
- **Revisit trigger:** a real cross-engine collision where the SAME string
  names DIFFERENT models (a genuine aliasing hazard). That failure mode
  gets its own qualification design and ADR; it is not pre-solved here
  (reversibility: qualification can be ADDED behind new names without
  breaking existing verbatim IDs; the reverse migration would break them —
  which is why verbatim-first is the conservative order).
