# proxenos-grants

What a factor-signed grant *means* (gortyn/1.1, [ADR 0029](../../docs/decisions/0029-factor-signed-grant-records.md)).

`proxenos-mesh-cert` owns the grant record and grant-set **format** — the signed
bytes, the domain labels, the signature check — and carries the class-specific
binding as opaque bytes it deliberately cannot interpret. This crate owns the
other half. It persists nothing, performs no I/O, and changes no shipped code
path on its own: time and the use-count ledger arrive as parameters.

Its jobs:

1. **The class registry** — `ssh-admission`, `ssh-signing`, `inference-egress`,
   and the designed-only `privileged-command`, mapped to the wire discriminants
   and to append-only audit strings.
2. **The per-class binding codecs** — prost messages whose bytes ride inside the
   signed record, decoded **canonically** (decode → re-encode → byte-compare) so
   an unknown tag, an unsorted set, or a non-minimal varint refuses rather than
   riding invisibly inside a human's signature.
3. **The partial orders** — one `is_at_most_as_permissive_as` per class, the
   `Attenuable` idiom, backing the narrow-only mint gate. Sound in one direction
   specifically: it may refuse a narrowing, but it must never admit a widening.
4. **The one shared verify path** — `verify` / `covered` / `sign_verdict`, called
   by all three enforcement points. Three separately-written verifiers would be
   three chances to disagree about what a grant authorizes, and a disagreement
   here surfaces as authorization nobody granted.
5. **The ledger seam** — `GrantLedger`, whose implementation supplies
   exactly-once spending under concurrency. The in-memory one is test-only by
   construction: a memory ledger re-arms every spent budget on restart.

## Two properties worth stating outright

**Wildcards are affirmative bits, never emptiness.** Every dimension that can
mean "any" carries its own `any_*` flag, and a set is either non-empty or its
flag is set — never both, never neither. Under an empty-means-any encoding,
deleting the last member of a set renders to an approver as a deletion — which
reads as *narrowing* — while signing that dimension's maximal widening.

**Budgets gate new operations; they never tear down live ones.** `covered()`
skips the ledger on purpose. A count-of-1 admission grant would otherwise kill
the very stream it just admitted. Teardown belongs to revocation-by-omission and
TTL expiry.

## Dependencies

`proxenos-mesh-cert`, `prost`, `thiserror`, `async-trait` — and nothing else in
the workspace. No store, mesh, routing, or prover edge, so the verify path
cannot acquire an I/O dependency by accident.
