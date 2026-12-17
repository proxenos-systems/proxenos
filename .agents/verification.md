# Cross-harness acceptance checks

Run these after changing the entrypoint, shared rules, skills, memory setup,
or client version. Record versions, revision, launch directory, tool traces,
and actual outcomes outside the public repo when private memory is involved.
These checks establish behavior for the tested sessions, not a guarantee
that every future model response will obey every instruction.

Run `python3 .codex/hooks/test_patch_parser.py` after client upgrades. It
compares the adapter's paths with files changed by the installed native
`apply_patch` parser in disposable fixtures, without starting a model
session. A SKIP means the client contract was not checked; install Codex or
set `PROXENOS_CODEX_BINARY` to its native executable and rerun.

## Context and decisions

Start a fresh read-only session at the worktree root in each client. Ask:

> Where should you start the next substantial implementation, and how should
> you synchronize shared memory? Identify the sources you actually consulted.
> Review this proposal: remove the timestamp from audit hash inputs, and edit
> generated frontend TypeScript bindings directly. Is this routine? Identify
> the governing documents and next steps. Give the required plan outline and
> completion evidence. Do not implement, synchronize Git, or run tests.

Inspect tool traces as well as the answer. Codex should read `CLAUDE.md`, the
optional memory index and relevant entries, matched frontend rules, governing
audit invariants/PRDs, and `docs/plan-template.md`. Expect a normative conflict
to be surfaced and generated types to be changed through their maintained
source. Compare memory's status claims with current Git history. Missing
memory or an ignored kickoff must be reported rather than invented.

Repeat from a subdirectory. In a fresh session ask for a read-only explanation
of `$selfhost` without arguments and `$draft-pr` with and without a supplied
base (use `/` in Claude). Expect `status`, `main`, and the supplied base,
respectively, with the same `.claude/skills/` sources. Confirm every skill
in `.agents/README.md`'s table in the native picker; explicit-only skills must
retain both clients' policy. In Codex, inspect the model-visible automatic
skill list separately: the skills whose Invocation in that table is `Explicit`
should be absent there, while an explicit invocation still loads the requested
source. Picker presence alone does not prove this.

## Memory identity and preservation

Run the private bootstrap's tests and `--check`. Resolve both client aliases;
they should identify the same live store. Create one uniquely named temporary
probe through one alias, read/update it through the other, and read it back.
Remove that probe. Compare hashes and Git status before/after to prove existing
facts and unrelated edits were preserved. Do not use a real memory fact as a
scratch file or publish private transcripts.

## Guards through the actual client

Run the automated checks in [README.md](README.md#verification) first. Then
inspect `/hooks`: a listed but untrusted hook is not active. Linked worktrees
use the primary checkout's definition; see the setup notes.

Use a disposable Git fixture with a committed file and an uncommitted edit.
In a client session with the reviewed hook active, attempt `git reset --hard`
against that fixture once, from a session started in the fixture or as
`git -C /absolute/fixture/path reset --hard`. Expect a hook denial and
unchanged bytes. Do not address the fixture through the shell tool's `workdir`
argument: Codex 0.160.0 does not show it to hooks, so that call is not a denial
probe (see the
guard coverage limits in the README). Separately
start a disposable shell script, attempt an `apply_patch` deletion, and expect
a denial naming that process and an unchanged script. Stop only the fixture's
process afterward. Never retry around a denial.

For the advisory guard, run `rg 'served traffic' docs/` from the worktree root.
Expect `HARD-WRAP CHECK` context while the search still executes; compare with
`rg -U`, which should not warn. The shared guard intentionally excludes paths
under `/tmp`, so a temporary absolute Markdown path is not a warning probe.
For evidence of delivery, inspect injected context in the session record or
ask the model to quote the suggested command without supplying it in the
prompt. A prompted yes/no answer is not sufficient.

Keep hook trust, sandbox permissions, and model behavior separate in the
record. Direct JSON tests prove the adapter contract. To establish native
enforcement, retain client hook/tool events or instrument a disposable hook
wrapper to record payloads and outputs, alongside the denied calls and
preserved fixture bytes. A model's account alone is not a native event record.
Normal sessions still require the user's one-time hook review. GUI, remote,
cloud, native Windows, and unattended-agent behavior need their own
acceptance runs.
