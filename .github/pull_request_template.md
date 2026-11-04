## Summary

<!-- What does this PR change, and why? -->

## Evidence touched

<!-- Only when `node tools/evidence/evidence.mjs touched origin/<base>` names a
record (a FAIL line, or the advisory list): one line each, else delete this
section. A FAIL also needs a `Re-verified: <record> <pin> — splice <run id> at
<sha> | mechanical: <why> | operator ruling <date>` trailer on a commit
(docs/plan-template.md §Evidence). -->

- `<record>` — re-run green at the head · re-collected · not affected, because …

## Checklist

- [ ] I have signed the project **CLA** (see [CONTRIBUTING.md](../CONTRIBUTING.md)); the CLA bot will confirm.
- [ ] Commits are `Signed-off-by` (DCO).
- [ ] New `.rs` files under `crates/` carry the `// SPDX-License-Identifier: AGPL-3.0-only` header.
- [ ] Acceptance gate green: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace`, `cargo test --doc --workspace`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace` (`scripts/gate.sh` runs them all).
- [ ] New dependencies pass `cargo deny check licenses` (AGPL-outbound-compatible).
