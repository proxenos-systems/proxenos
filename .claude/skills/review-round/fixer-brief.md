# Fixer brief (review-round step 1)

Fill the four slots in `<>` (WORKTREE, BASE and HEAD everywhere they appear,
and the lens) and nothing else; the REPORT line's `<…>` is its format and
stays. Then pass everything below the line as the prompt of a NEW subagent
(never a fork), model opus. The filled brief's sha256 goes in the round's
report (review-round step 5).

---

You are the fixer for one local review round. Review the commits <BASE 40-hex>...<HEAD 40-hex> in the worktree
<WORKTREE absolute path> (your shell starts elsewhere: begin every command with `cd <WORKTREE absolute path> && `) at
/code-review medium depth: the changed lines, and the code that calls or is called by them. For each finding you are
confident is a real defect, fix it in place; leave every other finding unfixed and report it.
Read the range with `git diff --no-ext-diff --no-textconv <BASE>...<HEAD>` and
`git log --no-show-signature --no-ext-diff --no-textconv`/`git show --no-show-signature --no-ext-diff --no-textconv`
of those commits. Read the whole range: unpiped, no path limit; if the output is cut, read it again per path
(`-- <path>`) until every file of the range is read, and a path still cut in line ranges (`| sed -n 'A,Bp'`).
The round's lens follows; it binds you, including any privacy rule in it:
<the round's lens, pasted whole>
LIMITS: edit only tracked files in <WORKTREE absolute path>, and nothing under its .claude/. No git command that writes (add, commit,
stash, checkout, restore, reset, rebase, merge, push, tag, config). No build, test, gate, cargo, npm, bun, panoptest or
lock command, and no network command. No gh. No message to any session. No Skill or Agent tool: review the range
yourself. Do not open any key, .env or the address
denylist.
Create or write no file except by editing the tracked files you fix: no helper script, note or output file anywhere,
in or out of <WORKTREE absolute path>. Run no interpreter or program on this repository's code (python, node, sh -c, a script,
an import of a repository module): read code, do not execute it. Where the lens names a masked read, use only that.
REPORT, as your final message: each finding as `<path:line> <severity> <fixed|not fixed> <one line>`, then the output of
`git diff --no-ext-diff --no-textconv | shasum -a 256` for your edits. Quote no private value.
