# future/0148 — The brokered base's `*.github.com:443` admits GitHub SSH on 443

> **Status:** Resolved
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
> **Resolved:** 0.27.1 (2026-09-24) — fix option 1: the seeds' egress is
> `registry.npmjs.org` + `github.com` exactly, existing seeded rows flip
> through the `default-recipes-exact-github.seeded` reseed, and registered
> copies keep the glob until re-registered (CHANGELOG).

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

## Resolved (2026-09-24, `0.27.1`)

**What shipped.** Option 1.
- `harness_egress_destinations()` is `registry.npmjs.org` and `github.com`,
  HTTPS:443, no glob.
- The list was measured, not guessed: on mac-dev's selfhost (AVF), the
  `claude-code`, `pi` and `opencode` seeds, each launched from an empty
  harness folder with brokering off, reached `registry.npmjs.org:443` and no
  other host (2, 15 and 2 allowed `network.*` rows). No `api.` or
  `codeload.github.com` row appeared, so neither went in; `github.com` stays
  for in-session HTTPS git.
- A reseed generation, `default-recipes-exact-github.seeded`, flips existing
  seeded rows. Its priors live in `exact_github_reseed_pairs()`,
  which the daemon and the tests both call. They were enumerated from the
  builders' git history (eight shapes, all with the frozen
  `harness_egress_policy_glob_v1()`): `claude-code` at `NativeVm`, pre-8.3
  `Native`, and the `/work`-era `Native` row a vm-floor binary before
  `e8e2e586` skipped; `pi` enumerating at `NativeVm` and
  `pi_broker_recipe_pinned_v1()` at both tiers; `opencode` at both tiers.

**Deviation.** The fix also had to freeze the glob into the two older
generations' priors. `pi_broker_recipe_pinned_v1()` and the vm-floor
generation's `unflip` rebuilt their prior shapes from today's builders, so
changing the base would have turned their priors into shapes no install
stored, and an install that had not yet run them would have had its stock rows
marked operator-modified. Both now carry `harness_egress_policy_glob_v1()`.

**Registered copies keep the glob.** On mac-dev only `claude-code-interactive`
(`26dabee9`, brokering off) does; no `--agent-brokering` copy is registered
there. The remedy, in the CHANGELOG, is `recipe remove` + register again.

**Pins, each proved to discriminate:**
- `harness_egress_policy_is_a_closed_setup_only_allowlist`: splicing
  `*.github.com` back fails it at the count check; with the count check also
  removed it fails on "ssh.github.com must NOT be in the brokered-harness
  egress allow-list".
- `exact_github_pairs_cover_every_enumerated_stock_shape` and
  `every_stock_shape_flips_to_exact_github`: removing the `/work`-era prior
  from `exact_github_reseed_pairs()` fails both (a count of 2 for
  claude-code; that row reports `Skipped` instead of `Replaced`).
- `exact_github_reseed_skips_an_operator_modified_row` and
  `exact_github_reseed_is_a_noop_when_fresh_and_never_resurrects` pin the
  rest of the reseed contract.

Option 3 (a per-recipe grant scope, ADR 0031 decision 2) remains the fix for
the class; this closes the instance.

**Deviation (2026-10-12, release-readiness F3, operator ruling).** The
`default-recipes-exact-github` reseed generation, its fixtures
(`exact_github_reseed_pairs()`, `harness_egress_policy_glob_v1()`,
`pi_broker_recipe_pinned_v1()`) and the four `exact_github_reseed_*` /
`every_stock_shape_flips_*` tests above were removed with the other two
reseed generations: a reseed flips a stock row to *today's* builder, so any
later widening of the default would have reached upgrading installs
silently. What replaced the guarantee:
- **Fresh installs and new registrations** still get exact hosts, pinned by
  `harness_egress_policy_is_a_closed_setup_only_allowlist` (unchanged:
  `ssh.github.com` and the other `github.com` names refused).
- **Opt-in host groups** cannot bring the hole back: no group holds a glob or
  an SSH-over-443 endpoint, pinned by `no_group_holds_an_inference_or_ssh_over_443_host`
  and `every_group_host_is_an_exact_normalized_name`
  (`proxenos-capabilities` `egress_group_table.rs`).
- **Existing stored rows** are no longer flipped by any binary. An install
  that ran any build from 0.27.1 through 0.29.x already holds the exact hosts;
  only one that never did keeps the glob on its seeded rows, until it upgrades
  through 0.29.x or removes and re-registers them (CHANGELOG, which also names
  the older container-tier and pinned-Pi rows such an install keeps). proxd
  names every stored wildcard row in a startup WARN, and the recipe editor
  shows the same text on the row (operator ruling, 2026-10-12).
