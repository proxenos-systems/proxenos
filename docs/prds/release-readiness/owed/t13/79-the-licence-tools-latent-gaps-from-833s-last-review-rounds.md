# owed/release-readiness/t13/79 — the licence tool's latent gaps from #833's last review rounds

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate: proposed, not yet ruled — before the product's public launch (filer's proposal; the severity is also the filer's proposal)
> **Filed:** 2026-11-09 — the rr-licence-texts builder, from #833's last review deltas and their one-lens reads (rr-licence-texts-34: findings are filed here unless one is real on a package the project ships); number assigned by proxenos-cf

## What is owed

The first three are latent: at #833's merge, no package the project ships hits them. The fourth
describes what ships today. Each is a fact about `tools/licences/licences.mjs` and its generator;
how to close each, or whether to, is open.

- **An exception id with a version suffix** (review finding F7). `mentionsException` reads "X
  WITH Y" by Y's name with every hyphen-separated part adjacent, so an id like
  `Classpath-exception-2.0` is not found in a text that names "the Classpath exception" without
  the version, and the conjunct fails `no-text` loudly. No shipped package has a WITH id today.
- **An SPDX identifier line counts as the exception** (lens read 4, at ff976afa).
  `mentionsException` accepts a text whose only mention of Y is an `SPDX-License-Identifier:`
  line, so a plain X text with such a line covers an "X WITH Y" conjunct. No shipped package has
  one.
- **Folders and links the scan skips** (lens read 5, at ff976afa). `scanPackage` skips folders
  named `.*`, `target` or `node_modules`, and reads regular files only, not symlinks. The skips of
  `target/` (build output) and `node_modules/` (a nested package is its own package) are
  deliberate. A licence or COPYRIGHT file in a dot folder (`.reuse/`, whose `dep5` can carry
  copyright lines) or behind a symlink would be neither shipped nor reported. The local registry
  and the bundled npm packages hold none.
- **Source-file notices the generator does not extract** (review finding F3, facts only).
  cargo-about 0.9.3 extracts some licence notices from source-file headers, and they ship as the
  package's own text (rr-licence-texts-34). ring 0.17.14's sources carry notices it does not
  extract: "Copyright 2018 Trent Clarke." (`src/debug.rs`), and 13 of the 32 Brian Smith year
  forms. They do not ship. The README says what ships: each package's licence and notice files,
  and the notices the generator extracts.
