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
  // AUTO-COMPACTION: the opt-in variable's value (null: unset), the context
  // usage the module reads (mutable, so a test can move it), and faults.
  optIn?: string | null
  // `step` is added to `tokens` after each read: real attempts read growing
  // usage (the lab's smallest step was 193 tokens).
  usage?: { tokens: number; window: number; step: number }
  isEnvBroken?: boolean
  isUsageBroken?: boolean
  isCompactRunRefused?: boolean
  isCoreSkipping?: boolean
  isPromptRefused?: boolean
}

type Message = { role: 'user' | 'assistant'; text: string; toolUses: [] }

// Each hook here stands for the engine beneath the plugin, and records what
// the plugin asked of it: the paths stat'ed, the commands queued, and the
// instructions of each compaction that reached core.
const engine = (
  on: any,
  {
    mtimeMs = START + 5000,
    isMissing = false,
    optIn = null,
    usage = { tokens: 400_000, window: 1_000_000, step: 1000 },
    isEnvBroken = false,
    isUsageBroken = false,
    isCompactRunRefused = false,
    isCoreSkipping = false,
    isPromptRefused = false,
  }: Engine = {},
) => {
  const clock = mock.clock(on, { now: START })
  const seen = {
    clock,
    stats: [] as string[],
    commands: [] as { command: string; args?: string }[],
    compactions: [] as (string | undefined)[],
    prompts: [] as string[],
    toasts: [] as string[],
  }
  on('command.register', () => ({ value: { command: 'flushcompact' } }))
  on('ui.toast', (_: unknown, e: any) => {
    seen.toasts.push(String(e?.text ?? e?.message ?? JSON.stringify(e)))

    return { value: undefined }
  })
  on('session.start', (_: unknown, e: any) => ({ cwd: e.cwd }))
  on('turn.start', (_: unknown, e: any) => ({ turnId: e.turnId }))
  on('command.run', (_: unknown, e: any) => {
    seen.commands.push({ command: e.command, args: e.args })
    if (isCompactRunRefused && e.command === 'compact') throw new Error('the queue refused it')

    return {}
  })
  on('prompt.submit', (_: unknown, e: any) => {
    seen.prompts.push(e.text)
    if (isPromptRefused) throw new Error('the prompt was refused')

    return { text: e.text }
  })
  on('env.get', () => {
    if (isEnvBroken) throw new Error('env unreadable')

    return { value: optIn }
  })
  on('session.usage', () => {
    if (isUsageBroken) throw new Error('usage unreadable')

    const tokens = usage.tokens
    usage.tokens += usage.step

    return { value: { context: { tokens, window: usage.window, percent: 0 } } }
  })
  on('fs.stat', (_: unknown, e: any) => {
    seen.stats.push(e.path)
    if (isMissing) throw new Error('ENOENT')

    return { value: { kind: 'file', size: 10, mtimeMs, isLink: false } }
  })
  on('session.compact', (_: unknown, e: any) => {
    if (isCoreSkipping) return { skip: 'core declined' }
    seen.compactions.push(e.instructions)

    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })

  return { ...seen, usage }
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

// ---------------------------------------------------------------------------
// AUTO-COMPACTION (opt-in).  Each way a pending flush ends has a test below:
// accepted, refused, the cap, the ceiling, a typed /compact or /flushcompact
// in between, the queued pair lost (turns), its /compact refused by the
// queue, and a new session.

const auto = ($: any, messages: Message[] = [assistant('still working')]) => compact($, undefined, messages, 'auto')
const AUTO_FLUSH = (send: number) => [
  { command: 'flush-state', args: `[flushcompact ${send}]` },
  { command: 'compact', args: `[flushcompact ${send}]` },
]
// An auto-compaction is skipped, and its pair queued from the timer.
const autoQueues = async ($: any, seen: any, send: number) => {
  const before = seen.commands.length
  const result = await auto($)
  expect(result.skip).toMatch(/auto-compaction waits for a state flush/)
  await seen.clock.advance(QUEUE_DELAY_MS)
  expect(seen.commands.slice(before)).toEqual(AUTO_FLUSH(send))
}

test('auto: with the variable unset, an auto-compaction goes ahead as before and queues nothing', async ($, on) => {
  const seen = engine(on)
  await start($)

  const result = await auto($)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
  expect(seen.commands).toEqual([])
})

for (const optIn of ['0', 'true', '']) {
  test(`auto: the variable set to ${JSON.stringify(optIn)} is unset`, async ($, on) => {
    const seen = engine(on, { optIn })
    await start($)

    expect((await auto($)).skip).toBe(undefined)
    await seen.clock.advance(QUEUE_DELAY_MS)
    expect(seen.commands).toEqual([])
  })
}

test('auto: opted in, the first attempt is skipped and a flush + tagged compaction queued', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)

  await autoQueues($, seen, 1)

  expect(seen.compactions).toEqual([])
})

