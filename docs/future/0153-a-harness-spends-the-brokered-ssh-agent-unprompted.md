# future/0153 — A harness spends the brokered SSH agent unprompted

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking; the grant bounds every signature and each one is
> audited. With `--agent-brokering`, any process in the guest may ask the
> brokered agent for a signature, and the broker cannot tell an operator's
> `git push` from a harness's background job: attribution is the listener's,
> never the process's (invariants.md §Sandboxing). Observed 2026-09-25 in the
> subscription dev sandbox: right after `/login`, Claude Code 2.1.282 cloned
> its plugin marketplace (`anthropics/claude-plugins-official`, 3.3 MB) over
> `git@github.com`, and the broker served two `userauth` signatures under
> `ssh-signing-mac-dev-github-2` at posture `on` with no operator action.
> **Trigger:** a recipe that should push from a sandbox (the daily
> `claude-code-subscription` recipe runs without brokering until one exists),
> or the design of ADR 0034's screenless runtime-approval tier.
> **Related:** [ADR 0034](../decisions/0034-runtime-human-approval.md),
> [future/0063](0063-yubikey-recovery-signer-track.md),
> [future/0150](0150-grant-denied-rows-carry-no-actor-sandbox.md),
> `docs/architecture/harness-recipes.md` §`claude-code-subscription`,
> `docs/prds/gortyn/README.md` (the live factor channel candidate).

## What bounded it

The signing key K is a deploy key for one scratch repository (GitHub answered
"Hi proxenos-systems/agent-door-scratch!"). It reads public repositories and
writes only that one, so the unprompted signatures cost nothing here. They
show the shape, though: a harness spends whatever the sandbox holds, on its
own schedule, and prompt injection from content the harness reads takes the
same path.

## Three layers, each bounding a different thing

1. **The grant** (Proxenos): which key signs, to which destination host keys,
   as which user, until when. It cannot see git refs.
2. **The forge** (GitHub): what the key may do to refs. A per-repo deploy key
   and a ruleset on the default branch (require a pull request, block
   force-push and deletion) turn "push" into "open a branch". An SSH key can
   never delete a repository. Opening a pull request is an API call with a
   token, not an SSH act, so it is a separate custody question.
3. **The human at use time**: ADR 0034's screenless tier. The grant format
   already carries the slot: a record with `human_in_loop` set is withheld
   today and denies `prompt_unavailable`. With a touch surface, a signature is
   a consumption of a phone-signed, budgeted allowance (decision 3), and touch
   alone is the right scope for a sandbox on the seat the operator sits at
   (decision 6). The touch tier needs no live channel: the phone signs the
   allowance through the file ceremony and the touch happens locally, so it
   can be scoped ahead of the standing-egress live channel.

## Open questions for that design

- **Granularity.** Git over SSH signs once per connection (the marketplace
  clone made two). Per-signature touch suits a push. A "touch once, N
  signatures for M minutes" window would be a counted budget with a time
  scope, and it meets the broker's "no idle deadline" decision.
- **What the touch confirms.** ADR 0034's residual applies: a touch confirms
  that the operator was asked, not what. An unprompted background request
  becomes a visible, refusable prompt, and an unanswered one a typed denial,
  but the prompt text is rendered by proxd.
- **A zero-code interim.** A FIDO2 `ed25519-sk` GitHub key with touch required
  makes every brokered signature need a touch today. It is not grant-aware or
  audited as a factor, the touch carries no context about which sandbox
  asked, and the broker has never been run with `sk-` key types.

This item is also demand evidence for the live factor channel's entry gate
("the standing-grant workflow demonstrably failing the operator").
