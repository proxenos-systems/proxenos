## Summary

<!-- What does this PR change, and why? -->

## Checklist

- [ ] I have signed the project **CLA** (see [CONTRIBUTING.md](../CONTRIBUTING.md)); the CLA bot will confirm.
- [ ] Commits are `Signed-off-by` (DCO).
- [ ] New `.rs` files under `crates/` carry the `// SPDX-License-Identifier: AGPL-3.0-only` header.
- [ ] Acceptance gate green: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace`.
- [ ] New dependencies pass `cargo deny check licenses` (AGPL-outbound-compatible).
