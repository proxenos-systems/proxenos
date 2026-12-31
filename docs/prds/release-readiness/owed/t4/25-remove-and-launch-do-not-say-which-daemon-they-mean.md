# owed/release-readiness/t4/25 — Remove and Launch in the app do not say which daemon they mean

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-30 — found while curing a finding of the review of PR #1192

## The gap

This concerns one person who runs two daemons, each with a state folder of its own
([future/0020](../../../../future/0020-stale-socket-steal-liveness.md) has another gap of theirs).

`recipe_remove` and `recipe_launch_submit` (`app/src-tauri/src/recipes.rs`) act on the daemon that the app is connected
to when they arrive. The built-in recipes have the same id on every daemon (`crates/proxenos-recipes/src/defaults.rs`).
So a click that was meant for one daemon can remove or launch the recipe of the same id on the next one. A save and the
Enabled box name their session, and the app core refuses another one.

## Bounds

- Read in the code, not tried.
- Since PR #1192 the page closes its Remove and Launch dialogs when the connection changes. What is left is a change
  between the click and the moment when the app core handles it.
- A recipe that a person made has an id of its own, so this does not touch it.
- With one daemon it cannot happen.

## Candidate fix

Both commands get the session they were meant for and refuse another one, as a save does. The test: a session that is not
the connected one is refused before anything is removed or launched.
