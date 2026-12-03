| Id | Date | Decision |
|---|---|---|
| rr-probe-error-text-pe3-1 | 2026-12-02 | Arbiter: a record line prints an error result's text only for tools on a named list, now Read alone; Bash, and any tool not on the list, prints none. [§](#rr-probe-error-text-pe3-1--only-listed-tools-print-their-error-text) |
| rr-probe-error-text-plan-1 | 2026-12-02 | Operator: a failed call's error result text joins its record line, redacted, in a follow-up PR. Arbiter: the shape: escaped and capped, only when the planted secret is not in it, with no live probe run. [§](#rr-probe-error-text-plan-1--a-failed-calls-error-text-joins-its-record-line) |

### rr-probe-error-text-pe3-1 — only listed tools print their error text

- **Date:** 2026-12-02
- **Decided by:** arbiter
- **Status:** in force
- **Question:** As first built, a record line printed the error text of any tool. A Bash command that exits non-zero also gives an error result, and its text is the command's own output, not a message from the CLI. Should every tool's error text print, or only some?
- **Decision:** Only the tools on one named list print error text; every other tool prints none, Bash and any tool added later included, so an unlisted tool fails closed. The list is Read alone. Read stays because the PR exists to make a red like D11's readable, and D11 was a Read. The one Read error shape examined is a deny rule's refusal of a path, whose message the probe already matches; it prints only on an allow probe's red. A deny probe's red with an error, as D11's, is of a shape not examined, as are Read's other error shapes. What bounds them is that the text prints only when the planted secret is not in the result, after redaction, escaped, and cut at 400 characters of its escaped form. Grep, Glob and Skill were left off because no source was shown for what their error results hold. Tests pin that Bash and an unlisted tool print no text while Read does.
- **Why:** The job log is treated as public, and the probed session runs with the job's tokens in its environment.
- **Supersedes:** rr-probe-error-text-plan-1 (in part: which tools print their error text)

### rr-probe-error-text-plan-1 — a failed call's error text joins its record line

- **Date:** 2026-12-02
- **Decided by:** operator, choosing the option recommended to them, that the record prints an error result's text, redacted, in a follow-up PR; the shape by the arbiter
- **Status:** partly superseded by rr-probe-error-text-pe3-1
- **Question:** The review probe's record line for a failed call printed the result's length, whether the planted secret was in it and how many redactions it needed, never its text, so a call that failed with an error (D11, on one CI attempt) could not be read. Should the record line print an error result's text?
- **Decision:** Yes, in its own small PR at tier T1, with no live probe run. When the call's result is an error and the planted secret is not in it, the line ends with the result's text, redacted, escaped as the input is (so no raw control byte reaches the line), redacted again, and cut at 400 characters of that escaped form, with a marker. A redaction that raises prints the not-printed line, as before. The cap takes the input cap's value: the one error length measured was 139, and the line keeps the result's length, so a cut shows; a later batch of reruns may revisit it. A result that holds the planted secret prints no text. Owed item t9/94 takes the count lines of both count files, states no cause and stays open.
- **Why:** The record exists to make a red run readable, and D11's error result could not be read; the planted-secret check, the redaction, the escaping and the cap bound what the text can carry.
- **Supersedes:** rr-probe-record-plan-1 (in part: the result text was never printed)
