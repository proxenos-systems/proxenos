| Id | Date | Decision |
|---|---|---|
| rr-headless-fixer-build-plan-1 | 2026-12-06 | Arbiter: the headless-fixer guard's build plan, ruled: the guard is routed for Codex too; it finds a claude call by command position, plus npx, bunx, pnpm dlx and yarn dlx reaching the claude-code package; the fixer's git form refuses any %G format placeholder and takes a third pin for log and show. [§](#rr-headless-fixer-build-plan-1--the-headless-fixer-guards-reach-and-the-fixers-git-form) |
| rr-headless-fixer-v8-clear-1 | 2026-12-06 | Arbiter, with the operator's greenlight: builders run the local round's fixer themselves as one fixed headless command bound by a repo hook; once that hook is in force, the fixer needs no lock window. [§](#rr-headless-fixer-v8-clear-1--builders-run-the-fixer-as-one-fixed-command-with-no-lock-window) |

### rr-headless-fixer-build-plan-1 — the headless-fixer guard's reach and the fixer's git form

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** For the hook that binds the headless fixer: does it also guard Codex sessions, how does it find a claude call, and does the fixer's git form leave a path to the signature program?
- **Decision:** The hook is routed through the Codex adapter as well, since a Codex session is a session in this repo. It finds a claude call by the command's head after environment assignments and wrappers, as the git guard does, and also refuses npx, bunx, pnpm dlx and yarn dlx running the claude-code package. A shell string, eval, xargs, an alias and a script stay named residuals. In the fixer's form, `--format` takes no %G placeholder, and git log and git show require `--no-show-signature` beside the other two pins; git diff keeps its two.
- **Why:** A format placeholder or a repository setting could otherwise run the signature program from a command the form allowed, and a plainly typed package runner would otherwise start claude past the head rule.
- **Supersedes:** none

### rr-headless-fixer-v8-clear-1 — builders run the fixer as one fixed command, with no lock window

- **Date:** 2026-12-06
- **Decided by:** arbiter, with the operator's greenlight of the step
- **Status:** in force
- **Question:** May a builder run the local round's fixer itself, and does that run still need a lock window with every lane held?
- **Decision:** Yes. The builder runs the fixer as one fixed headless command, bound by a PreToolUse hook in the tracked settings: every session in the repo may start claude only in that form or two local forms, and while the fixer runs its shell is held to read-only git. Once the hook is in force on the branch a builder works from, the fixer needs no lock window and holds no lane, because it builds nothing and edits only its own worktree; the gate and `touched` after it still run in the lock. Until then a hand-typed round keeps its window.
- **Why:** Every round needed the operator to type the fixer and paused every lane; measured runs showed the bound fixer covers the range and edits only inside it.
- **Supersedes:** none
