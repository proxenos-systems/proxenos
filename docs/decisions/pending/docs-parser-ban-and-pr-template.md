| Id | Date | Decision |
|---|---|---|
| rr-parser-ban-line-1 | 2026-12-15 | Operator: CLAUDE.md's code conventions gain a working rule that no new or widened hand-written parser or reader of a structured format is added without the operator's approval, asked first with a well-maintained off-the-shelf option named. [§](#rr-parser-ban-line-1--no-new-or-widened-hand-written-parser-without-the-operators-approval) |

### rr-parser-ban-line-1 — no new or widened hand-written parser without the operator's approval

- **Date:** 2026-12-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The rule against new or widened hand-written parsers of structured formats lived only in session notes. Does it go into CLAUDE.md, and in what words?
- **Decision:** Yes, as one bullet under Code conventions: no new or widened hand-written parser or reader of a structured format (YAML, TOML, JSON, shell, logs, workflow or config text), in any repo or step, without the operator's approval, asked first with a well-maintained off-the-shelf option named; a hand lint over config text is fixed by its words, never hardened. The operator approved the wording with one change, naming the option as a well-maintained off-the-shelf one. It takes five lines, since the four-line cap applies to the checklist only.
- **Why:** A hand parser of a format with a maintained library is new attack and maintenance surface, and hardening a hand lint widens it; asking first, with the library named, keeps that choice with the operator.
- **Supersedes:** none
