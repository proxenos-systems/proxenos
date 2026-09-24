# future/0148 — The brokered base's `*.github.com:443` admits GitHub SSH on 443

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking a release; it is the one live exposure the Hermes
> demo found. Egress enforces host and port, never the protocol inside the
> tunnel (ADR 0037 decision 2), so the shared brokered base's `*.github.com`
> on 443 also admits `ssh.github.com:443` — GitHub's SSH-over-HTTPS-port
> endpoint, which presents github.com's host keys. On a seat whose grant set
> authorizes a key for GitHub userauth by those host keys (mac-dev's
> `ssh-signing-mac-dev-github-2`, seq 7 and 8), ANY sandbox launched with
> `--agent-brokering` from a recipe built on that base can sign in to GitHub
> as the operator without declaring `github.com:22`. The seeds set
> `agent_brokering: false`, so the exposure is the operator's registered
> copies with brokering on (the dogfood `claude-code` + `--agent-brokering`
> shape). `hermes` is fixed (`956a7d40`: `api.github.com` exact).
> **Trigger:** now — it is next after the Hermes demo merge. Any new
> `ssh-signing` grant for a host that also serves SSH on 443 widens it.
> **Related:** [ADR 0037](../decisions/0037-ssh-egress-rides-connect.md),
> [ADR 0031](../decisions/0031-agent-durable-principal.md) decision 2,
> [future/0093](0093-seeded-egress-allowlist.md) (the same allow-list, the
> opposite complaint: too few hosts), `.claude/hermes-demo/s2/FINDINGS.md`
> finding 1 (the probe: `ssh.github.com:443` reached with host key
> `SHA256:+DiY3wvv…`, one of the grant's three; the signature was not
> exercised).

## Why the glob is there

`harness_egress_destinations()` lists `registry.npmjs.org`, `github.com` and
`*.github.com`, all HTTPS:443 — the glob for `api.github.com` and
`codeload.github.com`, which package managers use. The glob is a literal
suffix match at a label boundary, so it reaches every name under
`github.com`, including `ssh.github.com`.

## Fix options

1. **Exact hosts in the seeds** — `api.github.com` and `codeload.github.com`
   instead of the glob, the `hermes` fix applied to the base. Needs a reseed
   generation (the `default-recipes-vm-floor.seeded` update-only-if-unmodified
   pattern), an update to
   `harness_egress_policy_is_a_closed_setup_only_allowlist`, and a disclosure
   (a seeded default changes). Operator-registered copies keep the glob until
   re-registered — say so in the release note.
2. **An ADR 0037 amendment**: refuse a declared `Https` destination whose
   first bytes are an SSH banner. The proxy would start reading the stream,
   which ADR 0037 deliberately does not do; weigh it against (1) holding.
3. **A per-recipe grant scope** (ADR 0031 decision 2): a signing grant that
   names which recipes or agents may use it. The real fix for "any brokered
   sandbox rides the seat's grants", and gated on `Requestor::Agent`.

(1) closes this instance now; (3) closes the class.
