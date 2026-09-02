# future/0081 — the byzantion/phase-3 PRD still carries R42's inverted envelope sentence

> **Status:** Resolved
> **Kind:** defect
> **Severity:** trivial
> **Blocking:** Nothing. The code, its doc comment, and the same PRD's own later
> paragraph all state the contract correctly; this is one stale sentence in a
> dated planning record.
> **First flagged:** repo-correctness hardening M12/R42 (2026-08-19) — the code
> half was fixed by Group D; this PRD instance was found in the integration pass.
> **Owner:** founder
> **Resolved:** signing-key rotation (2026-09-02) — errata blockquote added
> beside the sentence in `docs/prds/byzantion/phase-3-cross-machine-identity.md`,
> in the shape `docs/prds/v1.0/phase-3-network-policy.md` uses for its own
> transposed lattice block. The PRD body is unedited: the record of what the
> phase believed stands, with the correction beside it.

## The sentence

`docs/prds/byzantion/phase-3-cross-machine-identity.md:378-379` says
`verify_envelope` "takes the presenting peer's TLS-verified `EndpointId`".

It does not. The parameter is `local_endpoint_id`: the **serving seat's own**
endpoint id, which the verifier resolves the clause-4 audience against. The same
document states it correctly at `:487-488` — "the serving gate passes its OWN
endpoint id to `verify_envelope`" — so the file contradicts itself, and the
wrong half comes first.

This is the same inversion as R42, which Group D fixed at
`crates/proxenos-mesh-cert/src/envelope.rs`. R42's severity note applies here
too: it is a doc defect on a security-critical function, and the specific harm is
a future caller who follows the documentation and passes the *peer's* id, which
would make the audience check compare a value against itself.

## Why it is only trivial

A phase PRD is a dated record of what was planned and built, not a contract
re-read before a change — which is exactly why `tracker.mjs cite` deliberately
excludes `docs/prds/` from its scope. Nothing branches on this sentence, and the
authoritative statement lives in the function's own doc comment and in
`invariants.md`.

Left open rather than fixed in the hardening batch for the reason the batch
applied throughout: editing a closed phase's PRD body rewrites the record of what
that phase believed. The honest repair is an errata line beside it, in the shape
`docs/prds/v1.0/phase-3-network-policy.md` already uses for its own transposed
lattice pseudocode.
