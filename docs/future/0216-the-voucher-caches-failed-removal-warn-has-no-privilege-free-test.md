# future/0216 — The voucher cache's failed-removal WARN has no privilege-free test

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** Not blocking. `settle_cached_voucher`
> (`crates/proxenos-daemon/src/entitlement.rs`, R4b / `future/0215`) WARNs
> when it cannot remove a cached relay voucher it withheld, and returns the
> same "not held" as a successful removal. No test reaches that arm: removal
> is by identity, so the file must still read as the judged token, and a
> readable file that cannot be removed needs a permission fault, which Linux
> root ignores. A change that drops or downgrades that WARN passes every test.
> **Resolved:** release-readiness (2026-12-23) — with `future/0306`, on the
> branch `fix/windows-voucher-cache`: `a_withheld_cache_that_cannot_be_removed_is_named`
> holds the cache open without `FILE_SHARE_DELETE` and reads the WARN. It runs on
> Windows only. With the WARN taken out it failed there (run
> `20261224-002935Z-11360-000000`); without a splice it passed (run
> `20261224-002659Z-15628-000000`).
> **Trigger:** a test-seam or platform helper that makes a readable file
> unremovable without privileges (for example a Windows share-mode handle
> without `FILE_SHARE_DELETE`, or a read-only parent directory on a non-root
> Unix lane with the root case skipped by name), or a change to that arm.
> **Related:** [`0215`](0215-voucher.md) (the guard and its close).
