# owed/release-readiness/t4/24 — OpenCode gets a broken config and Hermes's setup fails from a recipe without a model

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-12-28 — the review of PR #1158

## The gap

The app stores no model when a recipe's Model field is cleared (its placeholder says "harness default"). The launch then
sets no `OPENAI_MODEL`, and two setups (`crates/proxenos-recipes/src/defaults.rs`) use the variable anyway:

- **OpenCode** gets the default model `proxenos/` and one model with an empty name.
- **Hermes** gets no new config: its program reads the variable without a fallback and ends with an error, and the setup
  ends with it.

## Bounds

- Read in the source, not run. Not known: what OpenCode does with such a config.
- The built-in recipes name a model, so this needs a recipe whose model somebody cleared.
- Pi had the same gap. Since PR #1158 its setup writes no empty entry and declares only what the endpoint lists. When
  the endpoint does not answer or lists nothing, that is no model, and the list of an earlier launch is lost. The next
  launch with an answer writes it again. Not known: what Pi starts on until then.

## Candidate fix

Open question: should a launch refuse such a recipe, or take the alias `proxenos/default`? Either one is new behaviour
and needs a decision first. For Pi there is a third way: keep a list that is already there.
