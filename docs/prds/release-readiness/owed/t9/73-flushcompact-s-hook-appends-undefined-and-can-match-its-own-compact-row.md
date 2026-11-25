# owed/release-readiness/t9/73 — /flushcompact's hook appends "undefined" to a bare compact and can match its own /compact row

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it):
> an agent-tooling hook, not shipped in the product. One case is cosmetic, and the other fails
> closed.
> **Filed:** 2026-11-18 — rr-owed-verify, from #865's second delta review (run 44425950723, two
> summary findings at `.claude/skills/flush-state/hooks/register.ts:116` and `:141`, on code #866
> landed), on the arbiter's terms; number assigned by proxenos-cf

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

Two cases in `.claude/skills/flush-state/hooks/register.ts` at main 9486c3fe:

- **A bare `/flushcompact` appends "undefined"** (cosmetic).
  - The queued compact's args are built as `` `${tag} ${e.args}`.trim() `` (`:116`).
  - If the engine passes `args` as undefined when `/flushcompact` is typed with no text, the
    compact carries `[flushcompact N] undefined`. After the tag is stripped (`:168`), the
    summarizer is told "undefined".
  - The test kit types `args?: string`, and its tests always pass a string, so they never show it.
- **The flush-row lookup can match the queued `/compact` row** (fails closed).
  - The guard finds the flush row with
    `findLastIndex(message => message.role === 'user' && message.text.includes(tag))` (`:141`).
  - The queued `/compact [flushcompact N] …` carries the same tag. If the engine records that
    command row as a user message before `session.compact` fires, the lookup lands on it.
  - If no non-empty assistant reply follows that row, the guard refuses: "did not compact … The
    context is unchanged". If one does, the guard judges it as it judges any reply. Either way, no
    compaction goes through unjudged.
  - `register.test.ts` never puts that row in `messages`.

## Bounds

- Agent tooling only. No product code, CI gate or record depends on the hook.
- The first case changes only the compaction prompt's text. The second can skip a compaction, never
  allow an unjudged one.
- UNVERIFIED for both: whether the engine passes `args` as undefined for a bare command, and
  whether it writes the `/compact` command row into `messages` before `session.compact` fires.
  Neither was measured.

## Candidate fix

- Build the args as `` `${tag} ${e.args ?? ''}`.trim() ``.
- Find the flush row by `FLUSH_ROW` (the `/flush-state` command row's own shape, `:72`) rather
  than by the bare tag, so the `/compact` row cannot match.
- Add a `register.test.ts` case for each: a bare `/flushcompact` with `args` undefined, and a
  `/compact` row present in `messages`.
