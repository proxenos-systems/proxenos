# future/0143 — `wall_time` force-stops a VM sandbox counted from create, not from idle

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. A VM-tier sandbox's `wall_time` limit is one
> timer started at create; when it fires the VM is force-stopped, whatever it
> is doing and whether or not anyone is attached. For a one-shot harness run
> that is the intended bound. For a dev sandbox an operator works in all day
> it is a hard cut-off mid-session, and the ceiling the app offers is 24 h.
> **Trigger:** the dev-sandbox runbook (`harness-recipes.md`
> §`claude-code-subscription`) in daily use, or a report of a session killed
> by its own limit.
> **Related:** [future/0073](0073-session-bound-network-policy-outlives-nothing.md)
> (the other lifetime a sandbox has), [future/0142](0142-recipe-authoring-is-split-and-each-save-discards-the-others-fields.md)
> (the app's fixed limit lists).

## As built

`wait_for_terminal` (`crates/proxenos-sandbox/src/backend/vm_supervisor_task.rs`)
races the VM's own exit against `tokio::time::sleep(wall_time)`; the sleep
winning is `Outcome::WallClock`, a force-stop. The recipe builders default to
4 h (`defaults.rs`); the app offers up to 24 h; `recipe register` has no
limit flag.

It is also, today, the only thing that ends a sandbox whose lifecycle
capability died with its session (future/0073): the Hermes demo's orphan
`a4ba40c3` stayed ACTIVE until its 24 h ran out.

## Options, none chosen

1. **An idle timer** beside the absolute one (no attach and no exec for N
   minutes), so a working session is not cut off and a forgotten one still
   ends.
2. **Extend on request**: a capability-gated "extend wall time" operation the
   app offers before the deadline. Needs a new IPC body.
3. **Warn before the cut**: an in-guest notice and an app notice some minutes
   ahead. Cheapest; keeps the semantics.

The absolute bound is a containment property (an autonomous agent cannot run
forever), so an option that removes it needs its own argument.

## Seen in daily use (hermes-daily S4, 2026-10-04)

A recipe saved with a 15-minute `wall_time` stopped its sandbox exactly 15:00
after create, with Hermes 287 mutants into a 1,938-mutant cargo-mutants run
(`docs/prds/gortyn/results/hermes-daily.md` §S4, event 2). The audit log was
honest: `sandbox.exec_failed reason=entrypoint_disconnected`, then
`sandbox.unexpected_termination termination_reason=wall_clock_exceeded`
(`hermes-daily-s4-events.txt`). The client was not: the launch CLI got
`code=internal message=internal error` and ran its next step on the dead
sandbox (future/0196). The same session's app-quit event left an idle VM that
only this limit bounded (future/0073). The unattended run used a 12 h
`wall_time` and finished in 5 h 20 min, so the absolute bound cost nothing
there; the operator chose each value per run in the app.
