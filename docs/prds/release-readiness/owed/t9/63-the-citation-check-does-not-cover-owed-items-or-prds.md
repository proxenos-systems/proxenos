# owed/release-readiness/t9/63 — the tracker's citation check does not cover owed items or PRDs, so line-range citations into the release-readiness README drift silently

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it).
> **Filed:** 2026-11-17 — rr-owed-landing, from #863's delta review (finding 7), on the arbiter's ruling rr-863-delta-1; number assigned by proxenos-cf

## The gap

Owed items cite line ranges of `docs/prds/release-readiness/README.md` (`README.md:312`, `:3168-3170` and the like), as evidence for a gate or a record. Nothing checks them. `node tools/tracker/tracker.mjs cite` scopes only `CLAUDE.md`, `.claude/rules/`, `docs/architecture/` and `docs/decisions/`; PRDs, `docs/foundation/` and `docs/future/` are deliberately out (a PRD is a dated record, and a stale citation there is history), and the check resolves test names, symbols and constants, not line ranges (`tools/tracker/README.md`, §Citation lint). So a PR that inserts or removes a line above a cited range leaves every such citation pointing at other text, with `lint` green.

It happened once already in this release-readiness work: #863's own DIST-14 and DIST-15 lines (10 lines at README:243) moved seven cited ranges by 10 (t13/02, t13/23, t13/48, t9/02, t9/03, t9/05, t9/30), and a reviewer found them. They were corrected by hand. A second drift is already in the corpus: t9/26 cites `README.md:289` for "beta updates are manual", which was at `:372-373` before the insert.

## Bounds

- Evidence quality only: a reader who follows a stale cite lands on the wrong row, so a gate's justification looks unsupported. No behaviour changes.
- Citations into the beta-2 branch's README (t13/64, t13/65, t13/67, t13/70) are labelled as beta-2's and move with that branch, not main.

## Candidate fixes (undecided)

- Cite a section anchor or a quoted heading, not a line range, for the owed items' README references.
- Extend `tracker.mjs cite` to verify line-range citations in the owed corpus (a tool change, so the operator's).
- Or accept it: PRDs are records, and the close triage re-reads each cited range when it rules the item.
