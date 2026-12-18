| Id | Date | Decision |
|---|---|---|
| rr-readme-refresh-1 | 2026-12-17 | Operator and arbiter: before the repository goes public, README.md is brought up to date to say what is supported and roughly what someone can run from a clone, touching other user-facing files only where the README would otherwise contradict them. [§](#rr-readme-refresh-1--the-readme-says-what-is-supported-and-how-to-run-it-from-a-clone) |

### rr-readme-refresh-1 — the README says what is supported and how to run it from a clone

- **Date:** 2026-12-17
- **Decided by:** operator (the ask and its scope); arbiter (the lane's shape)
- **Status:** in force
- **Question:** The README still described the project as of the mesh generation's close. Before the source release, what should a freshening of the user-facing docs cover?
- **Decision:** README.md states, per host platform, which sandbox tiers, backends, app, mesh and approval features ship and which are opt-in, off or not yet, and gives a rough path from a clone to one sandboxed harness on one backend, naming what a clone does not provide. Stale status, counts, names and links are corrected. Other user-facing files change only where the new README would contradict them; a larger rewrite of one is a separate item. No code, version or changelog change.
- **Why:** The README is the project's front page when the repository goes public; it must say truthfully what works and what a reader can set up.
- **Supersedes:** none
