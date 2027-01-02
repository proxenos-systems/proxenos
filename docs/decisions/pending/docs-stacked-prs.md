| Id | Date | Decision |
|---|---|---|
| rr-operator-3900 | 2027-01-02 | Operator: stacked pull requests are allowed for a real dependency, with the number of layers set in the plan; in a stack headed for `main`, the maintainer approves a layer once it points at `main` and its CI has passed on that base (take `main` into it and push); an upper layer is never merged while its base is another branch. [§](#rr-operator-3900--when-pull-requests-may-be-stacked) |

### rr-operator-3900 — when pull requests may be stacked

- **Date:** 2027-01-02
- **Decided by:** operator
- **Status:** in force
- **Question:** When may pull requests be stacked?
- **Decision:** Stacked pull requests are allowed for a real dependency only, with the number of layers set in the plan. In a stack headed for `main`, the maintainer approves a layer once it points at `main` and its CI has passed on that base (take `main` into it and push); an upper layer is never merged while its base is another branch.
- **Why:** A trial on another repository of the project showed that the approval rule covers `main` alone, and that GitHub cancels an approval when it points the next layer at `main`.
- **Supersedes:** none
