| Id | Date | Decision |
|---|---|---|
| rr-operator-3406 | 2026-12-28 | Operator: a release stops when its list of MPL-2.0 crates is empty; a run that builds only proxd bundles still accepts an empty list. [§](#rr-operator-3406--a-release-without-a-crate-list) |

### rr-operator-3406 — a release without a crate list

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Since rr-licence-list-empty-2 the packing of the sources we publish accepts an empty list of MPL-2.0
  crates. A release packs with the same step. May its list be empty too?
- **Decision:** No. `release.yml` stops right after it makes the list, when the list is empty. The runs that build only
  proxd bundles keep accepting an empty one.
- **Why:** On record: a release's list also covers the desktop app, which links such crates, so an empty list means that
  it was not made.
- **Supersedes:** none
