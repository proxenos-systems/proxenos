# owed/release-readiness/t9/29 — a `Re-verified:` splice trailer's run has no durable verdict
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester: evidence integrity only. A reviewer who wants
> to re-check a re-verified pin's splice finds the run id but no kept verdict
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — the cited-run-verdicts builder (owed t9/04's fix), on the arbiter's ruling rr-cited-run-verdicts-1 Q2 the same day: trailers are out of that PR's scope

## The gap

owed t9/04's fix makes a record carry the verdict of each run its close texts cite
(`<scope>/transcripts/<record>/evidence/verdicts.jsonl`, checked by `evidence.mjs validate`). A
`Re-verified: <record> <pin> — splice <run id> at <sha>` trailer (`evidence.mjs touched`) also cites
a panoptest run id, but it lives in a commit message, not a record's close texts, so nothing keeps
its verdict. The run is lost the same two ways (a removed worktree, `[retention] runs = 100`).

Measured at `761fb227` (main, 2026-11-03): 63 `Re-verified: … splice` lines citing 33 distinct ids,
across 25 records (T13h 15, T8.3 6, T7d 5, M8.3 4, T13i 4, the rest 1–3 each):

`20261014-045415Z-32207-000000` `20261014-045437Z-33888-000000` `20261016-052504Z-37598-000000`
`20261016-053024Z-26259-000000` `20261016-053124Z-46346-000000` `20261016-053126Z-46779-000000`
`20261030-063508Z-3458127-000000` `20261030-182704Z-86757-000000` `20261030-182709Z-87137-000000`
`20261030-182715Z-87569-000000` `20261030-183750Z-50474-000000` `20261030-183753Z-50807-000000`
`20261030-183757Z-51105-000000` `20261030-191456Z-69349-000000` `20261030-191521Z-70457-000000`
`20261030-193313Z-8952-000000` `20261030-231906Z-51273-000000` `20261031-004837Z-42454-000000`
`20261031-005042Z-49702-000000` `20261031-013216Z-5667-000000` `20261031-013245Z-9256-000000`
`20261031-024258Z-90731-000000` `20261031-024316Z-92281-000000` `20261031-024326Z-94495-000000`
`20261031-024353Z-97014-000000` `20261031-024446Z-1703-000000` `20261031-065816Z-72792-000000`
`20261031-070136Z-9955-000000` `20261031-070154Z-10892-000000` `20261101-081628Z-44649-000000`
`20261102-035453Z-94912-000000` `20261102-064543Z-71731-000000` `20261102-064611Z-72456-000000`

## Bounds

- Evidence integrity only; no runtime effect. The trailer still names the run, the head and the
  splice; what is lost is the verdict object a reviewer could re-check.
- Most re-verified records predate the verdicts file and are closed (dated notes only), which is
  what makes the home a design question rather than an append.

## Candidate fixes (unverified)

- **The re-verified record's own verdicts file.** The commit that carries the trailer appends the
  run's line to `<scope>/transcripts/<record>/evidence/verdicts.jsonl`, and `touched` refuses an
  accepted splice trailer whose id has no line there. Cost: it writes into a closed record's
  evidence directory, and `validate`'s check ("holds an id the close texts do not cite") would need
  a second, trailer-sourced id set.
- **A per-change home.** One verdicts file per re-verifying change (for example
  `<scope>/reverified/<sha or PR>.jsonl`), and `touched` refuses an accepted splice trailer whose id
  is in no committed file of that kind. Leaves closed records untouched; adds a directory and a
  naming rule.

## Trigger

A reviewer or an auditor needs to re-check a re-verified pin's splice.
