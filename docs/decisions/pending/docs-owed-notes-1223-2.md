| Id | Date | Decision |
|---|---|---|
| rr-recheck-gates-2 | 2026-12-23 | Operator: after a recheck of the older blockers in `docs/future/`, `future/0067` and `future/0141` are closed, eleven others lose their gate, move to after 1.0 or are watched, and `future/0102` keeps Gate RELEASE. [§](#rr-recheck-gates-2--the-older-blockers-after-a-recheck) |
| rr-slow-boot-1 | 2026-12-23 | Operator: the cause of the two slow Firecracker tests, t13/199 and t13/201, is found before 1.0. [§](#rr-slow-boot-1--the-cause-of-the-slow-firecracker-tests-is-due-before-10) |

### rr-slow-boot-1 — the cause of the slow Firecracker tests is due before 1.0

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** On the CI machines a Firecracker guest is sometimes too slow for a live test: its boot (t13/199), or the process-limit test's fork
  loop (t13/201). No cause is known, and neither item blocked anything. Is the cause found before 1.0?
- **Decision:** Yes, for both items. The gate of a fix is set when the cause is known.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-recheck-gates-2 — the older blockers after a recheck

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-recipe-kinds-list-1
- **Question:** The items in `docs/future/` that were made blocking in October or later were read again against the code. Which of them still block a beta or the release? Four parts were asked: close two that are done; take the gate off four; take Gate RELEASE off `future/0102` and the unbuilt part of `future/0268` as accepted risks; and say "after 1.0", or no gate, for seven that name only a track.
- **Decision:** Yes to the first, second and fourth part, no to the third.
  - Closed: `future/0141`, and `future/0067` with its limits stated (no older program version, no relay rollback).
  - Gates taken off: `future/0041` has none; `future/0130` and `future/0073` are after 1.0; `future/0157` is watched, in the terms of rr-t13-02-gate-1.
  - Tracks: `future/0062`, `future/0131`, `future/0142`, `future/0172`, `future/0173` and `future/0213` are after 1.0, and `future/0063` has no gate. Until its fix, the vendored crate of `future/0172` is checked by hand at each release.
  - `future/0102`, the coordinator's carriage of grant sets, keeps Gate RELEASE. `future/0268` was not decided on its own and keeps its gate too.
- **Why:** For `future/0102`: that a revocation spreads through the mesh is central to how revocation is meant to work, so it is not shipped as an accepted risk. For the parts accepted, the operator gave no further reason; the reasons shown with them were that the items are done, that their gate is already met by an accepted line, or that no gate had ever been named.
- **Supersedes:** none
