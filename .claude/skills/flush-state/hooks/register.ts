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
// WHEN THE FLUSH STARTED.  The flush turn's `turn.start` text is the
// `/flush-state` command row, tag included (measured), so each send records
// the start of its own flush turn.  A send whose flush start was never
// recorded (the hook failed or never ran) is refused: the file is never
// judged against some other turn's start.  The command row's format is not
// documented: a Claude Code update that changed it would refuse every send
// (safely: the context stays), with a skip line that names that cause, so the
// first /flushcompact after an update is the check.
//
// LOADING.  Claude Code loads a hooks module it finds in a project skill
// folder by itself (`flush-compact@skills-dir` in the debug log), so this
// needs no install and no launch flag: it sits beside the skill it runs.
// Observed 2026-12-05: /flushcompact ran in three trusted repository tabs,
// one of them started after Claude Code 2.1.337 was installed (no in-process
// version read); a fresh scratch folder's debug log showed no flush-compact
// load line (one interactive launch, three headless runs), while
// `--plugin-dir <this folder>` loaded it inline (run 16).
//
// MEASURED on Claude Code 2.1.327, 2026-11-17, in scratch projects: typed
// mid-turn, the two commands ran back to back when the turn ended, and 16
// tasks sent by another session meanwhile were each handled exactly once (one
// arrived during the flush, two during the compaction); typed into an idle
// session, the flush ran at once and the compaction followed it.
//
// AUTO-COMPACTION (opt-in: CC_FLUSH_BEFORE_AUTOCOMPACT=1 in the session's
// environment, read once at session start; unset, any other value or a
// broken read leaves every path as above, and no line of this chain runs).
// It is meant for 1M-context models, with an auto-compact window below
// CEILING_FRACTION of the context: at a whole-window setting every attempt
// reads at or above the ceiling, so the chain is inert and the session
// compacts as without it.  An auto-compaction can drop a
// state-keeping session's context before it wrote its state block.  In an
// opted-in session, a proactive auto-compaction on the main loop is skipped
// once and the same two commands as a /flushcompact send are queued, so the
// queued compaction runs after the flush, through the guard above.  Claude
// Code tries the skipped compaction again before every later model request,
// in-turn too (measured), so while that flush is pending every attempt is
// skipped, and the pending state ends on one of:
//   - its queued compaction is judged (the flush accepted, or refused);
//   - the context reaches CEILING_FRACTION of the window: the attempt goes
//     ahead, and the queued compaction, when it comes, is skipped (the
//     conversation already compacted);
//   - any other compaction goes ahead on the main loop in between (a typed
//     /compact or /flushcompact, or a trigger this module does not know): the
//     same;
//   - MAX_TURNS_WAITING other main-loop turns start first (the first start
//     of its own flush turn starts the count again): the pending state ends,
//     and should the pair run after all, the guard judges it, until a
//     compaction goes ahead, after which its compaction is skipped too;
//   - its queued /compact fails to queue;
//   - the session starts again and the variable still reads 1: the queued
//     compaction is skipped.
// When an auto pair's queued compaction is accepted and goes ahead, the
// module submits ONE prompt (WAKE_PROMPT): a message that arrived during the
// flush turn is only recorded in the block, and nothing else would wake the
// session to act on it.  A typed /flushcompact submits none: there the
// operator says what comes next.
// At most MAX_FLUSHES flushes are queued per compaction; then it goes ahead
// without one.  Unreadable usage or any error lets the compaction go ahead.
// CEILING_FRACTION's bound, plainly: a turn that never ends grows to 85% of
// the context, no worse than today's whole-window pin; the saving comes when
// turns end.  Subagent compactions are passed as they come.  An opted-in
// session runs no background precompute (trigger `precompute`, interactive
// only: a precomputed summary could stand in for the compaction this chain
// decides), so its compaction takes the summary call's time when it runs.
//
// AN ATTEMPT THAT DID NOT GROW goes ahead.  Claude Code's recovery from a
// request that failed for size reaches this module as the same trigger
// `auto` (read from the 2.1.337 binary), and a plugin skip, unlike a
// PreCompact block, is not overridden there.  So an auto attempt whose usage
// is not above the module's last auto skip in this main-loop turn goes ahead;
// each main-loop turn start forgets that skip, because an interrupt (Esc)
// or an errored request also leaves usage unchanged and then ends the turn.
// CITED, unmeasured: the size recovery runs in the turn whose request failed
// (the binary's reactive path sits inside the query loop).  ASSUMED: a retry
// after a failed request reads unchanged usage (no request went out), and an
// errored request is retried below the compaction check or ends the turn;
// residual: an errored request retried in-turn through the compaction check
// would let the compaction go ahead without a flush.  Measured beside it: in the lab, no two consecutive main-loop
// auto attempts read equal usage, and the smallest growth between them was
// 193 tokens (runs B2 and cap); a refused queued compaction and the next
// turn's attempt read equal usage, which is why the comparison is with the
// last auto skip only.  If the assumption fails, the two-flush cap ends it
// after failed turns; the reach is one step adding over 15% of the context.
//
// RESIDUALS, not changed in code:
//   - a size recovery with no pair pending, the context below the threshold
//     and one step that passes the whole window (at a 400k window on a 1M
//     context, one step adding 600k tokens): CITED from the 2.1.337 binary,
//     unmeasured (the lab never reached it), its attempt queues a flush and
//     is skipped, and the request fails;
//   - a message that runs between the flush turn and its queued compaction
//     makes the guard refuse (that turn is not in the flush's block), and the
//     next attempt flushes again; two such in one cycle reach MAX_FLUSHES,
//     and the next attempt compacts without a flush, as without this chain;
//   - MAX_TURNS_WAITING or more main-loop turns that start before the pair's
//     flush turn leave it stale; an attempt during that flush then queues a
//     second flush, which the first one's compaction supersedes: one wasted
//     flush turn, never a second compaction;
//   - a /compact typed with this module's literal tag (`[flushcompact N]`) is
//     taken for the module's own and refused, never compacted twice.
//
// MEASURED on Claude Code 2.1.337, 2026-12-05, headless (`claude -p`, Haiku,
// `--autocompact 100k`) in a scratch project, the lab copy of this logic
// loaded with --plugin-dir (an untrusted folder adopts no @skills-dir plugin):
//   - W1/W2: the launch's --autocompact beats the user's per-model pin
//     (effective window = the value less 20k);
//   - W2: an auto-compaction fires mid-turn, between a tool result and the
//     next request;
//   - AB1: a blocked one is tried again before every later request and at each
//     turn start (15 blocks, no override); `session.compact` sees it as
//     trigger `auto` with no agentId;
//   - B2: the skip runs no core ("core never ran"); the queued flush and
//     compaction ran after the turn; the compaction came as trigger `manual`;
//     a message sent during the flush turn joined that turn, its last line was
//     lost, the guard refused, and the next turn's flush compacted;
//   - g: a subagent's compactions carry its agentId and are passed;
//   - cap: two flushes that wrote nothing, then the compaction went ahead;
//   - ceiling: the attempt at the ceiling went ahead mid-turn;
//   - inert: with the variable unset, compactions as without this module;
//   - run 18 (headless, a lab copy with the wake prompt): after the accepted
//     compaction, SessionStart `compact`, PostCompact, then the submitted
//     prompt ran once, and the session answered the message its flush had
//     recorded as arrived and not handled.
// Interactive, in scratch tabs on Claude Code 2.1.337 (Haiku, `--autocompact
// 100k`, the module loaded inline with --plugin-dir, never from the skills
// folder; no background precompute was seen in any):
//   - the first check: the chain skipped, flushed and compacted as above; a
//     cross-session message that reached the flush turn was recorded and,
//     with no wake prompt then, never answered: hence WAKE_PROMPT;
//   - at 696de6fe: a message that reached the flush turn was recorded, and
//     after the compaction the one wake prompt ran and the session answered
//     it;
//   - at ba2685da: a message that arrived after the flush turn's last request
//     ran as its own turn before the queued compaction; the guard refused, the
//     next attempt flushed again and compacted, and the one wake prompt ran.
// Headless runs stand in for an interactive tab where no check above covers
// a path.

