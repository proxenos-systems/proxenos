| Id | Date | Decision |
|---|---|---|
| rr-tf-delta2-triage-1 | 2026-12-06 | Arbiter: the PR's second delta review's findings are answered in one commit; an item filed from the form's date holds no raw HTML, so the owed form models no HTML block or comment; an unfetched `--base` commit reads JUDGE, not FAIL. [§](#rr-tf-delta2-triage-1--the-prs-second-delta-reviews-triage) |
| rr-tf-delta1-triage-1 | 2026-12-06 | Arbiter: the PR's first delta review's findings are fixed in one commit; the owed form starts HTML blocks as CommonMark does, refuses a lone tag under a nonblank line, and drops the blanket underline refusal inside HTML blocks. [§](#rr-tf-delta1-triage-1--the-prs-first-delta-reviews-triage) |
| rr-900-review1-triage-1 | 2026-12-06 | Operator and arbiter: the PR review's nine findings are fixed in one commit; a NOT FOUND owed or future id FAILS the change-text row only where the ids were read at a merge on a fetched base, and reads JUDGE with its reason with no merge or under --local-base. [§](#rr-900-review1-triage-1--the-pr-reviews-first-triage) |
| rr-tf-r3-triage-1 | 2026-12-06 | Arbiter: the third and last local review round's findings are fixed in one commit, each with a test; in an item filed from the form's date, a shape whose CommonMark reading turns on a list item, quote or HTML block is refused rather than modelled, and the header holds fields only; two git inputs are named as residuals. [§](#rr-tf-r3-triage-1--the-third-and-last-local-review-rounds-triage) |
| rr-text-forms-r2-triage-1 | 2026-12-06 | Arbiter: the second local review round's findings are fixed in one commit; a close line's counts are optional and follow the record; both history checks read only this tree's own repository; a quote-check fault in older code is filed as an owed item; and a third, last round runs. [§](#rr-text-forms-r2-triage-1--the-second-local-review-rounds-triage) |
| rr-text-forms-staged-merge-1 | 2026-12-06 | Arbiter: a commit message's owed and future ids are read at the trial merge with the staged patch applied, as a posted text's are, so the operator's no-false-FAIL pick holds in both stages. [§](#rr-text-forms-staged-merge-1--a-commit-messages-ids-are-read-at-the-merge-too) |
| rr-text-forms-r1-triage-1 | 2026-12-06 | Operator and arbiter: the quote check reads an owed or future id in a posted text at the trial merge, and an id whose file the branch or the patch deletes is found; the local review round's other findings are fixed in one commit and a fence fault in older code is filed as an owed item. [§](#rr-text-forms-r1-triage-1--the-first-local-review-rounds-triage) |
| rr-text-forms-record-field-1 | 2026-12-06 | Arbiter: an owed item's close line may name a record after its run, and the lint then finds the run in that record's verdicts; a pin names a crate or a file path, so that a tooling test can be named. [§](#rr-text-forms-record-field-1--a-close-line-may-name-its-record) |
| rr-text-forms-close-tree-1 | 2026-12-06 | Operator: a close line's names resolve in the tree of the last commit that changed its item, or in the working tree while the item is modified or untracked; never in today's tree. [§](#rr-text-forms-close-tree-1--a-close-line-resolves-at-its-items-commit) |
| rr-text-forms-picks-1 | 2026-12-02 | Operator: the text-forms tooling is built after the checks command's slice 1 merges; a class of NOT FOUND reference in the quote check becomes a FAIL only once a count over the stored reports finds no false hit in it; a commit body over 20 free lines is flagged, not refused; and the CLAUDE.md commit-body wording is the one approved by name. [§](#rr-text-forms-picks-1--four-picks-on-the-text-forms-tooling) |

### rr-text-forms-picks-1 — four picks on the text-forms tooling

- **Date:** 2026-12-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The text-forms plan turns the facts in owed items, close lines, ledger rows and commit bodies into fields that a command fills and a lint checks. Four choices were open: whether it waits for the checks command's slice 1, whether a NOT FOUND reference fails at once, whether a long commit body is refused, and which CLAUDE.md wording it lands.
- **Decision:** It is built after slice 1 merges. A class of NOT FOUND reference becomes a FAIL only after the fixed check is re-run over the stored reports and the class shows no false hit; a class with one stays JUDGE, and a quoted string always does. A body over 20 free lines is a flag, not a refusal; a hard limit waits for two weeks of numbers. The CLAUDE.md wording is the text approved by name, with new dependencies kept in its list; any other wording is a new approval.
- **Why:** A FAIL on a class that still has false hits would refuse correct texts. The body-length limit has no measured median for the free part yet.
- **Supersedes:** none

### rr-text-forms-record-field-1 — a close line may name its record

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan has the close line's lint check that the run id is in the item's registered record when it has one, but an owed item names no record. How does an item name its record, and how does a pin name a test that is not in a crate?
- **Decision:** The close line takes an optional `record <name>` after its run. When present, the name is registered in a results directory and the run is in that record's verdicts file. A pin names a crate, whose `.rs` files define the test, or a file path that holds the test's name.
- **Why:** It makes the plan's "when it has one" explicit and adds no stored field; a node test lives in a file, not a crate.
- **Supersedes:** none

### rr-text-forms-close-tree-1 — a close line resolves at its item's commit

- **Date:** 2026-12-06
- **Decided by:** operator
- **Status:** in force
- **Question:** The close line's lint first resolved its file, symbol and test names in today's tree, so a later rename would have forced an edit to a closed item. Where do the names resolve?
- **Decision:** In the tree of the last commit that changed the item file; while the item is modified or not yet committed, in the working tree. No new stored field. A shallow clone is a finding, as for the Filed date.
- **Why:** A close line is record text. The citation lint already leaves dated records out of its current-tree check, and the evidence records read a pinned revision.
- **Supersedes:** none

### rr-text-forms-r1-triage-1 — the first local review round's triage

- **Date:** 2026-12-06
- **Decided by:** operator (the merge read and the deleted-file rule), arbiter (the rest)
- **Status:** in force
- **Question:** The branch's first local review round found that a posted PR body or reply citing an owed or future id the branch deleted or renumbered, or one filed on main after the branch forked, would now fail the change-text row, which the class rule's no-false-hit condition forbids. It also found seven smaller faults in the new lint rules and the quote check. How is each settled?
- **Decision:** The quote check reads a posted text's owed and future ids at the trial merge with the base, as the post stage's other rows read it. In both stages, an id whose file the branch's commits or the staged patch delete is found. Both stages are tested, each with a control, and the script's meaning of found says so. The seven smaller faults are fixed in the round's one fix commit, the git inputs the close-line check does not pin are named as residuals in the tracker README, and the same fence fault in older tracker code is filed as an owed item, not fixed here.
- **Why:** A FAIL class must not refuse a correct text; reading at the merge matches what CI and the other rows judge.
- **Supersedes:** none

### rr-text-forms-staged-merge-1 — a commit message's ids are read at the merge too

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The first round's triage read a posted text's owed and future ids at the trial merge, but its wording left a commit message's ids read at the branch head with the staged patch, where an id filed on main after the fork would still fail. Does the staged stage read them at the merge too?
- **Decision:** Yes: the staged stage reads a message's owed and future ids at its trial merge with the patch applied, in the same fix commit, with a plant and a control.
- **Why:** The operator's pick promised no false FAIL, which only the merge read in both stages gives; this carries out the pick and does not widen it.
- **Supersedes:** none

### rr-text-forms-r2-triage-1 — the second local review round's triage

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The second round's fixer fixed five faults and left seven, and its separate pre-check found six more in the owed form, the close line and the history checks. Which are fixed, how does a close line name a run whose record holds no test counts, and does a third round run?
- **Decision:** The fixer's five fixes stand. Headings inside block quotes and list items, a comment closed on its first line, the test attribute on the fn's line, paths outside the repository, a tree read through another work tree's repository (in the close-line and the Filed checks), the README's line-ending sentence and an unisolated test clone are fixed in one commit. A close line's passed and failed counts are optional: with a record named, they match the record's when it holds counts and are absent when it holds none. A Rust-comment false pass and a partial clone are named as residuals; a track-blind owed lookup in older code is filed as an owed item. Three findings are declined as the design. A third round runs, and it is the last.
- **Why:** A written count the record does not hold would state a fact it lacks; the review rounds end only at a round with no correctness finding, or after three.
- **Supersedes:** none

### rr-tf-r3-triage-1 — the third and last local review round's triage

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The third round's fixer made one fix and left seven findings, and its pre-check found four more. Some are shapes where CommonMark's reading of a heading or fence depends on a list item, quote or HTML block around it. Which are fixed, and how are the container shapes closed in a round that has no review round after it?
- **Decision:** The fixer's fix stands. The test-search hang, prose or headings in an item's header, the status call's optional lock, symlinks read as files and path-qualified names are fixed in one commit, each with a test that fails without it. The system attributes file and the index's skip flags are named as residuals. The container shapes are refused outright in items filed from the form's date, one test per shape, rather than modelled: an indented heading line, a fence opened indented or inside a list item or quote, an underline inside a quote or list item, and a heading line inside an HTML block.
- **Why:** A strict refusal closes each false pass by construction without a parser rework that no later round would review, and the PR's review still reads it.
- **Supersedes:** none

### rr-900-review1-triage-1 — the PR review's first triage

- **Date:** 2026-12-06
- **Decided by:** operator (the change-text row's two cases) and arbiter
- **Status:** in force
- **Question:** The PR's first review made nine findings in the new lint rules and checks: two HTML shapes that hide or invent a section, a change-text FAIL read where the ids could not be read safely, a symbolic head read inside the trial, a path compared by spelling, a file set that differs between the two trees, a process per file in the pin search, a hand-copied list, and a copied git wrapper. Which are fixed?
- **Decision:** All nine are fixed in one commit, each changed rule with a test that fails without it. A NOT FOUND owed or future id FAILS the change-text row only where the ids were read at a merge on a fetched base; with no merge, or under --local-base, it reads JUDGE with its reason. The results directories move to one module that both readers import.
- **Why:** Each finding is a false pass, a false FAIL or a copy that can drift, and each fix is small; the operator's no-false-FAIL pick covers both cases of the change-text row.
- **Supersedes:** none

### rr-tf-delta1-triage-1 — the PR's first delta review's triage

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** partly superseded by rr-tf-delta2-triage-1
- **Question:** The delta review found that the owed form took any leading tag as an HTML block, so a fence or comment after an inline tag could hide a heading, while the underline refusal added in the first round gave false findings inside real HTML blocks. It also found a change-text FAIL keyed on the wrong condition, a post report judging two heads, a tree interface that ignored its argument, an identity check that inode-less file systems defeat, a test pinning source text, and an extra git call. Which are fixed, and how?
- **Decision:** All are fixed in one commit. HTML blocks start as CommonMark starts them (types 1 to 7); a tag alone on its line under a nonblank line is refused, because whether it opens a block turns on the line above; the first round's underline refusal is removed and its cases read as setext headings. A NOT FOUND checked id FAILS only when read at the merge's tree. The identity check compares canonical paths where inode numbers are zero, pinned with a stubbed stat.
- **Why:** Reading an opener as CommonMark does closes the whole class of hidden headings instead of one refusal per consequence, and removes false findings; a tested guard branch is better than a named residual.
- **Supersedes:** none

### rr-tf-delta2-triage-1 — the PR's second delta review's triage

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The second delta review found three more shapes the owed form's model of HTML blocks misread (a tag name that starts like a type 1 name, a lone closing type 1 tag, and the spec version GitHub's renderer follows), a README rule the code did not enforce, a refusal whose message was false after a heading, four copies of one name list, a file read twice, and an unfetched `--base` commit whose NOT FOUND ids still FAILED. It was the third round on the HTML-block class. Which are fixed, and how?
- **Decision:** All are answered in one commit. In an item filed from the form's date, a line outside a code fence that opens, after at most three spaces, with `<` and a letter, `/`, `!` or `?` is a finding: comments included, autolinks included (a markdown link serves), and not behind a quote or list marker. The model of HTML blocks and of comments, their messages and the README's HTML paragraph are removed. The working tree reads each file once per close line. A merge on a `--base` commit, which is not fetched, reads a NOT FOUND checked id as JUDGE with its reason. The operator picked no third delta review.
- **Why:** Every HTML block start opens that way in every spec version and in GitHub's renderer, so one refusal ends the class and the version question; no item filed from the date uses raw HTML.
- **Supersedes:** rr-tf-delta1-triage-1 (in part: its type 1 to 7 opener and its refusal of a lone tag under a nonblank line)
