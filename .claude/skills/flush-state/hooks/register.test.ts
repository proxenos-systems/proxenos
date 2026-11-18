// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The guard in register.ts: after /flushcompact, the next /compact runs only
// when the flush ended with FLUSHED and the named file was written after the
// command was sent.  Run with:
//   claude plugin test .claude/skills/flush-state

import { expect, test } from 'claude-code/testing'

const SENT = 1_800_000_000_000
const STATE = '/work/state.md'

type Engine = {
  mtimeMs?: number
  kind?: 'file' | 'dir' | 'other'
  isMissing?: boolean
}

// Each hook here stands for the engine beneath the plugin. It returns what the
// engine was asked: the paths stat'ed, the commands queued, the compactions
// that reached core.
const engine = (on: any, { mtimeMs = SENT + 5000, kind = 'file', isMissing = false }: Engine = {}) => {
  const seen = { stats: [] as string[], commands: [] as string[], compactions: 0 }
  on('command.register', () => ({ value: { command: 'flushcompact' } }))
  on('clock.now', () => ({ value: SENT }))
  on('clock.after', () => ({ value: undefined }))
  on('ui.toast', () => ({ value: undefined }))
  on('session.start', (_: unknown, e: any) => ({ cwd: e.cwd }))
  on('session.cwd', () => ({ value: '/work' }))
  on('command.run', (_: unknown, e: any) => {
    seen.commands.push(e.command)

    return {}
  })
  on('fs.stat', (_: unknown, e: any) => {
    seen.stats.push(e.path)
    if (isMissing) throw new Error('ENOENT')

    return { value: { kind, size: 10, mtimeMs, isLink: false } }
  })
  on('session.compact', () => {
    seen.compactions += 1

    return { messages: [{ role: 'user', text: 'the summary', toolUses: [] }] }
  })

  return seen
}

const reply = (text: string) => [
  { role: 'user', text: 'earlier', toolUses: [] },
  { role: 'assistant', text, toolUses: [] },
]

const start = ($: any) => $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
const send = ($: any) => $.command.run({ command: 'flushcompact' })
const compact = ($: any, text: string, trigger = 'manual') =>
  $.session.compact({ trigger, messages: reply(text) })

test('a flush that wrote its block lets the compaction run', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const result = await compact($, `state.md, STATE BEFORE COMPACT 10:00\nFLUSHED: ${STATE}`)

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toBe(1)
  expect(seen.stats).toEqual([STATE])
})

test('the command queues the flush, then the compaction', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)
  // The two runs are made from a timer, after the command's own hook answers.
  for (let tries = 0; tries < 50 && seen.commands.length < 2; tries++) {
    await new Promise(resolve => setTimeout(resolve, 10))
  }

  expect(seen.commands).toEqual(['flush-state', 'compact'])
})

test('NOT FLUSHED skips the compaction and says why', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const result = await compact($, 'NOT FLUSHED: the kickoff names no state file')

  expect(result.skip).toMatch(/wrote nothing \(the kickoff names no state file\)/)
  expect(seen.compactions).toBe(0)
})

test('a reply with no report line skips the compaction', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const result = await compact($, 'I was interrupted before writing anything.')

  expect(result.skip).toMatch(/did not end with a FLUSHED line/)
  expect(seen.compactions).toBe(0)
})

test('FLUSHED for a file not written since the command skips the compaction', async ($, on) => {
  const seen = engine(on, { mtimeMs: SENT - 60_000 })
  await start($)
  await send($)

  const result = await compact($, `FLUSHED: ${STATE}`)

  expect(result.skip).toMatch(/was not written after the command was sent/)
  expect(seen.compactions).toBe(0)
})

test('a write stamped just before the command, within coarse-timestamp slack, counts', async ($, on) => {
  const seen = engine(on, { mtimeMs: SENT - 1500 })
  await start($)
  await send($)

  const result = await compact($, `FLUSHED: ${STATE}`)

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toBe(1)
})

test('FLUSHED for a missing file, or a directory, skips the compaction', async ($, on) => {
  const seen = engine(on, { isMissing: true })
  await start($)
  await send($)

  const result = await compact($, `FLUSHED: ${STATE}`)

  expect(result.skip).toMatch(/is not a readable file/)
  expect(seen.compactions).toBe(0)
})

test('a directory is not a state file', async ($, on) => {
  const seen = engine(on, { kind: 'dir' })
  await start($)
  await send($)

  const result = await compact($, 'FLUSHED: /work')

  expect(result.skip).toMatch(/is not a readable file/)
  expect(seen.compactions).toBe(0)
})

test('a formatted line and a relative path are still read', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const result = await compact($, 'Block written.\n**FLUSHED: `state.md`**')

  expect(result.skip).toBe(undefined)
  expect(seen.stats).toEqual([STATE])
})

test('only the last report line of the last reply counts', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const result = await compact($, `FLUSHED: ${STATE}\nNOT FLUSHED: the write failed after all`)

  expect(result.skip).toMatch(/wrote nothing/)
  expect(seen.compactions).toBe(0)
})

test('a plain /compact, with no /flushcompact before it, is never judged', async ($, on) => {
  const seen = engine(on)
  await start($)

  const result = await compact($, 'no report line here')

  expect(result.skip).toBe(undefined)
  expect(seen.compactions).toBe(1)
  expect(seen.stats).toEqual([])
})

test('an automatic compaction is never judged, and the next /compact still is', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const auto = await compact($, 'still flushing', 'auto')
  const manual = await compact($, 'NOT FLUSHED: interrupted')

  expect(auto.skip).toBe(undefined)
  expect(manual.skip).toMatch(/wrote nothing/)
  expect(seen.compactions).toBe(1)
})

test('after one judged compaction, /compact compacts anyway', async ($, on) => {
  const seen = engine(on)
  await start($)
  await send($)

  const first = await compact($, 'NOT FLUSHED: nowhere to write')
  const second = await compact($, 'NOT FLUSHED: nowhere to write')

  expect(first.skip).toMatch(/wrote nothing/)
  expect(second.skip).toBe(undefined)
  expect(seen.compactions).toBe(1)
})
