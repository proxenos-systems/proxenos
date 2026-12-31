# owed/release-readiness/t4/21 — Pi and OpenCode answer when opened from the app

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (operator, 2026-12-28).
> **Filed:** 2026-12-28 — the terminal tests of 2026-12-28 on a Mac; gate set by the operator
> **Fixed:** PR #1158 (2026-12-28) — shipped
> crates/proxenos-recipes/src/defaults.rs::opencode_broker_recipe; deviation OpenCode has not been opened from the
> app on a Mac, and neither agent from the app on Windows; pin
> proxenos-recipes::the_default_model_is_one_the_setup_declares; run
> 20261229-030539Z-8811-000000 MET 0/1; applies when a recipe is seeded or registered after the change

## The gap

A person who launches the built-in `pi` or `opencode` recipe and types a question gets no answer. Both agents start on
an OpenAI model, although the setup declares only ours: the placeholder in `OPENAI_API_KEY` makes OpenAI count as signed
in. Pi 0.80.2 calls api.openai.com, which the sandbox refuses, and says "Connection error". OpenCode 1.17.11 sends
`POST /v1/responses` to our endpoint, which has no such path, and says "Not Found". The live tests did not see it,
because they named provider and model on the command line.

## Bounds

- The fault was seen in a terminal in a new sandbox on macOS, one local model. It was not looked for on Linux or
  Windows; the setup is the same.
- On Windows the three built-in recipes are run with `owed/release-readiness/t9/179`, before the first published Windows
  build.
- With the provider and model named on the command line, both agents answer (the live tests).
- Recipes that are already stored keep their text, so the change below reaches new installs and new registrations only.
- With the fix, opened from the app by a person, 2026-12-29, newly seeded recipes, a local model: on Ubuntu 26.04 both
  agents answered and wrote a file (by its full path, since this was before `t4/22`'s fix); on a Mac Pi 1.10.0 answered
  in `/workspace`, and wrote and read a file there.
- Nobody has seen OpenCode opened from the app on a Mac. In a macOS sandbox without the app, the recipe's OpenCode 2.5.1
  answered in ten of ten runs without a model on the command line.

## Candidate fix

The setups name our model as the default, and the live tests lose their flags. This item closes only by a test from the
app itself: launch each recipe there, type one question, and get an answer from a local model. The recipes in that
test are newly seeded or newly registered ones; a recipe stored before the change still has the fault.

Closed on 2026-12-30 with less than that, by the operator's decision (rr-operator-3597): OpenCode was not opened from the
app on a Mac, and neither agent from the app on Windows, where there is no desktop app yet
(`owed/release-readiness/t9/179` runs the recipes there). One live test still names provider and model on the command
line, Pi against vLLM on Linux (`drive_live_pi_broker_vllm`), so it would not see this fault.

The check with several tool calls in a row (`docs/architecture/harness-recipes.md`, OpenCode) was run again with the
shipped OpenCode version, 2.5.1, on 2026-12-29, on macOS with one local model: ten runs, all right. The model's
effective window (that check's point 6) was not measured.

Two planted faults, each caught (MET), passed/failed: OpenCode without a default model, `20261229-030539Z-8811-000000`
0/1; Pi's settings name one model again, `20261229-030609Z-14390-000000` 0/4.
