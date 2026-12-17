| Id | Date | Decision |
|---|---|---|
| rr-review-tiers-2 | 2026-11-27 | Operator, on #884's first review: a PR takes the highest tier any of its changes falls in, `.github/workflows/` is T1 and `.claude/skills/` is T2, T3's one delta is earned only by a factual defect, a T1 PR's first review runs at `high` by default, and the PR template prompts for the tier. [§](#rr-review-tiers-2--a-pr-takes-its-highest-tier-and-t3s-one-delta-needs-a-factual-defect) |
| rr-review-tiers-1 | 2026-11-26 | Operator: every PR carries a risk tier (T1 security or normative, T2 ordinary code, T3 docs or record only); on the PR, a delta review follows a fix push on T1 and T2 while the last review found a code defect or a test gap, T3 gets at most one delta, and a third or later delta on one PR needs the operator's go-ahead. [§](#rr-review-tiers-1--pr-review-deltas-follow-the-prs-risk-tier) |

### rr-review-tiers-1 — PR review deltas follow the PR's risk tier

- **Date:** 2026-11-26
- **Decided by:** operator
- **Status:** partly superseded by rr-review-tiers-2
- **Question:** A process audit found that delta reviews kept finding code defects on code PRs, while on docs-only PRs every delta finding was prose. Should the PR's delta rounds keep a fixed count (one delta, two on a close, record or version-bump PR, a further one only for a MAJOR), or follow the PR's risk?
- **Decision:** Each PR carries a risk tier, named in its first body and judged again whenever its diff changes; anyone may raise it, and only the operator lowers it. T1 is security or normative work (keys, trust files, the relay or seat door, invariants, CLAUDE.md, rules, ADRs, publication), T2 ordinary code including tooling, T3 docs or record only. On T1 and T2 a delta follows a fix push while the last review found a code defect or a test gap; on T3 at most one delta; a wording or polish finding never earns one; a third or later delta on one PR also needs the operator's go-ahead. It replaces the PR caps the operator set on 2026-10-09 and 2026-10-23; the local round's cap stands. `docs/build/review-process.md` carries the rule.
- **Why:** The audit's measure: on code PRs the second, third and fourth review rounds still found code defects, so a fixed cap stopped reviews that were still finding them; on docs-only PRs a delta found only wording.
- **Supersedes:** rr-t13-11-7 (in part: item 3, the PR review cap), rr-704-7 (in part: item 3)

### rr-review-tiers-2 — a PR takes its highest tier, and T3's one delta needs a factual defect

- **Date:** 2026-11-27
- **Decided by:** operator
- **Status:** partly superseded by rr-review-post-unasked-1
- **Question:** The first review of the PR carrying rr-review-tiers-1 found that the tier lists left some paths in no tier and gave no tier for a PR whose changes fall in more than one, that T3's one delta had no earning condition, that T1 changed nothing at a PR's first review while a separate "risky PR" list chose its effort, and that the PR template did not prompt for the tier the rule depends on. How are they settled?
- **Decision:** A PR takes the highest tier any of its changes falls in. `.github/workflows/` is T1 and `.claude/skills/` is T2. On T3 the one delta is earned only by a factual defect (a wrong cite, run id or pin), never by wording. A T1 PR's first review runs at `high` effort by default, in place of the doc's separate "risky PR" list; the maintainer's offer of effort and model can still change it. The PR template's Summary gains a one-line Tier prompt.
- **Why:** A rule that names a tier for every PR and an earning condition for every delta leaves nothing to guess at the delta request.
- **Supersedes:** rr-review-tiers-1 (in part: T3's delta condition)