test('auto: while the flush is pending every attempt is skipped and nothing more is queued', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)

  for (let i = 0; i < 5; i++) expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.commands).toEqual(AUTO_FLUSH(1))
  expect(seen.compactions).toEqual([])
})

test('auto ends 1: the flush accepted, its compaction runs and the next auto-compaction starts afresh', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)

  const result = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
  await autoQueues($, seen, 2)
})

test('auto: the flush count starts again after a compaction goes ahead', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)

  // A new compaction due: two more flushes may be queued for it, not one.
  await autoQueues($, seen, 2)
  await flushTurn($, 2)
  expect((await compact($, '[flushcompact 2]', flushed(2, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)
  await autoQueues($, seen, 3)
})

test('auto ends 2 + cap: two refused flushes, then the compaction goes ahead without one', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)

  await autoQueues($, seen, 2)
  await flushTurn($, 2)
  expect((await compact($, '[flushcompact 2]', flushed(2, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)

  const third = await auto($)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(third.skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
  expect(seen.commands).toEqual([...AUTO_FLUSH(1), ...AUTO_FLUSH(2)])
})

test('auto ends 3: at the ceiling the attempt goes ahead, and the queued compaction is then skipped', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  seen.usage.tokens = 850_000

  const atCeiling = await auto($)
  expect(atCeiling.skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])

  // The queued pair still runs: its flush, then its compaction, which is skipped.
  await flushTurn($, 1)
  const late = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(late.skip).toMatch(/already compacted since this flush was queued/)
  expect(seen.compactions).toEqual([undefined])
})

test('auto: a /flushcompact the user types after a ceiling pass is judged as ever, never skipped', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  seen.usage.tokens = 850_000
  await auto($)

  await send($, 'keep the ids')
  await seen.clock.advance(QUEUE_DELAY_MS)
  await flushTurn($, 2)
  const typed = await compact($, '[flushcompact 2] keep the ids', flushed(2, `FLUSHED: ${STATE}`))

  expect(typed.skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined, 'keep the ids'])
})

test('auto ends 4: a typed /compact in between ends the pending flush; its compaction is then skipped', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)

  expect((await compact($, 'keep the table', [assistant('typed')])).skip).toBe(undefined)
  await flushTurn($, 1)
  const late = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(late.skip).toMatch(/already compacted/)
  expect(seen.compactions).toEqual(['keep the table'])
  await autoQueues($, seen, 2)
})

test('auto ends 4b: a typed /flushcompact that compacts in between ends the pending flush the same way', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await send($)
  await seen.clock.advance(QUEUE_DELAY_MS)
  await flushTurn($, 2)

  expect((await compact($, '[flushcompact 2]', flushed(2, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  await flushTurn($, 1)
  const late = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(late.skip).toMatch(/already compacted/)
  expect(seen.compactions).toEqual([undefined])
})

test('auto ends 5: three other main-loop turns before its flush turn end the pending flush', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)

  await $.turn.start({ text: 'one', turnId: 't1' })
  await $.turn.start({ text: 'a subagent turn does not count', turnId: 's1', agentId: 'a1' })
  await $.turn.start({ text: 'two', turnId: 't2' })
  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
  await $.turn.start({ text: 'three', turnId: 't3' })

  // No longer pending: the next attempt queues the second (and last) flush.
  await autoQueues($, seen, 2)
  // The first pair runs after all: the guard judges it, and it compacts;
  // the second pair's compaction is then the one skipped.
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
  await flushTurn($, 2)
  expect((await compact($, '[flushcompact 2]', flushed(2, `FLUSHED: ${STATE}`))).skip).toMatch(/already compacted/)
  expect(seen.compactions).toEqual([undefined])
})

test('auto ends 6: a queued /compact the queue refuses ends the pending flush', async ($, on) => {
  const seen = engine(on, { optIn: '1', isCompactRunRefused: true })
  await start($)
  await autoQueues($, seen, 1)

  await autoQueues($, seen, 2)
})

test('auto ends 7: a new session forgets a pending flush and its count; the old pair compacts nothing', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)
  await autoQueues($, seen, 2)

  await start($)

  // The pair queued before the new session: its compaction is skipped.
  await flushTurn($, 2)
  expect((await compact($, '[flushcompact 2]', flushed(2, `FLUSHED: ${STATE}`))).skip).toMatch(/already compacted/)
  // The count started again: two more flushes may be queued, not none.
  await autoQueues($, seen, 3)
  await flushTurn($, 3)
  expect((await compact($, '[flushcompact 3]', flushed(3, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)
  await autoQueues($, seen, 4)
  expect(seen.compactions).toEqual([])
})

for (const [name, fault] of [
  ['unreadable usage', { isUsageBroken: true }],
  ['a broken variable read', { isEnvBroken: true }],
] as const) {
  test(`auto: ${name} lets the compaction go ahead`, async ($, on) => {
    const seen = engine(on, { optIn: '1', ...fault })
    await start($)

    expect((await auto($)).skip).toBe(undefined)
    await seen.clock.advance(QUEUE_DELAY_MS)
    expect(seen.compactions).toEqual([undefined])
    expect(seen.commands).toEqual([])
  })
}

test('auto: a subagent compaction is passed, opted in or not', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)

  const result = await $.session.compact({ trigger: 'auto', agentId: 'a1', instructions: undefined, messages: [user('x')] })
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(result.skip).toBe(undefined)
  expect(seen.commands).toEqual([])
})

