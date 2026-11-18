# owed/release-readiness/t9/28 — the windows-family tripwire checks only two crates, and only by 0.MINOR
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing: neither limit is reachable today (one version each of `windows`
> 0.62.2, `windows-core` 0.62.2, `windows-result` 0.4.1 in `Cargo.lock`, all 0.x), and what it
> guards is a red Windows build, not a runtime fault (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-31 — rr-zip-advisory, #791's second delta, by proxenos-cf's triage

## The gap

`cargo_lock_windows_family_edges_are_consistent` (`crates/proxenos-audit/src/lib.rs`) has two limits, which its
doc comment names:
- **It compares only `windows` against `windows-core`.** A stanza pairing `windows` with another generation-bound
  sibling goes unchecked. netwatch lists `windows` and `windows-result`, for example, so a second `windows-result`
  plus a re-roll of that edge passes.
- **It compares by the second version field, the 0.MINOR.** That's the right family key only while both crates are
  0.x. At 1.x, the compatible 1.0.0 and 1.1.0 would fail with no rebind that could fix it, and a mismatched 1.2.0
  and 2.2.0 would pass.

## Bounds

- **Windows lane, cold cache:** what it guards against is the #187 compile break, a red build rather than a runtime
  fault.
- **Only the `windows` / `windows-core` pair has been observed breaking.** No sibling has.
- **Neither limit is reachable today:** the lock holds one version of each of these crates, and both are 0.x.
- **Existed before #791:** #791 fixed a third limit, a second version of just one of the two crates, and left these.

## Done when

The tripwire covers the generation-bound `windows-*` siblings and keys families by semver compatibility, or a
written reason says why it needn't.
