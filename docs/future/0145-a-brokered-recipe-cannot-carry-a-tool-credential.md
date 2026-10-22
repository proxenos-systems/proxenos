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
> the harness folder in plaintext (on Firecracker and HCS since 2026-10-20,
> the recipe's harness image), or not having the feature.
> **Trigger:** the dev-sandbox runbook needing `gh` (PR work from a sandbox),
> or a Hermes deployment wanting its gateway.
> **Related:** [future/0030](0030-terminal-pane-broker-env.md)
> (the one exception), [future/0110](0110-ssh-certificates-user-and-host.md),
> `docs/architecture/invariants.md` §Credentials, `harness-recipes.md` §Hermes
> Agent, [future/0256](0256-an-unmodified-cli-in-a-sandbox-cannot-use-a-brokered-credential.md)
> (the HTTP-API half's direction since 2026-10-13),
> [future/0257](0257-a-sandboxed-harness-has-no-typed-tool-that-can-use-a-brokered-credential.md)
> (typed tools).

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

## 2026-10-13: the direction is a daemon-side attach point, not in-guest delivery

The operator's direction: a tool credential never reaches the guest.
[future/0256](0256-an-unmodified-cli-in-a-sandbox-cannot-use-a-brokered-credential.md)
records the proposed answer: one daemon-side attach point, reached by a credentialed
reverse-proxy door and (a normative change, still to be ruled) by selective
TLS termination on the egress channel.
[future/0257](0257-a-sandboxed-harness-has-no-typed-tool-that-can-use-a-brokered-credential.md)
records the typed-tool surface on top of it.

0256 answers this item's HTTP-API half only: a `gh` token, or any credential
that rides a request header to a declared API host. For that half, "The shape
of an answer" above, a second scoped exception that delivers the key into the
guest by `CredentialEnv`, is superseded as the direction. Its text stays as
the record of what was first proposed. Its open questions carry over as
follows:

- **Env or file delivery** no longer arises, because the guest holds only a
  placeholder.
- **The grant-plane `api-token` question** becomes 0256's "ask" rule.
- **Per-repository scoping** becomes 0256's per-sandbox down-scoped upstream
  credential.

The messaging-gateway half stays OPEN here, with no direction yet. Telegram
carries its bot token in the URL path (`/bot<token>/…`), which a header-attach
model does not cover (0256 lists path substitution as an open ruling).
Slack's Socket Mode and Discord's Gateway hold long-lived WebSockets, where a
per-request "ask" does not fit. Signal, one of the gateways listed above, may
not carry its credential as a per-request HTTP header at all, and WhatsApp's
transport under Hermes is not classified either (neither checked). This half
has no settled shape. The original shape above is not its direction either:
it delivers the token into the guest, which the operator's direction above
(a tool credential never reaches the guest) rules out for both halves, so
reviving it for the gateways would need that direction revisited first.
