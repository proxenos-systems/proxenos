---
paths:
  - "docs/**"
  - "tools/tracker/**"
  - ".claude/rules/*.md"
  - "CLAUDE.md"
  - "README.md"
  - "crates/*/README.md"
---

# Docs + tracker — invariant headlines (path-scoped)

Headlines only. Full normative text: `docs/architecture/invariants.md`
§"Build, image & versioning". Maintenance: a new headline for this subtree
goes HERE, never into CLAUDE.md; CLAUDE.md keeps only cross-cutting rules.

### Build, image & versioning
- Docs don't drift from code: the audit-kind count + workspace version cited in
  the docs are CI-checked (`docs_cite_current_*` in `proxenos-audit`);
  milestone/phase status lives in the phase summary / PRD header + `git log`.
- Doc citations are checked against the tree (`tracker.mjs cite`, run from
  `tracker.mjs lint`; scope CLAUDE.md + `.claude/rules/**` +
  `docs/architecture/**` + `docs/decisions/**`): cited snake_case names must
  resolve, a cited `.sh` enforcer must contain its bullet's tokens, a
  doc-cited `` `CONST = N` `` must equal the code's. It never REQUIRES a
  citation.
- Every checked-in `Cargo.lock` resolves `--locked` at its own workspace root
  (`scripts/check-lockfiles.sh`, gate + CI `license`); locks are discovered,
  skips named with their reason.
- Tracked-doc headers (`docs/decisions/` + `docs/future/`) are machine-read and
  lint-enforced (`tools/tracker`); README index tables are generated regions;
  GitHub issues are a one-way generated mirror (ADR 0025).
