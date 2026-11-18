// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// /flushcompact: one command that queues `/flush-state` and then `/compact`,
// and lets the compaction run only if the flush wrote a state block.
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
// queued is skipped unless that line reads FLUSHED and the file it names was
// written after the command was sent.  A skipped compaction changes nothing:
// the context stays, and a plain `/compact` still compacts.  Only the next
// `/compact` after this command is judged; an automatic compaction never is.
//
// LOADING.  Claude Code loads a hooks module it finds in a project skill
// folder by itself (`flush-compact@skills-dir` in the debug log), so this
// needs no install and no launch flag: it sits beside the skill it runs.
// A reload of this module between the command and its compaction forgets that
// the command was sent, and that one compaction runs unjudged.
//
// MEASURED on Claude Code 2.1.327, 2026-11-17, in scratch projects: typed
// mid-turn, the two commands ran back to back when the turn ended, and 16
// tasks sent by another session meanwhile were each handled exactly once (one
// arrived during the flush, two during the compaction); typed into an idle
// session, the flush ran at once and the compaction followed it.

import type { Register, SessionMessage } from 'claude-code'

const NAME = 'flushcompact'

// Long enough for the `command.run` hook to have returned; nothing else
// depends on its size.
const QUEUE_DELAY_MS = 50

// Some filesystems keep coarse timestamps (exFAT: two seconds), which can put
// a write made after the command was sent slightly before it.
const MTIME_SLACK_MS = 2000

const REPORT = /^[\s>*`_-]*(NOT FLUSHED|FLUSHED):\s*(.*?)[\s*`_]*$/

/** The flush's closing report: the last FLUSHED / NOT FLUSHED line of the last reply. */
const flushReport = (messages: readonly SessionMessage[]) => {
  const reply = [...messages]
    .reverse()
    .find(message => message.role === 'assistant' && message.text.trim() !== '')
  if (!reply) return undefined
  for (const line of reply.text.split('\n').reverse()) {
    const found = REPORT.exec(line)
    if (found) return { isFlushed: found[1] === 'FLUSHED', detail: (found[2] ?? '').trim() }
  }

  return undefined
}

export const register: Register = on => {
  // When this command was last sent and its compaction has not yet been judged.
  let sentAt: number | undefined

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

  on('command.run', { command: NAME }, async ($, e) => {
    const note = (what: string) => (err: unknown) => {
      void $.ui.toast(`/${NAME}: ${what} did not run (${String(err)})`)
    }
    sentAt = await $.clock.now()

    // The engine refuses `$.command.run` from inside a `command.run` hook (it
    // would wait on the turn this hook holds), so the two runs are made from a
    // timer, just after this hook has answered.
    $.clock.after(QUEUE_DELAY_MS, () => {
      void $.command.run({ command: 'flush-state' }).catch(note('/flush-state'))
      void $.command.run({ command: 'compact', args: e.args }).catch(note('/compact'))
    })

    return { text: 'Queueing /flush-state, then /compact.' }
  })

  on('session.compact', async ($, e, next) => {
    if (sentAt === undefined || e.trigger === 'auto' || e.trigger === 'precompute') {
      return next(e)
    }
    const since = sentAt
    sentAt = undefined

    const refuse = (why: string) => ({
      skip: `/${NAME} did not compact: ${why}. The context is unchanged; /compact compacts anyway.`,
    })
    // A check that fails must not let the compaction through: a hook that
    // throws is skipped by the engine, which would then compact unjudged.
    try {
      const report = flushReport(e.messages)
      if (!report) return refuse('the flush did not end with a FLUSHED line')
      if (!report.isFlushed) {
        return refuse(`the flush wrote nothing (${report.detail || 'no reason given'})`)
      }

      const named = report.detail.replace(/^["'`]+|["'`]+$/g, '')
      if (!named) return refuse('the FLUSHED line names no file')
      const path = named.startsWith('/') ? named : `${await $.session.cwd()}/${named}`
      const stat = await $.fs.stat(path).catch(() => undefined)
      if (!stat || stat.kind !== 'file') return refuse(`${path} is not a readable file`)
      if (stat.mtimeMs < since - MTIME_SLACK_MS) {
        return refuse(`${path} was not written after the command was sent`)
      }
    } catch (err) {
      return refuse(`the check itself failed (${String(err)})`)
    }

    return next(e)
  })
}
