# Naming

The project is **Proxenos** (Greek πρόξενος — a citizen of one polis who
voluntarily hosted, represented, and advocated for visitors from another).
The metaphor encodes the platform's structural commitment: the daemon is
trusted by both parties and belongs to neither. See the top-level
[`README.md`](../README.md) for the longer etymology.

## Spelling

Apply these forms consistently. Pull-request reviewers should reject
deviations.

- **`Proxenos`** — prose, headers, titles, product naming. Title-case
  in narrative.
- **`proxenos`** — code identifiers, paths, crate names,
  lower-case contexts. URLs use the lower-case form.
- **`PROXENOS_`** — environment-variable prefix.
- **`proxd`** — daemon binary specifically (Unix-daemon convention,
  matching `sshd` / `dockerd`). Also `proxd-*` for daemon-bootstrap
  helpers — e.g. `/sbin/proxd-init`, the macOS shell trampoline that
  modprobes vsock then execs the agent entrypoint.
- **`proxenos-*`** — every workspace crate; all binaries except `proxd`;
  system components the daemon launches, e.g.
  `/sbin/proxenos-agent-entrypoint`.
- **`πρόξενος`** — acceptable in doc flavor (etymology notes, README
  intro), not in normative spec text.

Spellings explicitly **not** to use: `Proxenus`, `Proxeny`, `Proxenia`,
`Proxen`, or any other variant. The form is fixed.
(Drill G, merge-queue S3: a throwaway line that never lands; second push.)

## Generation codenames — poleis

Major product generations are code-named after **Greek poleis, assigned in
Greek-alphabet order**: generation N takes a polis whose Greek name begins
with the Nth letter. The scheme extends the project metaphor (a proxenos
brokers *between poleis*; each generation is a city-state), the ordinal
survives as the letter (Byzantion **is** the "beta" generation) without
release-stage vocabulary ("alpha"/"beta") ever appearing in a qualifier, and
names are **unique by construction** — one letter, one polis, no collisions.
`vX.Y` labels are reserved for actual SemVer releases.

Rules:

- **Lowercase in qualifiers and paths** (`byzantion/phase-1`,
  `docs/prds/byzantion/`); **Title-case in prose** (Byzantion) — the
  `proxenos`/`Proxenos` rule.
- A codename is **assigned when its track opens**; the sketch below is a
  non-binding menu — confirm the name (and its polis-hood) at assignment.
- **Historical labels are not rewritten** (the `solenoid` precedent): the
  closed `foundation/` and `v1.0/` tracks keep their labels in docs, commits,
  and qualifiers. Argos (Α) is recorded as the v1.0 generation's codename for
  the mapping's sake, but `v1.0/phase-N` remains the canonical citation for
  that track.
- Minor roadmap tracks (v1.1 Lemonade, v1.2 vLLM) ride *within* a generation;
  whether they take sub-names is decided if/when one opens.
- Roadmap↔SemVer: Argos ships as `1.0.0`; Byzantion (mesh) as `2.0.0`; Gortyn
  (the factor-grant plane + fleet SSH) as `3.0.0`. (Dev-time
  `0.x` numbering is a separate, decoupled convention — [`versioning.md`](versioning.md).)

Assigned:

| Letter | Generation | Polis | Status |
|---|---|---|---|
| Α (alpha) | 1st — single-machine platform | **Argos** (Ἄργος) | retro-mapped; `v1.0/` labels stand |
| Β (beta) | 2nd — mesh | **Byzantion** (Βυζάντιον) | phases 1–10 closed (`0.22.0`) |
| Γ (gamma) | 3rd — the factor-grant plane + fleet SSH | **Gortyn** (Γόρτυς — the Gortyn Law Code) | ACTIVE — track opened 2026-08-08; phases 1–6 closed (`0.24.0` / `0.25.0` / `0.26.0` / `0.27.0` / `0.28.0` / `0.29.0`), no phase open |

Sketch — the remaining 21 letters (non-binding). Ordering is by the **Greek**
initial; note that Η/Υ/Ῥ names transliterate into Latin script with a leading
H/Hy/Rh, so the English initial does not always match the ordinal letter:

| Letter | Polis | Greek | Note |
|---|---|---|---|
| Δ (delta) | Delos | Δῆλος | the Delian League treasury |
| Ε (epsilon) | Ephesos | Ἔφεσος | Ionia |
| Ζ (zeta) | Zakynthos | Ζάκυνθος | Ionian island polis |
| Η (eta) | Herakleia | Ἡράκλεια | many homonyms — pick the epithet at assignment |
| Θ (theta) | Thebai | Θῆβαι | Thebes |
| Ι (iota) | Ithake | Ἰθάκη | Ithaca |
| Κ (kappa) | Korinthos | Κόρινθος | Corinth |
| Λ (lambda) | Larisa | Λάρισα | Thessaly |
| Μ (mu) | Miletos | Μίλητος | Thales' city |
| Ν (nu) | Naxos | Νάξος | Cyclades; also the first Sicilian colony |
| Ξ (xi) | Xanthos | Ξάνθος | Hellenized Lycian; strictly-Greek fallback Xyniai (Ξυνιαί) |
| Ο (omicron) | Olynthos | Ὄλυνθος | head of the Chalkidian League |
| Π (pi) | Pylos | Πύλος | Messenia (alts abound: Pella, Plataia, Pergamon) |
| Ρ (rho) | Rhodos | Ῥόδος | the 408 BC synoikism |
| Σ (sigma) | Sparta | Σπάρτη | |
| Τ (tau) | Taras | Τάρας | Tarentum, Sparta's colony (alt Tegea) |
| Υ (upsilon) | Hypata | Ὑπάτη | Ainis; thin letter |
| Φ (phi) | Phokaia | Φώκαια | the colonizers who founded Massalia |
| Χ (chi) | Chalkis | Χαλκίς | Euboea |
| Ψ (psi) | Psophis | Ψωφίς | Arcadia; thin letter |
| Ω (omega) | Oropos | Ὠρωπός | polis status debated; alt Oreos (Ὠρεός) |

## Historical name

Originally `project-solenoid` (working title chosen early in
development). Renamed to `proxenos` on **2026-05-24** between
v1.0/3.2 (architectural decisions) and v1.0/3.3 (egress proxy
implementation). Old commits and pre-rename audit-log entries still
reference `solenoid-*`; those are historical and intentionally not
rewritten. The same non-rewrite rule covers the generation-codename
adoption (2026-07-01): pre-Byzantion docs and commits that say
`v2.0/phase-N` mean `byzantion/phase-N`.
