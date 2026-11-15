# docs/prds/

Product PRDs for the platform's release tracks.

## Structure

```
prds/
├── README.md            (this file)
├── repo-correctness-hardening.md   cross-cutting correctness fixes (not phase-scoped)
├── release-readiness/   cross-cutting: the gates to the internal TestFlight beta and the public release
│   ├── README.md        the two gates, the beta ring + Apple-team cutover, the wave plan, hoisted futures
│   └── ux.md            the desktop app (T4) + Proxenos Root pass 2 (T3): the UX PRD and its mockups (ux/)
├── v1.0/                v1.0 single-machine platform (generation Α — "argos"; label retained)
│   ├── README.md        v1.0 phase plan + dependency graph
│   └── phase-N-*.md     per-phase PRDs (lands as each is written)
├── v1.1/                v1.1 Lemonade backend addition (forthcoming; rides within Argos)
├── v1.2/                v1.2 vLLM backend addition (forthcoming; rides within Argos)
├── byzantion/           generation Β — mesh + paid tiers (formerly labeled v2.0)
│   ├── README.md        Byzantion phase plan (phases 1–10 closed)
│   └── phase-N-*.md     per-phase PRDs (lands as each is written)
├── gortyn/              generation Γ — the factor-grant plane + fleet SSH (open-ended)
│   ├── README.md        Gortyn phase plan (phases 1–6 closed; later phases append)
│   └── phase-N-*.md     per-phase PRDs
├── android/             the Android root app (PLANNED; track name open)
│   ├── README.md        the PRD skeleton
│   └── research-2026-11.md   the T10 research note
└── join-ceremony/       the phone-driven add of a machine (DRAFT; its host spike ran; plan 1 is rewritten as the join's own settings file and awaits its review; the relay-door plan's wording waits for the relay builder's first run)
    └── README.md        the PRD: the trust and transfer model, and the add itself
```

Major product generations are code-named after Greek poleis in Greek-alphabet order
(Argos, Byzantion, …); `vX.Y` is reserved for actual SemVer releases. Closed tracks
keep their historical labels (`v1.0/` stays `v1.0/`). Convention, mapping, and the
full letter sketch: [`docs/naming.md`](../naming.md).

## How this relates to `docs/foundation/`

`docs/foundation/` contains per-phase PRDs and summaries for the **shipped substrate** (code Phases 1–4.5e: identity, capabilities, credentials, sandboxing). Those PRDs describe what was built and the normative invariants.

`docs/prds/` contains per-phase PRDs for **product work built on top of the substrate**. The boundary is: anything that consumes the foundation as a dependency rather than extending it.

The split exists because foundation PRDs are stable (they describe shipped behavior) while product PRDs are forward-looking (they describe what to build next). Treating them as separate makes navigation easier and reduces the temptation to retrofit foundation PRDs as product specs.

## How this relates to `docs/architecture/`

`docs/architecture/principles.md` and `docs/architecture/amendments/*.md` define the system's structural commitments at the principle level. Product PRDs *implement* those commitments; they don't redefine them. If a PRD finds itself adding a new principle or modifying an existing one, that's a sign the PRD should pause and an amendment should land first.

## Order of consumption

When reading a v1.0 phase PRD, the recommended prior-context loadout:

1. The phase's parent README (`docs/prds/v1.0/README.md`) for the dependency graph.
2. `docs/architecture/principles.md` and any amendments that the phase explicitly references.
3. Relevant `docs/decisions/*.md` ADRs.
4. The relevant `docs/foundation/phase-N-*.md` PRDs for any substrate the phase consumes.
5. The phase PRD itself.

This is the order CLAUDE.md should also imply, and the order in which most cross-references will compose well.
