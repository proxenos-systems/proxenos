# owed/release-readiness/t9/78 — the Firecracker share test checks bun's `.bin` with `-x` only

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it):
> npm stays the supported installer on the share; the gap is in what a test proves, not in
> shipped behaviour.
> **Filed:** 2026-11-19 — PR #869 (the Bun 1.4.4 bump), from its first review (run 44593875047, an
> inline finding at `crates/proxenos-sandbox/tests/integration/firecracker.rs:3739`), on the
> arbiter's terms (rr-bun-bump-review1-triage-1); number assigned by proxenos-cf

*Severity minor is the filer's proposal; the severity is the operator's call, pending.*

## The gap

`live_fc_share_link_semantics_and_installers` pins `BUN-SHARE-BIN: USABLE`, which the guest script
prints on `[ -x node_modules/.bin/probe-tool ]` alone (`firecracker.rs:3597`). The npm arm runs
its `.bin` (`:3589`); the bun arm does not. A bun-installed `.bin` that passes `-x` but fails to
run through the 9p share would still pass the test. Ruling rr-bun-bump-fc-share-1 kept the
execution check out of #869.

## What closes it

The bun arm runs `node_modules/.bin/probe-tool` as the npm arm does, and the pin asserts its
output.
