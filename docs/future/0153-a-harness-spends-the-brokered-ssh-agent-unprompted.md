# future/0153 — A harness spends the brokered SSH agent unprompted

> **Status:** Resolved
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
> **Resolved:** gortyn/phase-6 (2026-10-07) — the screenless tier shipped (ADR 0034 Accepted): a
> `prompt` recipe's signs under an allowance raise a Touch ID sheet the operator can refuse. What
> remains is by design (attribution is the listener's; a standing grant spends without asking) or
> tracked elsewhere (0170, 0171, 0208). See the note at the end.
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

## gortyn/phase-6 (2026-10-07): the screenless tier shipped

ADR 0034 is Accepted. A recipe whose agent approval setting is `prompt` raises a Touch ID sheet on
mac-dev for each sign under an allowance: unanswered is `approval_timeout`, declined is
`approval_declined`, no factor is `prompt_unavailable`. So what this entry recorded, a harness's
background clone spending the agent silently, now raises a sheet the operator can refuse.

Measured at the gortyn/6.5 flagship (arm 9, 2026-10-06; `results/M6.5-real-fleet.md`):
- a scripted session of 8 logins raised 8 sheets with every login under the allowance, and 2
  (its pushes) with the split-key setup, whose 6 fetch-class logins a standing read-only key
  served ([`0171`](0171-a-recipe-cannot-set-up-one-touch-per-push.md));
- a real `claude -p` session under the setup made 4 logins: its 2 pushes raised 2 sheets, its 2
  fetch-class logins none;
- with connection sharing on, a second push over the open connection raised no sheet: the
  documented limit (R2-Q09).

The open questions above, answered: the granularity is one signature, which is one ssh login
(the PRD's decision 3); the sheet names the destination, user, sandbox, recipe and key, never the
repository ([`0208`](0208-the-approval-sheet-cannot-name-the-git-repository.md)); the FIDO2
interim stays an operator option (the PRD's §Considered alternatives). A standing grant still
spends without asking, by design.