test('auto: opted in, a main-loop precompute is skipped and changes nothing', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)

  const pre = await compact($, undefined, [assistant('x')], 'precompute')

  expect(pre.skip).toMatch(/no background precompute/)
  // Still pending: the next attempt waits, and the queued compaction is judged.
  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
})

test('auto: with the variable unset, a precompute passes untouched', async ($, on) => {
  const seen = engine(on)
  await start($)

  expect((await compact($, undefined, [assistant('x')], 'precompute')).skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
})

test('auto: an attempt whose usage did not grow since the last auto skip goes ahead', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  seen.usage.step = 0
  await autoQueues($, seen, 1)

  // The retry after a request that failed for size: same usage.
  const retry = await auto($)

  expect(retry.skip).toBe(undefined)
  expect(seen.compactions).toEqual([undefined])
  // It compacted, so the queued pair's compaction is skipped.
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toMatch(/already compacted/)
})

test('auto: an equal reading after a refused queued compaction is not taken for a failed request', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  // The flush turn grew the context; from here usage holds still, so the
  // refused compaction and the next attempt would read the same 450,000.
  seen.usage.tokens = 450_000
  seen.usage.step = 0
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)

  // Equal to that reading, but above the last AUTO skip (400,000): it queues the second flush.
  await autoQueues($, seen, 2)
  expect(seen.compactions).toEqual([])
})

test('auto: a typed /compact that core declines leaves the pending flush pending', async ($, on) => {
  const seen = engine(on, { optIn: '1', isCoreSkipping: true })
  await start($)
  await autoQueues($, seen, 1)

  expect((await compact($, 'keep the table', [assistant('typed')])).skip).toBe('core declined')
  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
})

test('auto: a waited-out pair that runs after another compaction is skipped', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  for (const turnId of ['t1', 't2', 't3']) await $.turn.start({ text: turnId, turnId })

  // A compaction goes ahead before the late pair runs.
  expect((await compact($, 'keep the table', [assistant('typed')])).skip).toBe(undefined)
  await flushTurn($, 1)
  const late = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(late.skip).toMatch(/already compacted/)
  expect(seen.compactions).toEqual(['keep the table'])
})

test('auto: an equal reading after a new main-loop turn starts is not taken for a failed request', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  seen.usage.step = 0
  await autoQueues($, seen, 1)

  // An interrupt ends the turn; the next prompt starts a new one, usage unchanged.
  await $.turn.start({ text: 'next prompt', turnId: 'n1' })

  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
  expect(seen.compactions).toEqual([])
})

test('auto: core declining an attempt let through at the ceiling leaves the flush pending', async ($, on) => {
  const seen = engine(on, { optIn: '1', isCoreSkipping: true })
  await start($)
  await autoQueues($, seen, 1)
  seen.usage.tokens = 850_000

  expect((await auto($)).skip).toBe('core declined')
  seen.usage.tokens = 500_000

  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
})

test('auto: core declining an accepted queued compaction does not start the count again', async ($, on) => {
  const seen = engine(on, { optIn: '1', isCoreSkipping: true })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe('core declined')
  await autoQueues($, seen, 2)
  await flushTurn($, 2)
  expect((await compact($, '[flushcompact 2]', flushed(2, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)

  // Two flushes were queued for this compaction: it goes ahead (and core declines again).
  expect((await auto($)).skip).toBe('core declined')
})

test('auto: a compaction with another trigger that goes ahead ends the pending flush; its compaction is then skipped', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)

  expect((await compact($, undefined, [assistant('x')], 'reactive')).skip).toBe(undefined)
  await flushTurn($, 1)
  const late = await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))

  expect(late.skip).toMatch(/already compacted/)
  expect(seen.compactions).toEqual([undefined])
  // A new cycle: the next attempt queues a fresh flush.
  await autoQueues($, seen, 2)
})

