// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// register.ts's wiring: what /flushcompact queues, which compaction is
// judged, and what reaches the summarizer.  The two decisions themselves
// (the report line, the file's time) are
// .claude/hooks/flushcompact-guard.test.ts, which CI runs; this needs the
// engine's test kit and runs locally:
//   claude plugin test .claude/skills/flush-state

import { expect, mock, test } from 'claude-code/testing'

// When the flush turn starts.
const START = 1_800_000_000_000
const STATE = '/work/state.md'
// register.ts's QUEUE_DELAY_MS.
const QUEUE_DELAY_MS = 50

type Engine = {
  mtimeMs?: number
  isMissing?: boolean
}

type Message = { role: 'user' | 'assistant'; text: string; toolUses: [] }

// Each hook here stands for the engine beneath the plugin, and records what
// the plugin asked of it: the paths stat'ed, the commands queued, and the
// instructions of each compaction that reached core.
const engine = (on: any, { mtimeMs = START + 5000, isMissing = false }: Engine = {}) => {
  const clock = mock.clock(on, { now: START })
  const seen = {
    clock,
    stats: [] as string[],
    commands: [] as { command: string; args?: string }[],
    compactions: [] as (string | undefined)[],
  }
  on('command.register', () => ({ value: { command: 'flushcompact' } }))
  on('ui.toast', () => ({ value: undefined }))
  on('session.start', (_: unknown, e: any) => ({ cwd: e.cwd }))
  on('turn.start', (_: unknown, e: any) => ({ turnId: e.turnId }))
  on('command.run', (_: unknown, e: any) => {
    seen.commands.push({ command: e.command, args: e.args })

    return {}
  })
  on('fs.stat', (_: unknown, e: any) => {
    seen.stats.push(e.path)
    if (isMissing) throw new Error('ENOENT')

    return { value: { kind: 'file', size: 10, mtimeMs, isLink: false } }
  })
  on('session.compact', (_: unknown, e: any) => {
    seen.compactions.push(e.instructions)

    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })

  return seen
}

const user = (text: string): Message => ({ role: 'user', text, toolUses: [] })
const assistant = (text: string): Message => ({ role: 'assistant', text, toolUses: [] })
// Send N's flush row, as measured: the flush turn's `turn.start` text and
// its user row in the transcript.
const flushRow = (send: number) =>
  `<command-message>flush-state</command-message>\n<command-name>/flush-state</command-name>\n<command-args>[flushcompact ${send}]</command-args>`
// The transcript at a queued compaction: the flush row, then the flush turn's reply.
const flushed = (send: number, reply: string): Message[] => [user(flushRow(send)), assistant(reply)]

const start = ($: any) => $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
const send = ($: any, args = '') => $.command.run({ command: 'flushcompact', args })
// Send N's flush turn begins, at the clock's time (START unless advanced).
const flushTurn = ($: any, send: number, agentId?: string) =>
  $.turn.start({ text: flushRow(send), turnId: `flush-${send}`, agentId })
const compact = ($: any, instructions: string | undefined, messages: Message[], trigger = 'manual') =>
  $.session.compact({ trigger, instructions, messages: [user('earlier'), ...messages] })

test('the command queues the flush, then the compaction, both tagged, from a timer', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($, 'keep the review ids')

  // The runs are made from `$.clock.after`: the engine refuses `$.command.run`
  // inside a `command.run` hook.  "One `clock.after` dispatch: `fn` runs when
  // it resolves, and never when a hook refuses it" (the API's types), so the
  // runs below prove the timer fired, and none are made before it does.
  expect(seen.commands).toEqual([])
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.commands).toEqual([
    { command: 'flush-state', args: '[flushcompact 1]' },
    { command: 'compact', args: '[flushcompact 1] keep the review ids' },
  ])
})

test('a flush that wrote its block lets the compaction run, the tag taken off', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($, 'keep the review ids')
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1] keep the review ids', flushed(1, `RESUME HERE\nFLUSHED: ${STATE}`))

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toEqual(['keep the review ids'])
  expect(seen.stats).toEqual([STATE])
})

test('with no extra instructions, nothing but the tag, the summarizer gets none', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)
  await flushTurn($, 1)

  await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(seen.compactions).toEqual([undefined])
})

test('NOT FLUSHED skips the compaction and says why', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, 'NOT FLUSHED: the kickoff names no state file'))

  expect(result.skip).toMatch(/wrote nothing \(the kickoff names no state file\)/)
  expect(result.skip).toMatch(/\/compact compacts anyway/)
  expect(seen.compactions).toEqual([])
})

