| Id | Date | Decision |
|---|---|---|
| rr-headless-fixer-build-plan-1 | 2026-12-06 | Arbiter: the headless-fixer guard's build plan, ruled: the guard is routed for Codex too; it finds a claude call by command position, plus npx, bunx, pnpm dlx and yarn dlx reaching the claude-code package; the fixer's git form refuses any %G format placeholder and takes a third pin for log and show. [§](#rr-headless-fixer-build-plan-1--the-headless-fixer-guards-reach-and-the-fixers-git-form) |
| rr-hf-r1-triage-1 | 2026-12-06 | Arbiter, relaying the operator's pick: after the local round found many ways past the command-position rule, the headless-fixer guard treats any unquoted word claude, claude.exe or the package name as a claude call; heredoc stripping drops only terminated bodies; the fixer's git log and show need --oneline or a format holding a %. [§](#rr-hf-r1-triage-1--the-guard-finds-a-claude-call-by-the-unquoted-word) |
| rr-hf-r2-triage-1 | 2026-12-06 | Arbiter: after the second local round, heredoc stripping and the word scan model ANSI-C quotes, open no heredoc inside a parameter expansion and take # as a comment only where bash does; quoted text is scanned when eval, a shell's -c or env -S runs it; the fixer's command runs only from the project root, and is refused where CLAUDE_PROJECT_DIR is unset. [§](#rr-hf-r2-triage-1--the-second-rounds-triage-of-the-headless-fixer-guard) |
| rr-hf-design-c-1 | 2026-12-06 | Arbiter, relaying the operator's pick: the word scan stays as it is; the spellings it misses are named residuals, because the fixer's boundary is the read-only git form. [§](#rr-hf-design-c-1--the-word-scan-stays-and-its-misses-are-residuals) |
| rr-hf-r3-triage-1 | 2026-12-06 | Arbiter, relaying the operator's picks: the fixer's --format takes only a closed list of placeholders, with no modifier; the other spellings the third round found past the word scan are named residuals, and the comment rule is narrowed to what the code does. [§](#rr-hf-r3-triage-1--a-closed-format-list-and-the-third-rounds-residuals) |
| rr-hf-review1-triage-1 | 2026-12-06 | Arbiter, relaying the operator's words: after the PR's first review, the headless-fixer guard refuses claude only at a command's head, the word scan and the quoted-text scan removed; heredoc stripping opens an unquoted context at `$(` inside double quotes; three review fixes and two text fixes; no local round for the fix commit. [§](#rr-hf-review1-triage-1--the-plain-head-form-and-the-reviews-fixes) |
| rr-headless-fixer-v8-clear-1 | 2026-12-06 | Arbiter, with the operator's greenlight: builders run the local round's fixer themselves as one fixed headless command bound by a repo hook; once that hook is in force, the fixer needs no lock window. [§](#rr-headless-fixer-v8-clear-1--builders-run-the-fixer-as-one-fixed-command-with-no-lock-window) |

### rr-headless-fixer-build-plan-1 — the headless-fixer guard's reach and the fixer's git form

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** For the hook that binds the headless fixer: does it also guard Codex sessions, how does it find a claude call, and does the fixer's git form leave a path to the signature program?
- **Decision:** The hook is routed through the Codex adapter as well, since a Codex session is a session in this repo. It finds a claude call by the command's head after environment assignments and wrappers, as the git guard does, and also refuses npx, bunx, pnpm dlx and yarn dlx running the claude-code package. A shell string, eval, xargs, an alias and a script stay named residuals. In the fixer's form, `--format` takes no %G placeholder, and git log and git show require `--no-show-signature` beside the other two pins; git diff keeps its two.
- **Why:** A format placeholder or a repository setting could otherwise run the signature program from a command the form allowed, and a plainly typed package runner would otherwise start claude past the head rule.
- **Supersedes:** none

### rr-hf-r1-triage-1 — the guard finds a claude call by the unquoted word

- **Date:** 2026-12-06
- **Decided by:** arbiter, relaying the operator's pick of both designs
- **Status:** in force
- **Question:** The local round found more than twenty-five commands that start claude past the command-position rule, through wrapper options, unlisted wrappers, runners, other names, expansions and a heredoc-stripping slip, and two ways a configured format could reach the signature program. Does the guard keep listing shapes, or change how it finds a call; and how is the fixer's format bound?
- **Decision:** The guard changes how it finds a call: once heredoc bodies and quoted text are set aside, any remaining word claude or claude.exe, or the claude-code package name, counts as a claude call, allowed only as a whole allowed form, and the refusal tells the session to quote the word when it is only text. Heredoc stripping drops a body only when its end line is found and opens none inside quotes or arithmetic; the git guard shares that fix. The git guard's other older wrapper gaps become one owed item, not blocking. In the fixer's form, git log and git show need --oneline or a format holding a %, the format refuses the signature placeholders with any modifier, and a plugin path may not start with a dash.
- **Why:** A list of shapes stays open, and each review round would find the next one; the word rule closes the whole class at the cost of refusing an unquoted bare word used as text, which quoting fixes. A bare log or show, or a format named without a %, reads a format from the repository's configuration, which could run the signature program.
- **Supersedes:** rr-headless-fixer-build-plan-1, in part: how a claude call is found, and the format rule

### rr-hf-r2-triage-1 — the second round's triage of the headless-fixer guard

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The second local round found commands that start claude past the word scan, heredoc stripping that opened a heredoc where the shell has none, quoted text that a program runs as a command, and the fixer's command allowed from any directory. Which are fixed, and how?
- **Decision:** Heredoc stripping and the word scan treat `$'..'` as a quote that a backslashed quote does not close, open no heredoc inside `${..}`, and take `#` as a comment only where bash does (measured: not after the `)` of `$(..)`); the git guard shares the stripping. Quoted text is scanned when the program at command position runs it: eval, bash, sh or zsh with -c, and env with -S or --split-string. The fixer's command is allowed only from the project root; where CLAUDE_PROJECT_DIR is unset it is refused (the Codex adapter sets none), accepted as failing closed. How the word scan finds its edges went to the operator (rr-hf-design-c-1).
- **Why:** Each of these let a command the shell runs pass unread, or let the fixer start where its child might not load this checkout's settings.
- **Supersedes:** none

### rr-hf-design-c-1 — the word scan stays, and its misses are residuals

- **Date:** 2026-12-06
- **Decided by:** arbiter, relaying the operator's pick
- **Status:** in force
- **Question:** The word scan's edges are a list, and the second round found spellings past them: the word beside an expansion, in a brace expansion, or escaped behind a wrapper the head read does not skip. Patch the edges, or change the scan to a substring with named exceptions?
- **Decision:** Neither. The word scan stays as it is, and those spellings are named residuals in the hook's header; the round's findings about them are residuals, not blockers.
- **Why:** The fixer's boundary is the read-only git form, which is positive, uses a fixed character set and fails closed. The word scan guards other sessions against a mistake, and those sessions already hold full Bash, so a deliberate spelling is a residual whichever scan runs.
- **Supersedes:** rr-hf-r1-triage-1, in part: that the word scan closes the whole class

### rr-hf-r3-triage-1 — a closed format list, and the third round's residuals

- **Date:** 2026-12-06
- **Decided by:** arbiter, relaying the operator's picks
- **Status:** in force
- **Question:** The third local round, the last, found that `--format=%-%GG` passed the fixer's git form and ran the signature program, and seven more spellings that start claude past the word scan. Is the format rule patched or replaced, and are the spellings fixed?
- **Decision:** The fixer's `--format=` takes only a closed list of placeholders, the ones needed to read a range (%H %h %P %p %s %b %B %ad %cd %d %n %%); a modifier, a colour, `%(..)`, any `%G`, a name or email placeholder and anything else are refused. The seven spellings are named residuals: a `$'..'` or `$".."` head, a backslash-newline inside the word, a quote nested inside `"$(..)"` or `"${..}"`, a `#` after a case pattern's `)` or an arithmetic `))`, a `#` inside `${..}` or backticks, a shell's -c after an option's value, and the native install run by its path. The comment rule reads `#` as bash does except after a case pattern's `)` or an arithmetic `))`. There is no fourth round.
- **Why:** git reads a `%` after a modifier as a new placeholder, so a list of banned placeholders leaked; a closed list cannot. The word scan guards sessions that already hold full Bash against a mistake, so a further spelling is a residual, as rr-hf-design-c-1 decided.
- **Supersedes:** rr-hf-r2-triage-1, in part: that `#` is read as a comment only where bash reads one; and rr-headless-fixer-build-plan-1 and rr-hf-r1-triage-1, in part: the format rule

### rr-hf-review1-triage-1 — the plain head form, and the review's fixes

- **Date:** 2026-12-06
- **Decided by:** arbiter, relaying the operator's words
- **Status:** in force
- **Question:** The PR's first review found that the word scan refused the usual commit form (a heredoc inside `"$(..)"` whose message names the model) and that a quote in such a body put heredoc stripping out of step in both directions; also that the fixer's format check read the paths after `--`, that the git guard refused a reset behind `env -C` in the wrong directory, and three text gaps. What changes?
- **Decision:** The headless-fixer guard refuses a segment only when its command head, after the existing wrapper skip, is claude, claude.exe or a package runner reaching the claude-code package, unless the whole command is an allowed form. The word scan and the quoted-text scan are removed, and claude anywhere but the head is a named residual. In heredoc stripping, `$(` inside a double quote opens an unquoted context, so a heredoc body there drops as a unit. The fixer's `--oneline` or `--format=` counts only before `--`; the git guard checks the directory that `env -C` or `sudo -D` runs git in; the review-round skill runs the fixer in the background, and a timeout is a void round. Three findings are declined with reasons and one is moot. This fix commit takes no local round, by the operator's exception.
- **Why:** The word scan refused the word used as text in every session, the usual commit form among them. The fixer's boundary is the read-only git form, which this does not change. Refusal (i) only guards against a mistake in internal development tooling, so the operator preferred the plain form to chasing further spellings.
- **Supersedes:** rr-hf-r1-triage-1, in part: the unquoted-word scan; rr-hf-r2-triage-1, in part: the quoted-text scan; rr-hf-design-c-1: that the word scan stays

### rr-headless-fixer-v8-clear-1 — builders run the fixer as one fixed command, with no lock window

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's greenlight of the step
- **Status:** in force
- **Question:** May a builder run the local round's fixer itself, and does that run still need a lock window with every lane held?
- **Decision:** Yes. The builder runs the fixer as one fixed headless command, bound by a PreToolUse hook in the tracked settings: every session in the repo may start claude only in that form or two local forms, and while the fixer runs its shell is held to read-only git. Once the hook is in force on the branch a builder works from, the fixer needs no lock window and holds no lane, because it builds nothing and edits only its own worktree; the gate and `touched` after it still run in the lock. Until then a hand-typed round keeps its window.
- **Why:** Every round needed the operator to type the fixer and paused every lane; measured runs showed the bound fixer covers the range and edits only inside it.
- **Supersedes:** none
