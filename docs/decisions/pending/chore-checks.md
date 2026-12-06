| Id | Date | Decision |
|---|---|---|
| rr-checks-delta3-declines-1 | 2026-12-05 | Operator: five findings of the last delta review are kept as they are: the trial's clone and safe.directory, the Windows spellings of the throwaway path (a written residual), the base lookup's message, the duplicated git wrappers, and rule 7's skip line on an empty message. [§](#rr-checks-delta3-declines-1--five-findings-of-the-last-delta-review-kept) |
| rr-checks-delta3-triage-1 | 2026-12-05 | Arbiter: four findings of the last delta review are fixed in one commit, with no further review: the trial reads no system attributes file and inherits no GIT_* variable, its clone and init take no template, public mode masks the repository's own paths, and a copy's left-out lines are not removed text. [§](#rr-checks-delta3-triage-1--four-findings-of-the-last-delta-review-fixed) |
| rr-checks-trial-fetch-1 | 2026-12-05 | Arbiter: the throwaway merge's base fetch keeps the committer's git config, for credentials and transport; a url.insteadOf there can rewrite which main is fetched. [§](#rr-checks-trial-fetch-1--the-base-fetch-keeps-the-committers-git-config) |
| rr-checks-trial-isolation-1 | 2026-12-05 | Operator: the checks command's throwaway merge reads no global or system git config, no config passed through the environment and no attributes file outside the tree, its patch made with fixed context; the base fetch is excepted by rr-checks-trial-fetch-1; and the commit that does this is pushed with no further local check, the last delta review reading it. [§](#rr-checks-trial-isolation-1--the-throwaway-merge-reads-no-committer-git-config) |
| rr-checks-delta3-pick-1 | 2026-12-05 | Operator: one more pull-request review follows the third review's fixes, a delta review at medium effort over those fixes' commits, and it is the last. [§](#rr-checks-delta3-pick-1--one-last-review-over-the-third-reviews-fixes) |
| rr-checks-delta2-picks-1 | 2026-12-05 | Operator: after the third review of the checks command, the address check keeps its own reading of a quoted path, the pre-push hook keeps blocking a push when its address check cannot run, the trailer check's reading of a splice's sha stays without a guard of its own, and the pull request's reviews end with this one. [§](#rr-checks-delta2-picks-1--three-points-of-the-third-review-kept-and-the-reviews-end) |
| rr-checks-delta1-picks-1 | 2026-12-05 | Operator: after the second review of the commit hook, a python3 that is on the path but cannot run counts as no python3, so the hook's two checks that need it are each skipped with a line and a crash of the checker still refuses; and the hook's run keeps merging the clone's own copy of `main` from `origin`, never a stacked branch's base or another remote. [§](#rr-checks-delta1-picks-1--the-commit-hook-after-its-second-review) |
| rr-checks-review1-picks-1 | 2026-12-05 | Operator: after the commit hook's first review, a home or scratch path stays a real hit in every folder; a secret's form is one of three key prefixes followed by 20 or more key characters; the hook's run makes no network call and merges the local base; any crash refuses the commit; and `evidence.mjs` exports the trailer reading that `touched` calls, which the checks command uses. [§](#rr-checks-review1-picks-1--the-commit-hook-after-its-first-review) |
| rr-checks-slice1-plan-clear-1 | 2026-12-04 | Arbiter: the checks command's slice 1 is built on its plan; the tracked change-text check is ported from the form that takes a two- or three-digit owed id; and `evidence.mjs` gains the `export` keyword on four constants, `TEST_ATTR`, `FN_LINE`, `TRAILER` and `HOW`, and no other change, its self-test passing unchanged. [§](#rr-checks-slice1-plan-clear-1--the-checks-command-is-built-and-evidencemjs-exports-four-patterns) |
| rr-checks-secret-hit-2 | 2026-12-04 | Operator: a match of the disclosure scan's secret class is a real hit that the commit hook refuses, the fifth kind beside a home or scratch path, a uuid, a refused address and a desk id. [§](#rr-checks-secret-hit-2--a-secrets-form-is-a-real-hit-at-a-commit) |
| rr-checks-uuid-hit-2 | 2026-12-04 | Operator: a uuid outside the ruled nextest line is a real hit in a message or text, and in an added line, path name or binary whose path is outside `crates/`, `spikes/` and `app/`; under those three it is an advisory stop at a commit, and the final-head range still prints it as a stop. [§](#rr-checks-uuid-hit-2--where-a-uuid-is-a-real-hit-at-a-commit) |

### rr-checks-delta3-declines-1 — five findings of the last delta review kept

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** The last delta review raised nine findings. Five do not change what the checks judge, or name a case no run meets today: the trial's clone can no longer see a committer's safe.directory; on Windows git can spell the throwaway path in a form the mask does not match; a failed lookup of the base's tip is reported as a conflict; the trial's git calls are spelled through more than one wrapper; and rule 7 still prints its skip line on an empty message. Are they fixed?
- **Decision:** No. Each is kept as it is. The Windows spellings get a written residual line beside the non-UTF-8 TMPDIR one.
- **Why:** git does not check the owner of a shared clone's source, and the checks already need the committer's trust to read the repository. No workflow runs the checks on Windows. The base's ref is written by the fetch just before the lookup, and a failure still reads FAIL. After the fixes every isolated call goes through one place. The skip line changes no verdict.
- **Supersedes:** none

### rr-checks-delta3-triage-1 — four findings of the last delta review fixed

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The last delta review found that the trial's merge still took inputs from outside the tree (the system attributes file, GIT_ATTR_SOURCE, a hook template), that public mode left the repository's own path unmasked in a failed clone's line, and that a copy's left-out lines were read as removed text. Which are fixed?
- **Decision:** All four, in one commit and with no further review. The trial sets GIT_ATTR_NOSYSTEM, inherits no GIT_* variable of the committer's, and passes an empty --template= to every clone and init. Public mode masks the repository's work tree and common git directory, as given and as resolved. A copy's left-out lines are not recorded as removed. Each fix has a row that its splice alone turns red.
- **Why:** Three are wrong verdicts or a local path in a public report, of classes earlier rulings closed: rr-checks-trial-isolation-1 for the merge's inputs, and the masking of review 3's first finding. The fourth reported text as removed that the tree still holds.
- **Supersedes:** none

### rr-checks-trial-fetch-1 — the base fetch keeps the committer's git config

- **Date:** 2026-12-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** rr-checks-trial-isolation-1 has every git call of the throwaway merge read no committer config. On this repository, which is private and fetched over https, the base fetch then fails: the credential helper sits in the system git config, and a fetch with no global or system config cannot authenticate. Is the fetch isolated too?
- **Decision:** No. The base fetch keeps the committer's git config, for credentials and transport; every other git call of the throwaway merge stays isolated.
- **Why:** A private remote's credential helper may sit in the system config, and without it every hand run's fetch fails. The fetch only brings content-addressed objects to the merge's own ref; no merge, apply or attributes run in it. Its residual: a user or system `url.insteadOf` can rewrite the remote, so the merge would fetch a different `main`, as the committer's own fetch would.
- **Supersedes:** none

### rr-checks-trial-isolation-1 — the throwaway merge reads no committer git config

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** Three local checks in a row found a setting in the committer's own git config that changed what the throwaway merge judged: `apply.ignoreWhitespace` and `diff.context=0` let a patch apply over a base that had drifted, and a global attributes file with `merge=union` turned a conflicting merge into a clean one. Each fix closed one setting. Should the merge instead read no committer config at all, and does another local check follow?
- **Decision:** Every git call the throwaway merge makes reads no global or system config, no config passed through the environment, and no attributes file outside the tree (`core.attributesFile` points nowhere, so the default per-user attributes file is not read either). It sees only its own clone's config, the tree's `.gitattributes`, and the values the command passes. The staged patch is made with an explicit three lines of context. The base fetch is excepted, by rr-checks-trial-fetch-1. The commit that does this is pushed with no further local check, and the last delta review reads it.
- **Why:** The merge then judges what CI judges, since CI has no committer config, and the class is closed rather than one setting at a time.
- **Supersedes:** none

### rr-checks-delta3-pick-1 — one last review over the third review's fixes

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-checks-delta2-picks-1 ended the pull request's reviews with the third. That left the third review's fixes, which change the commit hook and the trial's merge, with only one local check before the final proofs, while each review so far had found new faults in the fixes for the review before it. Does a further pull-request review read the third review's fixes?
- **Decision:** Yes, one: a delta review at medium effort over the commits that fix the third review, and it is the last.
- **Why:** Each review so far found new faults in the previous review's fixes, and these fixes change the commit hook and the trial's merge, so one local check alone was too little for them. The local check on them, which returned after this pick, did find two more.
- **Supersedes:** rr-checks-delta2-picks-1 (in part: its end of the reviews with the third)

### rr-checks-delta2-picks-1 — three points of the third review kept, and the reviews end

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** partly superseded by rr-checks-delta3-pick-1
- **Question:** The third review of the checks command raised three points that would change code this pull request does not need to change. (1) `scripts/gitpath.py` is now the one reading of a quoted git path for the change-text check and the disclosure scan, but `scripts/check-private-addresses.py` keeps its own. That script is not changed here, and the two readings differ only on names git does not write, an escape of 8 or 9 or an octal value over 255. (2) The trailer check now reads a splice's sha with no guard of its own, since `readTrailer` refuses a trailer without one first; if `evidence.mjs` were ever loosened, the check would crash rather than print a stop. A crash refuses the commit, and the review before asked for the guard to go. (3) The pre-push hook, also not changed here, still asks only whether a python3 is on the path, so, read from the hook's code and not run on such a seat, a seat whose python3 cannot run is blocked at a push, where the commit hook now skips. Which way does each go, and does a fourth review follow?
- **Decision:** All three stay as they are, with no code change. The pull request's reviews end with this one: no further pull-request review follows its fixes.
- **Why:** (1) The address check is outside this pull request, and its reading differs from the shared one only on input git never produces. (2) A crash there is already a refused commit, never a pass, and one reading of a trailer stays in `evidence.mjs`. (3) A push publishes, so a push stays blocked when its address check cannot run.
- **Supersedes:** none

### rr-checks-delta1-picks-1 — the commit hook after its second review

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** The second review of the checks command raised two points on the commit hook. (1) The hook asks only whether a python3 is on the path. On a Windows seat, that finds the stub Windows puts there when Python is not installed, which exits with an error. Read from the hook's code, not run on such a seat: its private-address check of the message already refuses every commit there, and since rr-checks-review1-picks-1 made a crash refuse the commit, the checks command's run does too. (2) The hook's run merges the clone's own `origin/main`. For a branch stacked on another branch, that is the wrong base. In a fork clone, `origin` is the fork, but the fetching runs already read `origin` too. Which way does each go?
- **Decision:** (1) The hook tests that python3 runs, not only that it is on the path. A python3 that cannot run counts as none: the message's private-address check and the checks command's run are skipped, each with a line saying so. A crash of the checker itself still refuses the commit. (2) No change. The hook's run merges the clone's own `origin/main` by design.
- **Why:** (1) A python3 that cannot run is a missing tool, not a failed check, and it must not lock a seat out of every commit. (2) Pull requests here are not stacked and target `main`, and the hook makes no network call to learn another base.
- **Supersedes:** none

### rr-checks-review1-picks-1 — the commit hook after its first review

- **Date:** 2026-12-05
- **Decided by:** operator
- **Status:** in force
- **Question:** The first review of the checks command raised five points on the commit hook, measured over the 831 non-merge commits on `main` since 2026-11-01. (1) A home or scratch path is a real hit in every folder: 33 of those commits hold one, none under `crates/`, `app/` or `spikes/`, 21 of them in a message, and 38 files under those three folders hold such a path today. (2) The secret class matched a bare key prefix with no key after it: `sk-ant-` is in 40 tracked files, `github_pat_` in 5 and `xoxb-` or `xoxp-` in 1, and 1 of the 831 commits added a match, a regex line. (3) The hook asked GitHub for the pull request's base and fetched it on every commit: about 2.7 s online, 23 s on a change the tracker lint reads, 1.6 s with the connection refused, and 107 s on a stalled network, after which the commit passed. (4) A crash of the disclosure scanner refused the commit, while a crash of the command itself passed it. (5) The command held its own copy of how `touched` reads a `Re-verified:` trailer. Which way does each go? This entry reads with rr-checks-secret-hit-2, which still makes a match of the secret class a real hit.
- **Decision:** (1) A home or scratch path stays a real hit in every folder. (2) A secret's form for `sk-ant-`, `github_pat_` and `xoxb-` or `xoxp-` is the prefix followed by 20 or more key characters; the class's other patterns are unchanged. (3) The commit hook's run makes no network call: no request to GitHub and no fetch; it merges the clone's own copy of the base, and with none it judges the head with the staged patch. A hand run of the staged stage, the range stage and CI still fetch the base. (4) A crash of the scanner and a crash of the command both refuse the commit, and each says nothing was scanned. (5) `tools/evidence/evidence.mjs` exports one function that reads a trailer, `touched` itself calls it, and the checks command uses it in place of its copy.
- **Why:** (1) No measured commit added one under those three folders, so the rule held nothing up there. (2) A bare prefix is how docs and patterns name a key, and a real key is far longer. (3) A commit must not wait on the network; a pushed range is still judged on a fresh base. (4) A path in pushed history cannot be taken back, while a refused commit can simply be made again. (5) One reading of a trailer, so the command cannot pass one `touched` refuses.
- **Supersedes:** rr-checks-slice1-plan-clear-1 (in part: its "nothing else on those lines or in the file" for `evidence.mjs`)

### rr-checks-secret-hit-2 — a secret's form is a real hit at a commit

- **Date:** 2026-12-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The slice 1 plan has the commit hook refuse four kinds of scan line (a home or scratch path, a session id, a refused address, a desk id) and makes every other line advisory, a secret's form included. Nothing else scans for secrets on push: no scanner in the pre-push hook, the workflows or `scripts/`. Should a secret's form block a commit?
- **Decision:** Yes. The secret class takes the rule `secret`, a stop marked as a real hit, so the commit hook refuses a commit with a match; the way out for a line that is not a secret is an answered-stop line a maintainer rules. This changes what the plan says the hook refuses, from four kinds to five.
- **Why:** A secret that reaches a commit on a branch that skips the final-head scan could otherwise be pushed. On `main`, one commit since 2026-11-01 adds a match.
- **Supersedes:** none

### rr-checks-uuid-hit-2 — where a uuid is a real hit at a commit

- **Date:** 2026-12-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan makes a session id a real hit; the scan can only match it as a uuid outside the ruled nextest line. Of the 800 non-merge commits on `main` since 2026-11-01, 35 add such a uuid, 29 of them in test fixtures under `crates/` and `spikes/`, and none in a message. Refusing every one would hold about one commit in 23. Where is a uuid a real hit?
- **Decision:** In a message or a text to be posted, always. In an added line, a path name or a binary, by its path: a real hit outside `crates/`, `spikes/` and `app/`, an advisory stop under them. The final-head range prints every such uuid as a stop either way.
- **Why:** A session id leaks through pasted text and copied transcripts, not through Rust test fixtures.
- **Supersedes:** none

### rr-checks-slice1-plan-clear-1 — the checks command is built, and evidence.mjs exports four patterns

- **Date:** 2026-12-04
- **Decided by:** arbiter
- **Status:** partly superseded by rr-checks-review1-picks-1
- **Question:** The checks command judges a `Re-verified:` trailer by the grammar `evidence.mjs touched` uses, and lists a test fn the range adds by the patterns `evidence.mjs` reads a test fn with. Those four patterns were private constants, and a standing hold allows no edit of that file without a ruling. The change-text check also had two local forms, one of which read a three-digit owed id as a path. How is the command built?
- **Decision:** It is built on its plan. The change-text check is ported from the form that takes a two- or three-digit owed id. `tools/evidence/evidence.mjs` gains the `export` keyword on `TEST_ATTR`, `FN_LINE`, `TRAILER` and `HOW`, and nothing else on those lines or in the file; its self-test passes unchanged. The command reads the patterns from the merge's own `evidence.mjs`, so it judges a trailer as `touched` will.
- **Why:** One source for the grammar, so the command cannot pass a trailer `touched` refuses.
- **Supersedes:** none
