// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The two decisions of /flushcompact's guard
// (.claude/skills/flush-state/hooks/guard.ts), with no engine, so CI runs
// them in the `agent-hooks` job, where no `claude` binary is.  Run with:
//   bun test ./.claude/hooks/flushcompact-guard.test.ts
// (the leading ./ matters: bun skips dot-folders when it searches).
//
// It sits outside the skill folder because `claude plugin test` loads, and
// `claude plugin validate` type-checks, every .test.ts in that folder, and
// neither can import "bun:test".  The wiring around the two decisions (what
// is queued, which compaction is judged) is the skill's
// hooks/register.test.ts, run locally by `claude plugin test`.

import { describe, expect, test } from 'bun:test'

import {
  autoCompactDecision,
  isOptedIn,
  isWaitedOut,
  notWrittenWhy,
  reportedPath,
} from '../skills/flush-state/hooks/guard'

describe('reportedPath', () => {
  test('a FLUSHED line gives its path', () => {
    expect(reportedPath('RESUME HERE (10:00)\nFLUSHED: /work/state.md')).toEqual({ path: '/work/state.md' })
  })

  test('formatting and quotes around the line are dropped', () => {
    expect(reportedPath('Block written.\n**FLUSHED: `state.md`**')).toEqual({ path: 'state.md' })
    expect(reportedPath('> FLUSHED: "/work/state.md"')).toEqual({ path: '/work/state.md' })
  })

  test('a Windows path comes back as written, for `$.fs.stat` to take as absolute', () => {
    expect(reportedPath('FLUSHED: C:\\work\\state.md')).toEqual({ path: 'C:\\work\\state.md' })
  })

  test('NOT FLUSHED gives its reason', () => {
    expect(reportedPath('NOT FLUSHED: the kickoff names no state file')).toEqual({
      why: 'the flush wrote nothing (the kickoff names no state file)',
    })
    expect(reportedPath('NOT FLUSHED:')).toEqual({ why: 'the flush wrote nothing (no reason given)' })
  })

  test('only the last report line counts', () => {
    expect(reportedPath('FLUSHED: /work/state.md\nNOT FLUSHED: the write failed after all').why).toMatch(
      /wrote nothing/,
    )
    expect(reportedPath('NOT FLUSHED: first try failed\nFLUSHED: /work/state.md')).toEqual({ path: '/work/state.md' })
  })

  test('a reply with no report line, or a FLUSHED line with no path, allows nothing', () => {
    expect(reportedPath('I was interrupted before writing anything.')).toEqual({
      why: 'the flush did not end with a FLUSHED line',
    })
    expect(reportedPath('')).toEqual({ why: 'the flush did not end with a FLUSHED line' })
    expect(reportedPath('FLUSHED: ``')).toEqual({ why: 'the FLUSHED line names no file' })
  })

  test('a report word inside a sentence is not a report line', () => {
    expect(reportedPath('I have not FLUSHED: anything yet').why).toBe('the flush did not end with a FLUSHED line')
  })
})

describe('notWrittenWhy', () => {
  const START = 1_800_000_000_000
  const file = (mtimeMs: number) => ({ kind: 'file', mtimeMs })

  test('a file written during the flush turn is evidence', () => {
    expect(notWrittenWhy('/s.md', file(START + 5000), START)).toBeUndefined()
  })

  // START falls on a whole second; guard.ts's MTIME_SLACK_MS is written out
  // as 2000 below so a change to it fails here.

  test('a whole-second stamp up to two seconds before the turn counts (FAT, HFS+)', () => {
    expect(notWrittenWhy('/s.md', file(START - 2000), START)).toBeUndefined()
    expect(notWrittenWhy('/s.md', file(START - 3000), START)).toBe('/s.md was not written during the flush')
  })

  test('a precise stamp before the turn is not, however close (APFS, ext4, NTFS)', () => {
    expect(notWrittenWhy('/s.md', file(START - 1), START)).toBe('/s.md was not written during the flush')
    expect(notWrittenWhy('/s.md', file(START - 1999), START)).toBe('/s.md was not written during the flush')
    expect(notWrittenWhy('/s.md', file(START), START)).toBeUndefined()
  })

  test('a missing file or a directory is not', () => {
    expect(notWrittenWhy('/s.md', undefined, START)).toBe('/s.md is not a readable file')
    expect(notWrittenWhy('/work', { kind: 'dir', mtimeMs: START + 5000 }, START)).toBe('/work is not a readable file')
  })
})

