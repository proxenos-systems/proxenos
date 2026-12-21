## Summary

**Tier:** <!-- T1 security or normative, T2 ordinary code, T3 docs or record only: docs/build/review-process.md, "Risk tiers" -->

<!-- What does this PR change, and why? -->

## Evidence touched

<!-- Only when `node tools/evidence/evidence.mjs touched origin/<base>` names a
record (a FAIL line, or the advisory list): one line each, else delete this
section. A FAIL also needs a `Re-verified: <record> <pin> — splice <run id> at
<sha> | mechanical: <why> | operator ruling <date>` trailer on a commit
(docs/plan-template.md §Evidence). -->

- `<record>` — re-run green at the head · re-collected · not affected, because …

## For outside contributors

<!-- Maintainers: delete this section. -->

- [ ] I have signed the project **CLA** (see [CONTRIBUTING.md](https://github.com/proxenos-systems/proxenos/blob/main/CONTRIBUTING.md)); the CLA bot will confirm.
- [ ] Commits are `Signed-off-by` (DCO).
- [ ] New `.rs` files under `crates/` carry the `// SPDX-License-Identifier: AGPL-3.0-only` header.
- [ ] Acceptance gate green: `scripts/gate.sh` (`GATE: PASSED`; its core checks are fmt, clippy, `cargo nextest run --workspace --features proxenos-prover/smt`, `cargo test --doc --workspace --features proxenos-prover/smt` and `cargo doc --no-deps --workspace --features proxenos-prover/smt`).
- [ ] New dependencies pass `cargo deny check licenses` (AGPL-outbound-compatible).