test('a reply with no report line skips the compaction', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, 'I was interrupted before writing anything.'))

  expect(result.skip).toMatch(/did not end with a FLUSHED line/)
  expect(seen.compactions).toEqual([])
})

test('a file last written before the flush turn skips the compaction', async ($, on) => {
  const seen = engine(on, { mtimeMs: START - 60_000 })
  await start($)
  await send($)
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(result.skip).toMatch(/was not written during the flush/)
  expect(seen.compactions).toEqual([])
})

test('the file is judged against its own flush turn, not a later turn', async ($, on) => {
  // Written during the flush turn, a minute before any of the turns below:
  // another main-loop turn, the same row in a subagent, the row again.
  const seen = engine(on, { mtimeMs: START + 5000 })
  await start($)
  await send($)
  await flushTurn($, 1)
  await seen.clock.advance(60_000)
  await $.turn.start({ text: 'look', turnId: 'main-later' })
  await flushTurn($, 1, 'a1')
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toHaveLength(1)
})

test('a flush turn this module did not see is refused, never judged by another turn', async ($, on) => {
  // The flush's turn.start hook failed or never ran: an earlier turn's start
  // must not stand in for it.
  const seen = engine(on, { mtimeMs: START + 5000 })
  await start($)
  await $.turn.start({ text: 'earlier work', turnId: 'before' })
  await send($)
  await $.turn.start({ text: 'a message from another session', turnId: 'other' })

  const result = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  // After a Claude Code update that rewords the command row, this is the line
  // every send would show, so it names that cause.
  expect(result.skip).toMatch(/flush turn was not found: .*command row format changed/)
  expect(seen.compactions).toEqual([])
})

test('a subagent turn carrying the flush row is not the flush turn', async ($, on) => {
  // Written after the subagent's turn began, a minute before the flush turn.
  const seen = engine(on, { mtimeMs: START + 5000 })
  await start($)
  await send($)
  await flushTurn($, 1, 'a1')
  await seen.clock.advance(60_000)
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(result.skip).toMatch(/was not written during the flush/)
  expect(seen.compactions).toEqual([])
})

test('a missing file skips the compaction', async ($, on) => {
  const seen = engine(on, { isMissing: true })
  await start($)
  await send($)
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(result.skip).toMatch(/is not a readable file/)
  expect(seen.compactions).toEqual([])
})

test('a typed /compact is never judged, whatever an earlier send left behind', async ($, on) => {
  const seen = engine(on, { mtimeMs: START - 60_000 })
  await start($)
  await send($)
  await flushTurn($, 1)

  const typed = await compact($, undefined, [assistant('no report line here')])
  const withArgs = await compact($, 'keep the commit table', [assistant('NOT FLUSHED: nowhere')])
  const auto = await compact($, undefined, [assistant('still working')], 'auto')

  expect([typed.skip, withArgs.skip, auto.skip]).toEqual([undefined, undefined, undefined])
  expect(seen.compactions).toEqual([undefined, 'keep the commit table', undefined])
  expect(seen.stats).toEqual([])
})

test('two sends in a row are each judged against their own flush', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)
  await send($)

  await flushTurn($, 1)
  const first = await compact($, '[flushcompact 1]', flushed(1, 'NOT FLUSHED: nowhere to write'))
  await flushTurn($, 2)
  const second = await compact($, '[flushcompact 2]', flushed(2, `FLUSHED: ${STATE}`))

  expect(first.skip).toMatch(/wrote nothing/)
  expect(second.skip).toBe(undefined)
  expect(seen.compactions).toHaveLength(1)
})

test('a compaction whose own flush row is missing is refused', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)
  await send($)
  await flushTurn($, 1)
  await flushTurn($, 2)

  // Send 2's compaction, with only send 1's flush in the transcript.
  const result = await compact($, '[flushcompact 2]', flushed(1, `FLUSHED: ${STATE}`))

  expect(result.skip).toMatch(/flush turn was not found: .*command row format changed/)
  expect(seen.compactions).toEqual([])
})

test('a tag this module does not know is refused, not passed', async ($, on) => {
  const seen = engine(on)
  await start($)

  // No send since the module loaded: as after a reload.
  const result = await compact($, '[flushcompact 7]', flushed(7, `FLUSHED: ${STATE}`))

  expect(result.skip).toMatch(/lost track of its flush/)
  expect(seen.compactions).toEqual([])
})
