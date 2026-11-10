# owed/release-readiness/t13/71 — counsel reviews the terms and privacy text

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate: the product's public launch** (the soft-public-availability gate, the first
> App Store release); not the website's deploy.
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decision of 2026-11-08, its scope pinned by the arbiter that evening; number assigned by proxenos-cf

## What is owed

Counsel reviews five things:
- the finished `/terms/` and `/privacy/` text, which the website repository's legal-pages change
  adds;
- the open counsel points that `owed/release-readiness/t13/69` names, among them whether
  TestFlight is outside Texas SB 2420;
- procfs's documentation terms (GFDL 1.2, a GPL manual notice) in a shipped crate's COPYRIGHT
  file. The proxd Linux bundle and the AppImage ship that file in full
  (`owed/release-readiness/t13/59`, ruling rr-licence-texts-17);
- the gtk-rs crates' COPYRIGHT files, which name the LGPL for the GNOME libraries they bind
  (rr-licence-texts-19, ratified by the operator under rr-licence-texts-26);
- the licence check's scope: it does not judge the content of a package's own licence files,
  which ship as the package carries them (getset 0.1.7 ships an unfilled MIT template as
  carried), and ring 0.17.14's ISC notices from its source-file headers ship exactly as
  extracted, 20 notices (rr-licence-texts-31, -32).

## Bounds

- That legal-pages change merges as a step before the first external TestFlight build, after
  `owed/release-readiness/t13/64`. Counsel's review is not a condition of that merge.
- This item gates the product's public launch only.
