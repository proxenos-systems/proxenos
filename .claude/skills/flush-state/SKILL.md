---
name: flush-state
description: Write this session's pre-compact state block to disk now, ahead of a queued /compact (operator-run, usually through /flushcompact, which queues both; pairs with .claude/hooks/compact-handoff.py).
disable-model-invocation: true
---
The operator has queued a `/compact` right behind this command. Flush your state to
disk now, and do nothing else in this turn. An argument like `[flushcompact 3]` is
`/flushcompact`'s tag for the compaction it queued: ignore it.

1. **Write the pre-compact block your kickoff defines**, in the file it names (the
   coordinator's `STATE BEFORE COMPACT` block in its ledger, the arbiter's next
   `STATE NOTE ADDENDUM`, a builder's `RESUME HERE` block in its state file). Date it
   from `date`. If your kickoff names no block and no state file, or forbids the write
   this needs, write nothing and go to step 5: where your state goes is the operator's
   call.
2. **The block holds what the disk does not already have:** messages received and not
   yet acted on or relayed (sender, what each asks); what you sent that still awaits an
   answer, and from whom; steps in progress and what each waits on; anything armed or
   held (a watch, a lock or token, a hold, a deadline); questions put to the operator and
   still unanswered; which operator words were first-hand in your tab.
3. **Re-read every sha and hash from disk or git before writing it.** Never copy one
   from memory.
4. **A message that arrives while you are flushing is not acted on.** Add it to the
   block as arrived and not handled, and keep going.
5. **End your turn with the block's heading, then exactly one last line**, alone on its
   line and unformatted:
   - `FLUSHED: <absolute path of the state file>` once the block is written (the full
     path, never starting with `~`), or
   - `NOT FLUSHED: <the reason>` if nothing was written.

   `/flushcompact` reads that line and checks the file: the compaction runs only after a
   `FLUSHED` line naming a file written in this turn, so never write `FLUSHED` for a
   block that is not on disk. Do not resume the earlier task: the compacted session
   re-reads the block.

This instruction covers this turn only. After the compaction, messages are handled as
your kickoff says.
