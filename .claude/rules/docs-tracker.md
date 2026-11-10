---
paths:
  - "docs/**"
  - "tools/tracker/**"
  - ".claude/rules/*.md"
  - "CLAUDE.md"
  - "README.md"
  - "crates/*/README.md"
  - "**/Cargo.toml"
  - "**/Cargo.lock"
  - "scripts/check-lockfiles.sh"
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
  `docs/architecture/**` + `docs/decisions/**` (the rulings ledger and its
  `pending/` fragments excepted: their entries are immutable)): cited
  snake_case names must resolve, a cited `.sh` enforcer must contain its
  bullet's tokens, a doc-cited `` `CONST = N` `` must equal the code's. It
  never REQUIRES a citation.
- A file many PRs add to in one place takes per-PR fragments, folded at the
  version bump: `tools/tracker/README.md`, "Files many PRs add to"
  (rr-process-12).
- Every checked-in `Cargo.lock` resolves `--locked` at its own workspace root
  (`scripts/check-lockfiles.sh`, FIRST in the gate and CI `license`, before
  any cargo step that would rewrite a stale lock); skips named with reasons.
- Every lock that builds `proxenos-grants` resolves `Cargo.lock`'s url/IDNA
  stack (`IDNA_STACK`, enforced in `scripts/check-lockfiles.sh`): the
  `idna_adapter` pin's manifest edge lives in `proxenos-grants`, so the seat
  and mesh-root canonicalize endpoint hosts on one backend and one data set.
- Tracked-doc headers (`docs/decisions/` + `docs/future/`) are machine-read and
  lint-enforced (`tools/tracker`); README indexes are generated regions;
  GitHub issues are a one-way generated mirror (ADR 0025).
- A phase's deferrals are owed items under `docs/prds/<track>/owed/<phase>/`,
  linted and indexed but never mirrored (`sync` loads only corpora with an
  `issue` spec, `sync.test.mjs`); the close triage gives each a fate, and
  `lint` refuses an `Owed` item in a closed dir and a Follow-up past the next
  close. A later diff that edits a record's cited pin needs `Re-verified:`
  (`evidence.mjs touched`, CI `docs-tracker`).
