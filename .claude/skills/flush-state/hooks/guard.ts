// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The decisions of /flushcompact's guard, with no engine in them, so CI can
// run their tests (.claude/hooks/flushcompact-guard.test.ts, `bun test`)
// where no `claude` binary is: what the flush's last reply reports, whether
// the file it names is evidence of that flush, and, for the opt-in
// auto-compaction chain, what to do with one auto-compaction.  register.ts
// makes the engine calls between them.

// Some filesystems keep coarse timestamps (FAT: two seconds, HFS+: one), which
// can put a write made during the flush turn slightly before the turn's start.
// Such a stamp falls on a whole second, so only a whole-second stamp gets the
// slack: a precise one (APFS, ext4, NTFS) is compared with the start as it is,
// and a write from the end of the turn before the flush does not pass.
export const MTIME_SLACK_MS = 2000

const REPORT = /^[\s>*`_-]*(NOT FLUSHED|FLUSHED):\s*(.*?)[\s*`_]*$/

export type Verdict = { path: string; why?: undefined } | { why: string; path?: undefined }

/** The file the flush says it wrote, or why its reply allows no compaction. */
export const reportedPath = (reply: string): Verdict => {
  for (const line of reply.split('\n').reverse()) {
    const found = REPORT.exec(line)
    if (!found) continue
    const detail = (found[2] ?? '').trim()
    if (found[1] !== 'FLUSHED') return { why: `the flush wrote nothing (${detail || 'no reason given'})` }
    const path = detail.replace(/^["'`]+|["'`]+$/g, '')

    return path ? { path } : { why: 'the FLUSHED line names no file' }
  }

  return { why: 'the flush did not end with a FLUSHED line' }
}

/** Why `stat` is not evidence of a flush that started at `flushStartedAt`, or undefined when it is. */
export const notWrittenWhy = (
  path: string,
  stat: { kind: string; mtimeMs: number } | undefined,
  flushStartedAt: number,
): string | undefined => {
  if (!stat || stat.kind !== 'file') return `${path} is not a readable file`
  const slack = stat.mtimeMs % 1000 === 0 ? MTIME_SLACK_MS : 0
  if (stat.mtimeMs < flushStartedAt - slack) return `${path} was not written during the flush`

  return undefined
}

// ---------------------------------------------------------------------------
// Auto-compaction, when the session opted in (register.ts's AUTO-COMPACTION).

// The fail-open bound while a flush is pending: once the context holds this
// share of the model's context window, the auto-compaction goes ahead without
// a flush.  A turn that never ends therefore grows to 85% of the context, no
// worse than a session pinned at its whole window, as the 1M pin is today; the
// saving comes when turns end, because the flush runs as soon as the turn does.
// The usage the module reads lags one request (measured), and 15% of a
// 1,000,000-token window is far above one request's growth: the opt-in is
// for 1M-context models, where a single step must add over 150k tokens to
// pass the window before the ceiling sees it.
export const CEILING_FRACTION = 0.85

// Flushes queued for one compaction before it goes ahead without one: a
// session whose flush writes nothing (its kickoff names no state file) costs
// this many extra turns, then compacts as before.
export const MAX_FLUSHES = 2

// Main-loop turns that may start while a flush is pending, other than the
// first start of that flush's turn.  Past it the pending state ends and the next auto-compaction
// is decided anew; should the late pair run before the next compaction, the
// guard judges it, and after one its compaction is skipped.
export const MAX_TURNS_WAITING = 3

export type AutoDecision = { act: 'queue' } | { act: 'wait' } | { act: 'proceed'; why: string }

// Why an attempt whose usage did not grow since the module's last auto skip
// goes ahead: Claude Code retries a request that failed for size (prompt too
// long) through the same `auto` compaction, and no request went out between,
// so its usage is the one already skipped.  A skip there would fail the
// request again.  register.ts's header gives the lab's numbers behind this.

/** What to do with one proactive auto-compaction on the main loop of an opted-in session. */
export const autoCompactDecision = (state: {
  tokens: unknown
  window: unknown
  isPending: boolean
  flushes: number
  lastSkippedTokens?: number
}): AutoDecision => {
  const { tokens, window, isPending, flushes, lastSkippedTokens } = state
  const isCount = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n) && n >= 0
  if (!isCount(tokens) || !isCount(window) || window === 0) return { act: 'proceed', why: 'the context usage is unreadable' }
  if (tokens >= CEILING_FRACTION * window) return { act: 'proceed', why: 'the context reached the ceiling' }
  if (lastSkippedTokens !== undefined && tokens <= lastSkippedTokens) {
    return { act: 'proceed', why: 'the context did not grow since the last skip' }
  }
  if (isPending) return { act: 'wait' }
  if (flushes >= MAX_FLUSHES) return { act: 'proceed', why: `${MAX_FLUSHES} flushes did not let it compact` }

  return { act: 'queue' }
}

/** Whether the opt-in variable's value turns the chain on. */
export const isOptedIn = (value: unknown): boolean => value === '1'

/** Whether a pending flush has waited out the turns it may (its queued pair is taken as lost). */
export const isWaitedOut = (turnsWaiting: number): boolean => turnsWaiting >= MAX_TURNS_WAITING
