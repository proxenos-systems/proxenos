# Agent workflow on the operator's seats

Conventions for agent sessions that commit, merge or compact on the
maintainer's own seats. They moved out of `CLAUDE.md` (which loads into every
session and is read by every contributor) because they bind only those
sessions; `CLAUDE.md`'s Workflow conventions point here.

- **The maintainer's approval on the pull request is the go to merge that diff.**
  Enqueue only an approved head; a push that changes the diff cancels the
  approval.
- **After an ejection, another enqueue is allowed** if the PR is still approved
  at that head, the error of the failed run was read, and its cause is a flaky
  test or is plain and lies outside the PR; a flaky test is recorded in the
  tracker, one item for each test, for the maintainer to acknowledge. With any
  other cause it needs a new go from the maintainer. An entry that was taken out
  of the queue because of a runner outage may go back too, if the PR is still
  approved at that head and the outage was confirmed.
- **`main` merges through the merge queue** (ruleset 24759463): enqueue a
  green head with `tools/fleet/enqueue.sh <pr> --head <sha>` (`gh pr merge`
  cannot); a queued branch cannot be pushed; rollback = dequeue all + ruleset
  `disabled` (the maintainer's step: it needs admin; followups §"Merge queue on
  `main`").
- **A fork's workflow run is never approved while a self-hosted runner label
  exists**: that sentence in the follow-ups' self-hosted CI fleet item is PRD
  REL-3's written never-approve rule; a wanted outside change is re-pushed as
  an internal branch after review.
- **Draft commit messages on a local model by default**: the `local-draft`
  skill (the user's `/draft-commit`); a kept local draft adds a
  `Draft-Provenance:` trailer; `Co-Authored-By` stays for the code
  (`tools/offload/README.md`).
- When compacting, preserve: the active kickoff path, the commit table state,
  modified files, and the gate commands. `/flushcompact` queues `/flush-state`,
  then `/compact`; the PreCompact hook (`.claude/hooks/compact-handoff.py`)
  carries this list, plus every open question. A log of the user's words that
  the block or the kickoff names takes the place of the list of their messages,
  so name one only if it is kept up to date.