test('auto: a compaction with another trigger that core declines leaves the pending flush pending', async ($, on) => {
  const seen = engine(on, { optIn: '1', isCoreSkipping: true })
  await start($)
  await autoQueues($, seen, 1)

  expect((await compact($, undefined, [assistant('x')], 'reactive')).skip).toBe('core declined')

  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
})

test('auto: the pending pair\'s own flush turn starts its count again', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  // Two other turns start first (messages queued ahead of the pair).
  await $.turn.start({ text: 'one', turnId: 't1' })
  await $.turn.start({ text: 'two', turnId: 't2' })

  // Its own flush turn, then one more turn before its compaction.
  await flushTurn($, 1)
  await $.turn.start({ text: 'three', turnId: 't3' })

  // Still pending: the next attempt waits instead of queueing a second flush.
  expect((await auto($)).skip).toMatch(/waits for the queued state flush/)
})

test('auto: only the first start of the pending pair\'s flush turn starts its count again', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)
  await $.turn.start({ text: 'one', turnId: 't1' })
  await $.turn.start({ text: 'two', turnId: 't2' })

  // The flush row starts a turn again: that start counts, the third.
  await flushTurn($, 1)

  // No longer pending: the next attempt queues the second flush.
  await autoQueues($, seen, 2)
})

test('auto: a typed send\'s flush turn counts as another turn for the pending pair', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await $.turn.start({ text: 'one', turnId: 't1' })
  await $.turn.start({ text: 'two', turnId: 't2' })

  // A typed /flushcompact's flush turn starts: not the pair's, so it counts, the third.
  await send($)
  await seen.clock.advance(QUEUE_DELAY_MS)
  await flushTurn($, 2)

  // No longer pending: the next attempt queues the second flush.
  await autoQueues($, seen, 3)
})

// The wake prompt: once after an auto pair's accepted compaction, never otherwise.

test('wake: an auto pair whose compaction goes ahead submits exactly one prompt from the module', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)

  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.prompts).toHaveLength(1)
  expect(seen.prompts[0]).toMatch(/^From the flush-compact module, not the operator/)
  expect(seen.prompts[0]).toMatch(/If it records none, answer in one line and stop\.$/)
})

test('wake: a refused auto pair submits no prompt', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)

  expect((await compact($, '[flushcompact 1]', flushed(1, 'NOT FLUSHED: no state file'))).skip).toMatch(/wrote nothing/)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.prompts).toEqual([])
})

test('wake: a typed /flushcompact that compacts submits no prompt, opted in', async ($, on) => {
  const seen = engine(on, { optIn: '1' })
  await start($)
  await send($)
  await seen.clock.advance(QUEUE_DELAY_MS)
  await flushTurn($, 1)

  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.prompts).toEqual([])
})

test('wake: an auto pair whose compaction core declines submits no prompt', async ($, on) => {
  const seen = engine(on, { optIn: '1', isCoreSkipping: true })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)

  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe('core declined')
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.prompts).toEqual([])
})

test('wake: with the variable unset, nothing is queued and no prompt is submitted', async ($, on) => {
  const seen = engine(on)
  await start($)

  expect((await auto($)).skip).toBe(undefined)
  await send($)
  await seen.clock.advance(QUEUE_DELAY_MS)
  await flushTurn($, 1)
  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.prompts).toEqual([])
  expect(seen.commands).toEqual([
    { command: 'flush-state', args: '[flushcompact 1]' },
    { command: 'compact', args: '[flushcompact 1]' },
  ])
})

test('wake: a refused wake prompt neither undoes the compaction nor throws; it says so', async ($, on) => {
  const seen = engine(on, { optIn: '1', isPromptRefused: true })
  await start($)
  await autoQueues($, seen, 1)
  await flushTurn($, 1)

  expect((await compact($, '[flushcompact 1]', flushed(1, `FLUSHED: ${STATE}`))).skip).toBe(undefined)
  await seen.clock.advance(QUEUE_DELAY_MS)

  expect(seen.compactions).toEqual([undefined])
  expect(seen.prompts).toHaveLength(1)
  expect(seen.toasts.some(text => /the wake prompt did not run/.test(text))).toBe(true)
})
