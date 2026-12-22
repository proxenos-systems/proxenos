| Id | Date | Decision |
|---|---|---|
| rr-container-tier-linux-only-1 | 2026-12-22 | Operator: macOS and Windows refuse the container tier, a recipe already stored with it included; a request that names no kind gets the platform's own sandbox. [§](#rr-container-tier-linux-only-1--the-container-tier-exists-on-linux-only) |

### rr-container-tier-linux-only-1 — the container tier exists on Linux only

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** macOS and Windows have no container tier, but a request for one ran the VM there (owed/release-readiness/t7/13). Should it be refused, in what words, and what do a request that names no kind and a recipe stored earlier with no kind get?
- **Decision:**
  1. A container create or recipe launch on macOS and Windows refuses `unavailable`, before anything is issued and whatever `allow_container` says. The operator approved the refusal's words.
  2. A request that names no kind gets the platform's own sandbox: the VM on macOS and Windows; on Linux the container tier and its opt-in, as before. A kind number this version does not know is refused on macOS and Windows.
  3. A recipe stored earlier with no kind was stored as a container recipe. Both are refused at launch until the recipe is changed in the app or registered again; proxd converts nothing.
  4. Four `.proto` comments say so. No field, number or value changes.
- **Why:** The operator approved it as asked and gave no further reason. The question's reason: a request for a container ran the VM and was shown as a container.
- **Supersedes:** none
