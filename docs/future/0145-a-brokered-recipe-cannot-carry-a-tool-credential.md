# future/0145 — A brokered recipe cannot carry a tool credential (a `gh` token, a messaging-gateway token)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. A brokered recipe takes no credential — the
> normative rule, with exactly one scoped exception, the interactive-broker
> recipe's API key for Claude Code's startup gate (`future/0030`). That rule
> is about INFERENCE: the endpoint strips client auth at ingress, so a key in
> the guest would be pointless exposure. It also blocks every credential a
> harness's TOOLS need: a `gh` token for GitHub's API, Hermes's messaging
> gateway tokens (Telegram, Discord, Slack, WhatsApp, Signal). Today the only
> paths are an operator typing the token into the guest, where it lands in
> the harness folder in plaintext, or not having the feature.
> **Trigger:** the dev-sandbox runbook needing `gh` (PR work from a sandbox),
> or a Hermes deployment wanting its gateway.
> **Related:** [future/0030](0030-terminal-pane-broker-env.md)
> (the one exception), [future/0110](0110-ssh-certificates-user-and-host.md),
> `docs/architecture/invariants.md` §Credentials, `harness-recipes.md` §Hermes
> Agent.

## What the demo showed

Hermes stores gateway tokens in `$HERMES_HOME/.env` and `auth.json`, both
under `/harness`, on the host disk. `gh` stores its token in
`~/.config/gh/hosts.yml`, the same folder. Neither ever passes through
Proxenos, so the credential broker's properties — custody in the platform
store, a launch-issued handle, `handle.used` audit, rotation — do not apply,
and the token outlives the sandbox in a plaintext file.

## The shape of an answer

A second scoped exception would be the smallest change: a brokered recipe may
carry credentials whose **destination is an egress host the recipe declares**,
never an inference host (the negative guard in
`harness_egress_policy_is_a_closed_setup_only_allowlist` stays). The key
reaches the guest as the interactive-broker key does — post-handshake
`CredentialEnv`, never the OCI env or the command line.

Open questions:

- Is an env variable the right delivery for a tool that reads a file
  (`gh`, Hermes's `.env`)? A file delivered onto the guest tmpfs may fit
  better.
- Should the grant plane gate each use (an `api-token` class, like
  `ssh-signing` gates each signature), or is launch-time issuance enough?
- GitHub fine-grained tokens can be scoped per repository; is the right
  default one token per recipe?

This needs its own decision on the credentials invariants before any build.

## 2026-10-04: four sessions of daily use needed none (hermes-daily)

The trigger did not fire. Hermes searched GitHub's API unauthenticated (11
queries, no rate-limit hit), cloned public repos, and committed in the guest
under an operator identity in `/harness/.gitconfig`; the push and the PR
(panoptest#9) were done from the host after review
(`docs/prds/gortyn/results/hermes-daily.md` §S3). A sandbox that opens its
own PRs would need this item.
