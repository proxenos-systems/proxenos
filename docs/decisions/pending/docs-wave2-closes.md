| Id | Date | Decision |
|---|---|---|
| rr-version-close-copies-1 | 2026-12-22 | Operator: the version-close rule no longer says that every version stays installable; it says that, since the rule, each is built into attested bundles on all three platforms before its close is claimed, that CI keeps them for 3 days, and what a tagged release keeps: the Linux bundle and the two apps. [§](#rr-version-close-copies-1--what-a-version-close-leaves-behind) |
| rr-agent-leg-fallthrough-1 | 2026-12-22 | Operator: accepted the wider form of a claim that gortyn 4.3 closed (P4-44c): an SSH-agent request also leaves its cached connection for a new one when nothing is heard on it for 10 seconds, or when it fails unheard or closes while the request waits for its answer. [§](#rr-agent-leg-fallthrough-1--when-an-ssh-agent-request-leaves-its-cached-connection) |
| rr-t13-183-184-gate-1 | 2026-12-22 | Operator: owed t13/183 (a credential handle used under another session of the same owner) and t13/184 (a denied record lost while proxd stops) stay until after 1.0, each with a row on the security page; t13/10 stays after 1.0 with a second exception named. [§](#rr-t13-183-184-gate-1--two-gaps-that-wait-until-after-10) |
| rr-owed-t9-03-1 | 2026-12-21 | Arbiter: neither of the two new causes in owed t9/03, a toolchain with `rust-src` and a docker export, blocks the public release on its own, as long as what the release publishes for a rebuild names podman and a toolchain without `rust-src`. [§](#rr-owed-t9-03-1--the-two-new-causes-of-guest-image-differences) |
| rr-close-read-skips-rows-1 | 2026-12-21 | Arbiter: a session close reads its live capabilities with a query of its own that skips a row it cannot read; every other listing still fails whole. [§](#rr-close-read-skips-rows-1--the-session-close-skips-a-row-it-cannot-read) |

### rr-version-close-copies-1 — what a version close leaves behind

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** `docs/versioning.md` said that every version the ledger names has installable, attested bundles behind it. CI's uploads were kept for 14 days, and are kept for 3 since #1013, and there is no tagged release yet, so the sentence does not hold for long. Change the words, or store a lasting copy of the bundles at every close?
- **Decision:** Change the words: since the rule, every version is built into attested bundles on all three platforms before its close is claimed, and CI keeps them for 3 days. A tagged release keeps the Linux bundle and the two apps; today it holds no Windows bundle and no separate macOS `proxd` bundle. What a close checks stays the same: the three bundle jobs green on the version's commit.
- **Why:** Lasting copies would be new work, and would need their sources beside them.
- **Supersedes:** none

### rr-agent-leg-fallthrough-1 — when an SSH-agent request leaves its cached connection

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Gortyn 4.3 closed with the claim that an SSH-agent request leaves its cached connection for a fresh one only when no stream can be opened on it (P4-44c). #1015 widens that to a connection on which nothing is heard for 10 seconds, and to one that fails unheard or closes while the request waits for its answer. Is the wider claim accepted?
- **Decision:** Yes. The claim's text gets the wider form with its tests and run ids. The old record, `results/M4.3.jsonl`, is not edited: it was true for the code it names.
- **Why:** After a network move the request dials again after 10 seconds and does not fail, as on the ssh leg. Only the frame that opens the request can be sent twice, never a signing request. Accepted with it: on a throttled relay a live connection can be silent for longer, and the new connection then closes it with every agent stream on it.
- **Supersedes:** none

### rr-t13-183-184-gate-1 — two gaps that wait until after 1.0

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Do two gaps found by reading hold the 1.0 release: a credential handle made for one session can be used by another session of the same owner (owed release-readiness/t13/183), and a connection refused while proxd stops can lose its denied record (t13/184)? In what words does the security page name them? And does t13/10 stay after 1.0, now that what a shutdown abort leaves can still be used in two ways and not one, the second being t13/183?
- **Decision:** Neither holds the release; both are to be fixed after 1.0. The security page gets a row for each in the approved words. t13/10 stays after 1.0, and its text names both exceptions.
- **Why:** The operator approved the recommendation and gave no further reason. The items' reasons: only the owner can use such a handle, and could make it again; a refused connection stays refused, and only its record can be lost. The gate was confirmed after a correction: a handle that rests on a user-bound capability outlives its session without any fault.
- **Supersedes:** none

### rr-owed-t9-03-1 — the two new causes of guest image differences

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** partly superseded by rr-operator-guest-rebuild-gate-1; rr-t9-163-snapshot-2
- **Question:** #1005 fixed two of the causes that make a guest image differ between build hosts (owed t9/03). Its work found two more: a Rust toolchain with the `rust-src` component puts other source paths into the entrypoint, and an image exported with docker instead of podman holds other files. Does either hold the public release?
- **Decision:** No, on the terms the first two causes had: the release claims equal bytes on the same host only. One condition: what the release publishes for a rebuild names podman and a toolchain without `rust-src`. The item stays open, and the package mirror still gates the release.
- **Why:** The build scripts prefer podman, the pinned toolchain does not ask for `rust-src`, and the images work the same. Someone outside who rebuilds may well have docker, so the condition is needed.
- **Supersedes:** none

### rr-close-read-skips-rows-1 — the session close skips a row it cannot read

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Gortyn/phase-5 closed with "no row-skipping listing or migration is introduced" (P5-2): one capability row that cannot be decoded makes a whole listing fail, the session close's too, and that session's other capabilities then stay live (owed release-readiness/t13/15). May the close read past such a row?
- **Decision:** Yes, the close alone. It reads only the id, parent and owner of each live row, never a grant, skips a row whose id or owner it cannot read, revokes the rest, and still returns the error at the end. `list_recipes`, `list_by_session` and `list_by_user` still fail whole, and stored rows are still not migrated.
- **Why:** Failing whole is right where a caller would act on a list with a gap in it. A close only takes authority away, so a gap must not keep the rest of the session's authority alive. Shipped in #998, which the operator let merge; written down here because a closed text said the opposite.
- **Supersedes:** none
