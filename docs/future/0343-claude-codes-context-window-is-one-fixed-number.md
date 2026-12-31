# future/0343 — Claude Code's context window is one fixed number in the recipe

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. A user whose model has another window has to know that and change the number. The operator
> asked for the item on 2026-12-29.
> **Related:** `docs/architecture/harness-recipes.md` ("Claude Code's context window", and Hermes's fixed
> `context_length`), [future/0115](0115-model-listing-metadata-for-client-side-selection.md) (what each engine says about
> a model's window)

## The gap

The built-in Claude Code recipe sets `CLAUDE_CODE_MAX_CONTEXT_TOKENS` to `131072`, because Claude Code assumes a window of
1,000,000 tokens for a model name that it does not know. One number for every model is a poor experience:

- **Too high for a smaller model:** the conversation outgrows the model before Claude Code compacts it.
- **Too low for a larger one:** Claude Code compacts earlier than it must, and the user does not see why.
- **It does not follow the model:** the number stays when the user picks another model, and `proxenos/default` can move to
  another model during a session.
- **Stored recipes do not change:** their owners have to add the entry themselves.

The right window does not cure one refusal: oMLX also refuses a prompt when the Mac is short of memory.

## Candidate fix

The recipe editor compares the number with the window that proxd already knows for the model and says when they differ.
The user decides; nothing is set out of sight.

## What a design has to settle

- Which model it compares with when the recipe names an alias: `proxenos/default` can reach every pool
  that is not hosted.
- What it says when an engine gives no window, and for LM Studio, whose list gives the model's largest window and not
  the loaded one's.
- Whether Hermes's `context_length` gets the same hint. It stands in the setup script, not in an entry of its own.
- The hint's words and its look are shown to the operator before it is built.

Filling the number in at launch was looked at and is not proposed: the user would not see it, and it could change from
one launch to the next.
