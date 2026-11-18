# owed/release-readiness/t9/60 — the gate and CI never build the ceremony spike's binary test modules

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-11-17 — rr-relay-inputs, found while building #862's fix round, on proxenos-cf's instruction; number assigned by proxenos-cf
> **Fixed:** #862 (f7576a8d) (2026-11-17) — the spike's pinned test step gains `--bin mesh-root` in `scripts/gate.sh`, in `.github/workflows/ci.yml` and in the `--no-run` copy in `.github/workflows/linux-hosted-cache.yml`, so mesh-root's own test module is built and run in the gate and in CI (rr-862-spike-pins-1). Two firing checks in a scratch copy: a mesh-root test module that does not compile, and a failing mesh-root test, each pass the old step (exit 0) and fail the new one (exit 101). The step's warm time is unchanged (4.1 to 4.2 s on mac-dev); an edit to `mesh_root.rs` adds about 1.6 s.

Anchors: `scripts/gate.sh` and `.github/workflows/ci.yml` as of #862's head.

## The gap

The ceremony tools live in `spikes/iroh-mesh`, a workspace of its own. For it, `scripts/gate.sh`
ran `cargo check` (no test targets) and the pinned tests `cargo test --lib --test compose_mint
--test coord_publish_hosted`; CI's `ci.yml` ran the same two commands. Neither built a binary's
own `#[cfg(test)]` module, such as `mesh-root`'s (`src/bin/mesh_root.rs`).

Seen on #862's fix round: a new `mesh-root` test called `parse_relay` without importing it, so
that test module did not compile, and `scripts/gate.sh` (full) still passed. Only the spike's own
`cargo nextest run` caught it. A `mesh-root` test that did not compile, or that failed, passed
both the gate and CI.

## The fix

Fixed in the same PR, on the arbiter's ruling (rr-862-spike-pins-1): every pin of the spike
composer's relay door lives in mesh-root's test module, so no gate would have run them after the
merge. `--bin mesh-root` joins the pinned step in the gate, in CI and in the cache warmer's copy
(f7576a8d); the step is proved to fail on a test module that does not compile and on a failing
test.
