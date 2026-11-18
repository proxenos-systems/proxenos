// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// /flushcompact: one command that queues `/flush-state` and then `/compact`,
// and lets that compaction run only if the flush wrote a state block.
//
// WHY THIS EXISTS.  A session flushes its state to disk and is then compacted.
// Typed as two commands, both wait for the running turn to end and then run
// back to back, with no message from another session handled in between
// (measured 2026-11-17, .claude/hooks/compact-handoff.py).  A skill cannot run
// a built-in command, so this module does the typing: it queues the same two
// commands, in the same order, at the moment the operator sends this one.
//
// Both runs are queued before either starts, and neither is awaited: waiting
// for the flush turn before queueing the compaction would leave a gap in which
// a message that arrived meanwhile runs first.
//
// THE GUARD.  The operator queues this and walks away, so a compaction after
// a flush that wrote nothing is the failure that loses state: a session whose
// kickoff names no block or forbids the write (the clerk), a flush that was
// interrupted, one that errored.  The flush skill ends its turn with
// `FLUSHED: <path>` or `NOT FLUSHED: <reason>`.  The compaction this command
// queued runs only when that line reads FLUSHED and the file it names was
// written since the flush turn started (guard.ts).  Otherwise it is skipped
// with one line saying why: the context stays, and a typed `/compact` still
// compacts.
//
// WHICH COMPACTION IS JUDGED.  Only the one this module queued.  Each send
// gets a number, carried as a tag at the front of the args of its two runs.
// The tag reaches the `session.compact` hook as the start of the compaction's
// instructions, which is how the hook knows the compaction and its send; the
// hook takes the tag off before the summarizer reads the rest.  A `/compact`
// the operator types carries no tag and is never judged, whatever an earlier
// send left behind, and two sends in a row are each judged against their own
// flush.  A tag this module no longer knows (it reloaded since the send) is
// refused, not passed.  The engine does not run a plugin's `command.run`
// hooks on a run the plugin itself queued, so the tag cannot be taken off the
// flush's args: the skill is told to ignore it.
//
// LOADING.  Claude Code loads a hooks module it finds in a project skill
// folder by itself (`flush-compact@skills-dir` in the debug log), so this
// needs no install and no launch flag: it sits beside the skill it runs.
//
// MEASURED on Claude Code 2.1.327, 2026-11-17, in scratch projects: typed
// mid-turn, the two commands ran back to back when the turn ended, and 16
// tasks sent by another session meanwhile were each handled exactly once (one
// arrived during the flush, two during the compaction); typed into an idle
// session, the flush ran at once and the compaction followed it.

import type { Register } from 'claude-code'

import { notWrittenWhy, reportedPath } from './guard'

const NAME = 'flushcompact'

// Long enough for the `command.run` hook to have returned; nothing else
// depends on its size.
const QUEUE_DELAY_MS = 50

const TAG = /^\[flushcompact (\d+)\] ?/

export const register: Register = on => {
  // The sends whose compaction has not been decided.
  const sends = new Set<string>()
  let lastSend = 0
  // When the main conversation's latest turn began. At a queued compaction
  // that is the flush turn: nothing runs between the two.
  let turnStartedAt: number | undefined

  on('session.start', async ($, e, next) => {
    await $.command.register({
      name: NAME,
      description: 'Flush state to disk (/flush-state), then compact if it was written',
      argumentHint: '[extra compact instructions]',
      // Runs when typed, mid-turn included, so the two commands join the queue
      // then and not after whatever else arrives before the turn ends.
      immediate: true,
    })

    return next(e)
  })

  on('turn.start', async ($, e, next) => {
    if (e.agentId === undefined) turnStartedAt = await $.clock.now()

    return next(e)
  })

  on('command.run', { command: NAME }, ($, e) => {
    const send = String(++lastSend)
    const tag = `[flushcompact ${send}]`
    sends.add(send)
    const note = (what: string) => (err: unknown) => {
      void $.ui.toast(`/${NAME}: ${what} did not run (${String(err)})`)
    }

    // The engine refuses `$.command.run` from inside a `command.run` hook (it
    // would wait on the turn this hook holds), so the two runs are made from a
    // timer, just after this hook has answered.
    $.clock.after(QUEUE_DELAY_MS, () => {
      void $.command.run({ command: 'flush-state', args: tag }).catch(note('/flush-state'))
      void $.command.run({ command: 'compact', args: `${tag} ${e.args}`.trim() }).catch(err => {
        sends.delete(send)
        note('/compact')(err)
      })
    })

    return { text: 'Queueing /flush-state, then /compact.' }
  })

  on('session.compact', async ($, e, next) => {
    const tagged = TAG.exec(e.instructions ?? '')
    if (!tagged) return next(e)
    const send = tagged[1] ?? ''
    const tag = tagged[0].trim()
    const isKnown = sends.delete(send)
    const refuse = (why: string) => ({
      skip: `/${NAME} did not compact: ${why}. The context is unchanged; /compact compacts anyway.`,
    })

    // A check that fails must not let the compaction through: a hook that
    // throws is skipped by the engine, which would then compact unjudged.
    try {
      if (!isKnown) return refuse('it lost track of its flush (the module reloaded)')
      // This send's flush row, then the last reply after it.
      const flushAt = e.messages.findLastIndex(
        message => message.role === 'user' && message.text.includes(tag),
      )
      if (flushAt < 0 || turnStartedAt === undefined) return refuse('the flush did not run')
      const reply = e.messages
        .slice(flushAt + 1)
        .reverse()
        .find(message => message.role === 'assistant' && message.text.trim() !== '')
      const { path, why } = reportedPath(reply?.text ?? '')
      if (path === undefined) return refuse(why)
      // A relative path is the engine's to resolve, against the working directory.
      const stat = await $.fs.stat(path).catch(() => undefined)
      const stale = notWrittenWhy(path, stat, turnStartedAt)
      if (stale) return refuse(stale)
    } catch (err) {
      return refuse(`the check itself failed (${String(err)})`)
    }
    const instructions = (e.instructions ?? '').replace(TAG, '')

    return next({ ...e, instructions: instructions || undefined })
  })
}
