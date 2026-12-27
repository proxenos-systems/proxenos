| Id | Date | Decision |
|---|---|---|
| rr-container-tier-linux-only-1 | 2026-12-22 | Operator: macOS and Windows refuse the container tier, a recipe already stored with it included; a request that names no kind gets the platform's own sandbox. [§](#rr-container-tier-linux-only-1--the-container-tier-exists-on-linux-only) |
| rr-virtualized-box-1 | 2026-12-22 | Operator: on a Mac or Windows the app's Require virtualized box is on and cannot be turned off; a stored container recipe shows it off, with a warning, until it is turned on. [§](#rr-virtualized-box-1--the-require-virtualized-box-where-there-is-no-container-tier) |
| rr-container-tier-texts-1 | 2026-12-22 | Operator: approved by name the texts that follow the refusal: the amendment of ADR 0038, four places in invariants.md, two phrases in vm-backends.md and two places in harness-recipes.md. [§](#rr-container-tier-texts-1--the-normative-texts-on-the-container-tier) |
| rr-container-tier-texts-2 | 2026-12-22 | Operator: corrected the refusal's last sentence, added one sentence to ADR 0038's amendment, and approved six dated notes in closed documents that still described the old behaviour. [§](#rr-container-tier-texts-2--the-words-that-the-review-found-wrong-or-missing) |

### rr-container-tier-linux-only-1 — the container tier exists on Linux only

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** superseded by rr-container-tier-removed-1
- **Question:** macOS and Windows have no container tier, but a request for one ran the VM there (owed/release-readiness/t7/13). Should it be refused, in what words, and what do a request that names no kind and a recipe stored earlier with no kind get?
- **Decision:**
  1. A container create or recipe launch on macOS and Windows refuses `unavailable`, before anything is issued and whatever `allow_container` says. The operator approved the refusal's words.
  2. A request that names no kind gets the platform's own sandbox: the VM on macOS and Windows; on Linux the container tier and its opt-in, as before. A kind number this version does not know is refused on macOS and Windows.
  3. A recipe stored earlier with no kind was stored as a container recipe. Both are refused at launch until the recipe is changed in the app or registered again; proxd converts nothing.
  4. Four `.proto` comments say so. No field, number or value changes.
- **Why:** The operator approved it as asked and gave no further reason. The question's reason: a request for a container ran the VM and was shown as a container.
- **Supersedes:** rr-t7f-4 (in part: that on Windows `--tier container` can be used and restores the managed folder)

### rr-virtualized-box-1 — the Require virtualized box where there is no container tier

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** superseded by rr-container-tier-removed-1
- **Question:** With the container tier refused on macOS and Windows (rr-container-tier-linux-only-1), what does the recipe editor's Require virtualized box do there: stay but locked on, disappear, or keep only a new help text?
- **Decision:** It stays, is on and cannot be turned off. A stored container recipe shows it off, with a warning, and saving with it turned on fixes the recipe in place. The help texts for a Mac or Windows and for Linux are approved. The launch dialog adds no check of its own.
- **Why:** The operator approved it as asked and gave no further reason. The question's reason: without the box, a stored container recipe has no fix in the app.
- **Supersedes:** none

### rr-container-tier-texts-1 — the normative texts on the container tier

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** superseded by rr-container-tier-removed-1
- **Question:** ADR 0038, invariants.md, `.claude/rules/vm-backends.md` and harness-recipes.md said that macOS and Windows run a container request in the VM. Which words replace that once the request is refused?
- **Decision:** The nine texts are approved as proposed. The Windows image paragraph keeps "both kinds", because it describes the mount function, which still answers for both; a new sentence says that only a VM request reaches HCS or AVF. CLAUDE.md and the dated note in ADR 0026 stay as they are.
- **Why:** The operator approved it as asked and gave no further reason.
- **Supersedes:** none

### rr-container-tier-texts-2 — the words that the review found wrong or missing

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-container-tier-removed-1
- **Question:** The review of the change found that the refusal's last sentence is wrong for a recipe saved from now on, that no document says what a capability limited to the container tier covers off Linux, and that closed texts still state the old behaviour. Which words correct them?
- **Decision:** The three sets of words are approved as proposed. The refusal says that a recipe saved without a tier by an earlier version counts as a container recipe. ADR 0038's amendment says that off Linux a capability limited to the container tier no longer covers a request that names no kind. Six dated notes go after the old text, which stays: two in byzantion phase 8, three in release-readiness (the T4b, T7f and harness-image closes) and one in gortyn phase 4. The first words of the T7f note named the wrong cause for the end of the managed folder on Windows; corrected words were approved the same day.
- **Why:** The operator approved it as asked and gave no further reason.
- **Supersedes:** rr-container-tier-linux-only-1 (in part: the last sentence of the refusal's words)