import type { Register } from 'claude-code'

import { autoCompactDecision, isOptedIn, isWaitedOut, notWrittenWhy, reportedPath } from './guard'

const NAME = 'flushcompact'

// Submitted once after an auto pair's accepted compaction (AUTO-COMPACTION).
const WAKE_PROMPT =
  'From the flush-compact module, not the operator: this conversation was just compacted after an ' +
  'automatic state flush. Re-read your newest pre-compact block and handle, as your kickoff says, every ' +
  'message it records as arrived and not handled. If it records none, answer in one line and stop.'

// Long enough for the `command.run` hook to have returned; nothing else
// depends on its size.
const QUEUE_DELAY_MS = 50

const TAG = /^\[flushcompact (\d+)\] ?/

// The flush's command row as a turn's text: the skill's name, then its args.
const FLUSH_ROW = /<command-name>\/flush-state<\/command-name>\s*<command-args>\[flushcompact (\d+)\]/

export const register: Register = on => {
  // The sends whose compaction has not been decided, each with the time its
  // flush turn started once that turn has begun.
  const sends = new Map<string, number | undefined>()
  let lastSend = 0
  // AUTO-COMPACTION.  `isOptedInHere` is read once, at session start; with it
  // false no line below that reads it does anything.  `autoPairs` holds each
  // pair the auto path queued, by send, until its queued compaction arrives
  // or fails to queue (only a pair that never runs leaves an entry), in one
  // of three states: `pending` (at most one: the flush the chain waits for,
  // with the main-loop turns started since, other than the first start of
  // its flush turn),
  // `stale` (waited out: judged if it runs before the next compaction) or
  // `superseded` (a compaction went ahead since it was queued: its queued
  // compaction is skipped).  Every transition is one write to it.  A send the
  // user typed never enters it, so a typed /flushcompact is never skipped for
  // it.  The cycle's counts beside it: the flushes queued for the compaction
  // now due, and the usage at the module's last auto skip in this main-loop
  // turn.
  type AutoPair = { state: 'pending'; turnsWaiting: number } | { state: 'stale' } | { state: 'superseded' }
  let isOptedInHere = false
  const autoPairs = new Map<string, AutoPair>()
  let flushes = 0
  let lastSkippedTokens: number | undefined
  const pendingSend = (): string | undefined => {
    for (const [send, pair] of autoPairs) if (pair.state === 'pending') return send

    return undefined
  }
  // A compaction went ahead: every pending or waited-out pair's queued
  // compaction is no longer wanted, and the next auto-compaction starts a new
  // cycle.
  const compacted = () => {
    for (const [send, pair] of autoPairs) if (pair.state !== 'superseded') autoPairs.set(send, { state: 'superseded' })
    flushes = 0
    lastSkippedTokens = undefined
  }

  on('session.start', async ($, e, next) => {
    await $.command.register({
      name: NAME,
      description: 'Flush state to disk (/flush-state), then compact if it was written',
      argumentHint: '[extra compact instructions]',
      // Runs when typed, mid-turn included, so the two commands join the queue
      // then and not after whatever else arrives before the turn ends.
      immediate: true,
    })
    // A broken read leaves the chain off: every path as without it.
    try {
      isOptedInHere = isOptedIn(await $.env.get('CC_FLUSH_BEFORE_AUTOCOMPACT'))
    } catch {
      isOptedInHere = false
    }
    // A new session: a pair still queued from before must not compact it.
    if (isOptedInHere) compacted()

    return next(e)
  })

  on('turn.start', async ($, e, next) => {
    const send = FLUSH_ROW.exec(e.text)?.[1]
    // Only the first start of a pending send's flush, on the main loop.
    const isFirstFlushStart = e.agentId === undefined && send !== undefined && sends.has(send) && sends.get(send) === undefined
    if (isFirstFlushStart) {
      sends.set(send, await $.clock.now())
    }
    if (isOptedInHere && e.agentId === undefined) {
      // The no-growth rule holds inside one turn only.
      lastSkippedTokens = undefined
      // The first start of the pending pair's own flush turn starts its count
      // again; any other main-loop turn counts, a repeated start of that flush
      // row included, and after MAX_TURNS_WAITING the pair is stale.
      const pending = pendingSend()
      const pair = pending === undefined ? undefined : autoPairs.get(pending)
      if (pending !== undefined && pair?.state === 'pending') {
        if (send === pending && isFirstFlushStart) {
          autoPairs.set(pending, { state: 'pending', turnsWaiting: 0 })
        } else {
          const turnsWaiting = pair.turnsWaiting + 1
          autoPairs.set(pending, isWaitedOut(turnsWaiting) ? { state: 'stale' } : { state: 'pending', turnsWaiting })
        }
      }
    }

    return next(e)
  })

  on('command.run', { command: NAME }, ($, e) => {
    const send = String(++lastSend)
    const tag = `[flushcompact ${send}]`
    sends.set(send, undefined)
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
    if (!tagged) {
      if (!isOptedInHere || e.agentId !== undefined) return next(e)
      // A background precompute could later stand in for the auto-compaction
      // this chain decides, so an opted-in session runs none; nothing changes.
      if (e.trigger === 'precompute') return { skip: `/${NAME}: no background precompute in a session that flushes before auto-compaction` }
      // Any other compaction that goes ahead on the main loop (a typed /compact,
      // or a trigger this module does not know) ends the cycle as an auto one.
      if (e.trigger !== 'auto') {
        const result = await next(e)
        if (!result?.skip) compacted()

        return result
      }
      // Any failure here lets the compaction go ahead.
      try {
        const usage = await $.session.usage().catch(() => undefined)
        const tokens = usage?.context?.tokens
        const decision = autoCompactDecision({
          tokens,
          window: usage?.context?.window,
          isPending: pendingSend() !== undefined,
          flushes,
          lastSkippedTokens,
        })
        if (decision.act === 'wait') {
          lastSkippedTokens = tokens
          return { skip: `/${NAME}: auto-compaction waits for the queued state flush` }
        }
        if (decision.act === 'queue') {
          const send = String(++lastSend)
          const tag = `[flushcompact ${send}]`
          sends.set(send, undefined)
          autoPairs.set(send, { state: 'pending', turnsWaiting: 0 })
          flushes += 1
          lastSkippedTokens = tokens
          $.clock.after(QUEUE_DELAY_MS, () => {
            void $.command.run({ command: 'flush-state', args: tag }).catch(err => {
              void $.ui.toast(`/${NAME}: /flush-state did not run (${String(err)})`)
            })
            void $.command.run({ command: 'compact', args: tag }).catch(err => {
              sends.delete(send)
              autoPairs.delete(send)
              void $.ui.toast(`/${NAME}: /compact did not run (${String(err)})`)
            })
          })

          return { skip: `/${NAME}: auto-compaction waits for a state flush (/flush-state, then /compact)` }
        }
      } catch {
        // fall through: fail open
      }
      const result = await next(e)
      if (!result?.skip) compacted()

      return result
    }
    const send = tagged[1] ?? ''
    const tag = tagged[0].trim()
    const flushStartedAt = sends.get(send)
    const isKnown = sends.delete(send)
    const refuse = (why: string) => ({
      skip: `/${NAME} did not compact: ${why}. The context is unchanged; /compact compacts anyway.`,
    })
    // An auto pair's entry ends here, whatever the guard decides below.
    const pair = isOptedInHere ? autoPairs.get(send) : undefined
    if (pair !== undefined) {
      autoPairs.delete(send)
      if (pair.state === 'superseded') return refuse('the conversation already compacted since this flush was queued')
    }

    // A check that fails must not let the compaction through: a hook that
    // throws is skipped by the engine, which would then compact unjudged.
    try {
      if (!isKnown) return refuse('it lost track of its flush (the module reloaded)')
      // This send's flush row, then the last reply after it.
      const flushAt = e.messages.findLastIndex(
        message => message.role === 'user' && message.text.includes(tag),
      )
      // No row carrying the tag, or no recorded start for the flush turn: the
      // flush did not run, or the undocumented command row changed shape (an
      // update that drops the tag from the rendered row misses both).  One
      // line names both, so the format case is recognisable either way.
      if (flushAt < 0 || flushStartedAt === undefined) {
        return refuse(
          'its flush turn was not found: the flush did not run, or, if every /flushcompact says this after a ' +
            'Claude Code update, the command row format changed (see FLUSH_ROW in ' +
            '.claude/skills/flush-state/hooks/register.ts)',
        )
      }
      const reply = e.messages
        .slice(flushAt + 1)
        .reverse()
        .find(message => message.role === 'assistant' && message.text.trim() !== '')
      const { path, why } = reportedPath(reply?.text ?? '')
      if (path === undefined) return refuse(why)
      // A relative path is the engine's to resolve, against the working directory.
      const stat = await $.fs.stat(path).catch(() => undefined)
      const notWritten = notWrittenWhy(path, stat, flushStartedAt)
      if (notWritten) return refuse(notWritten)
    } catch (err) {
      return refuse(`the check itself failed (${String(err)})`)
    }
    const instructions = (e.instructions ?? '').replace(TAG, '')
    const forward = { ...e, instructions: instructions || undefined }
    if (!isOptedInHere) return next(forward)
    const result = await next(forward)
    if (!result?.skip) {
      compacted()
      if (pair !== undefined) {
        $.clock.after(QUEUE_DELAY_MS, () => {
          void $.prompt.submit({ text: WAKE_PROMPT }).catch(err => {
            void $.ui.toast(`/${NAME}: the wake prompt did not run (${String(err)})`)
          })
        })
      }
    }

    return result
  })
}
