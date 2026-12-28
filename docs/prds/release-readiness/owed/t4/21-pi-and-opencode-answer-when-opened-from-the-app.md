# owed/release-readiness/t4/21 — Pi and OpenCode answer when opened from the app

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (operator, 2026-12-28).
> **Filed:** 2026-12-28 — the terminal tests of 2026-12-28 on a Mac; gate set by the operator

## The gap

A person who launches the built-in `pi` or `opencode` recipe and types a question gets no answer. Both agents start on
an OpenAI model, although the setup declares only ours: the placeholder in `OPENAI_API_KEY` makes OpenAI count as signed
in. Pi 0.80.2 calls api.openai.com, which the sandbox refuses, and says "Connection error". OpenCode 1.17.11 sends
`POST /v1/responses` to our endpoint, which has no such path, and says "Not Found". The live tests did not see it,
because they named provider and model on the command line.

## Bounds

- Seen in a terminal in a new sandbox on macOS, one local model. Not run on Linux or Windows; the setup is the same.
- On Windows the three built-in recipes are run with `owed/release-readiness/t9/179`, before the first published Windows
  build.
- With the provider and model named on the command line, both agents answer (the live tests).
- Recipes that are already stored keep their text, so the change below reaches new installs and new registrations only.

## Candidate fix

The setups name our model as the default, and the live tests lose their flags. This item closes only by a test from the
app itself: launch each recipe there, type one question, and get an answer from a local model. The recipes in that
test are newly seeded or newly registered ones; a recipe stored before the change still has the fault.

The check with several tool calls in a row (`docs/architecture/harness-recipes.md`, OpenCode) is run again with the
shipped OpenCode version before the first release; the recorded result is for 1.17.11.
