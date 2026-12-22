# owed/release-readiness/t9/78 — the Firecracker share test checks bun's `.bin` with `-x` only

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-11-19 — PR #869 (the Bun 1.4.4 bump), from its first review (run 44593875047, an
> inline finding at `crates/proxenos-sandbox/tests/integration/firecracker.rs:3739`), on the
> arbiter's terms (rr-bun-bump-review1-triage-1); number assigned by proxenos-cf
> **Fixed:** PR #997 (2026-12-21) — shipped crates/proxenos-sandbox/tests/integration/firecracker.rs::live_fc_share_link_semantics_and_installers; deviation none; pin crates/proxenos-sandbox::live_fc_share_link_semantics_and_installers; run 20261222-045408Z-679155-000000 MET 0/1; applies when PROXENOS_LIVE_FIRECRACKER_TESTS is set on a Linux host with KVM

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

Control: 20261222-045405Z-678957-000000, VIOLATED 1/0. In the MET run the program still passed the old `-x` check and did not run. What was found: bun 1.4.4's `.bin` runs through the share.