// The auto-compaction decisions (register.ts's AUTO-COMPACTION).  guard.ts's
// CEILING_FRACTION (0.85), MAX_FLUSHES (2) and MAX_TURNS_WAITING (3) are
// written out as numbers below, so a change to one fails here.
describe('autoCompactDecision', () => {
  const W = 1_000_000
  const at = (
    tokens: unknown,
    more: { window?: unknown; isPending?: boolean; flushes?: number; lastSkippedTokens?: number } = {},
  ) =>
    autoCompactDecision({ tokens, window: W, isPending: false, flushes: 0, ...more })

  test('below the ceiling, nothing pending, no flush yet: queue a flush', () => {
    expect(at(400_000)).toEqual({ act: 'queue' })
    expect(at(849_999)).toEqual({ act: 'queue' })
    expect(at(0)).toEqual({ act: 'queue' })
  })

  test('a flush pending: wait, however many attempts come', () => {
    expect(at(400_000, { isPending: true })).toEqual({ act: 'wait' })
    expect(at(849_999, { isPending: true, flushes: 2 })).toEqual({ act: 'wait' })
  })

  test('the ceiling is 85% of the window, and wins over a pending flush', () => {
    const ceiling = { act: 'proceed', why: 'the context reached the ceiling' }
    expect(at(850_000)).toEqual(ceiling)
    expect(at(850_000, { isPending: true })).toEqual(ceiling)
    expect(at(999_999, { isPending: true })).toEqual(ceiling)
    expect(autoCompactDecision({ tokens: 85, window: 100, isPending: true, flushes: 0 })).toEqual(ceiling)
    expect(autoCompactDecision({ tokens: 84, window: 100, isPending: true, flushes: 0 })).toEqual({ act: 'wait' })
  })

  test('after two flushes, nothing pending: the compaction goes ahead', () => {
    expect(at(400_000, { flushes: 1 })).toEqual({ act: 'queue' })
    expect(at(400_000, { flushes: 2 })).toEqual({ act: 'proceed', why: '2 flushes did not let it compact' })
    expect(at(400_000, { flushes: 3 })).toEqual({ act: 'proceed', why: '2 flushes did not let it compact' })
  })

  test('an attempt not above the last auto skip goes ahead; one above it is decided as before', () => {
    const still = { act: 'proceed', why: 'the context did not grow since the last skip' }
    expect(at(400_000, { lastSkippedTokens: 400_000 })).toEqual(still)
    expect(at(399_000, { lastSkippedTokens: 400_000 })).toEqual(still)
    expect(at(400_000, { lastSkippedTokens: 400_000, isPending: true })).toEqual(still)
    expect(at(400_001, { lastSkippedTokens: 400_000 })).toEqual({ act: 'queue' })
    expect(at(400_001, { lastSkippedTokens: 400_000, isPending: true })).toEqual({ act: 'wait' })
    expect(at(400_000, { lastSkippedTokens: undefined })).toEqual({ act: 'queue' })
  })

  test('unreadable usage goes ahead (fail open), pending or not', () => {
    const open = { act: 'proceed', why: 'the context usage is unreadable' }
    for (const tokens of [undefined, null, '400000', Number.NaN, Number.POSITIVE_INFINITY, -1]) {
      expect(at(tokens)).toEqual(open)
      expect(at(tokens, { isPending: true })).toEqual(open)
    }
    for (const window of [undefined, null, 0, -5, Number.NaN, '1000000']) {
      expect(at(400_000, { window })).toEqual(open)
      expect(at(400_000, { window, isPending: true })).toEqual(open)
    }
  })
})

describe('isOptedIn', () => {
  test('only the string 1 opts in', () => {
    expect(isOptedIn('1')).toBe(true)
    for (const value of [null, undefined, '', '0', 'true', 'yes', ' 1', '1 ', 1, true]) expect(isOptedIn(value)).toBe(false)
  })
})

describe('isWaitedOut', () => {
  test('three other turns end a pending flush', () => {
    expect(isWaitedOut(0)).toBe(false)
    expect(isWaitedOut(2)).toBe(false)
    expect(isWaitedOut(3)).toBe(true)
  })
})
