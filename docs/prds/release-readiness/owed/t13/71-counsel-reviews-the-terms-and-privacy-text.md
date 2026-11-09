# owed/release-readiness/t13/71 — counsel reviews the terms and privacy text

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate: the product's public launch** (the soft-public-availability gate, the first
> App Store release); not the website's deploy.
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decision of 2026-11-08, its scope pinned by the arbiter that evening; number assigned by proxenos-cf

## What is owed

Counsel reviews two things:
- the finished `/terms/` and `/privacy/` text, which the website repository's legal-pages change
  adds;
- the open counsel points that `owed/release-readiness/t13/69` names, among them whether
  TestFlight is outside Texas SB 2420.

## Bounds

- That legal-pages change merges as a step before the first external TestFlight build, after
  `owed/release-readiness/t13/64`. Counsel's review is not a condition of that merge.
- This item gates the product's public launch only.
