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
