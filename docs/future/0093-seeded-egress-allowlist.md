# future/0093 — The seeded harness egress allow-list is two destinations

> **Status:** Resolved
> **Kind:** hardening
> **Resolved:** release-readiness F3 (2026-10-12) — named, measured, opt-in
> egress host groups and a one-click picker in the recipe editor; the seeded
> default is deliberately unchanged (operator ruling). Close text below.
> **Blocking:** **Gate BETA** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking a release, but it blocks the first-run experience of every seeded
> recipe. `harness_egress_destinations()` returns exactly two
> `AllowedDestination`s — `registry.npmjs.org` and `github.com`, HTTPS:443 (the
> third, `*.github.com`, went in `future/0148`) — and a test fixes that number
> at 2. Any harness that installs a Python, Rust, Go, Ruby, Java, or container
> dependency fails on first use inside a seeded sandbox, and the failure
> surfaces as a bodiless 403 (`future/0096`). Two halves: the missing
> **vocabulary** (named composable host groups) and the missing **data** (a
> curated default set).
> **Note:** Recorded 2026-08-18 from the Proxenos × nono assessment. The
> assessment's harness-operator judge scored recipe coverage 4/10 and named
> this specifically: the seeded egress is three hostnames, so `pip install`
> dies on day one. nono ships the counter-example — nine named host groups
> composed into six network profiles — and its curation is Apache-2.0.
> **Trigger:** the first non-JS seeded recipe, or the first operator report of
> a package manager failing inside a seeded sandbox. Whichever comes first;
> both are near-certain.

## What is actually there

`crates/proxenos-recipes/src/defaults.rs`:

```rust
fn harness_egress_destinations() -> Vec<AllowedDestination> {
    vec![ /* registry.npmjs.org, github.com — both [443], Https */ ]
}
```

and the fixing test, `harness_egress_policy_is_a_closed_setup_only_allowlist`:

> `// Exactly the two setup/git hosts on 443 — nothing else.`
> `"the brokered-harness allow-list is npm + the github.com apex only"`

Until 2026-09-24 the list also held `*.github.com`; `future/0148` removed it
because egress enforces host and port only (ADR 0037), so the glob admitted
`ssh.github.com:443`. Any group this item adds must list exact hosts under
`github.com`, never the glob, and the same test now refuses `ssh.github.com`,
`api.github.com`, `codeload.github.com` and `gist.github.com`. The glob
semantics below still describe how a `*.` pattern matches.

`DnsHostPattern::parse` gives `"*.github.com"` → `SubdomainGlob("github.com")`
and `"github.com"` → `Exact`, which is why both are listed. The glob is a
**literal suffix match at a label boundary** — `is_subdomain_of` strips the
parent off the candidate and requires the remainder to be non-empty and to end
in `.` — so `*.github.com` reaches names under `github.com` and nothing else.
It does *not* reach `raw.githubusercontent.com`,
`objects.githubusercontent.com`, `pkg-containers.githubusercontent.com`, or
`ghcr.io` — all different domains, all routinely needed. The practical hole is
wider than "no PyPI".

## The design point, which is upstream of the data

A flat allow-list is *why* the seeded set is three entries. Expressing a
working Python harness means fifteen hand-maintained `AllowedDestination`
literals per recipe, duplicated across every recipe that needs them, with no
way to say "this recipe needs package registries" and no way to review the set
as a unit. Nobody writes that list, so nobody writes a longer one than three.

The missing vocabulary is a **named, composable host group** — a stable
identifier naming a curated set of destinations, referenced by a recipe rather
than inlined. That is the thing worth adding; the specific hostnames are
maintenance that follows from having somewhere to put it.

## The negative guard is normative and constrains what may be imported

The same test asserts that no cloud inference host is reachable on any port:

> `// The negative guard: no cloud inference endpoint is reachable, on any`
> `// port — brokered inference is not egress.`

with `api.anthropic.com`, `api.openai.com`, `openrouter.ai`, and
`generativelanguage.googleapis.com` named. Brokered inference rides the
per-sandbox channel and the endpoint strips client auth at ingress, so a cloud
destination in this policy is — in the test's own words — "a pointless,
egress-shaped hole."

**Consequence for any import: nono's `llm_apis` group (16 provider hostnames)
is exactly what this guard exists to refuse.** A curated set adopted here must
drop it wholesale. That is not an oversight in their curation; the two projects
put the inference path in different places, and this is where that shows.

## nono's curation as input, not as a file to copy

`~/workspace/nono/crates/nono-cli/data/network-policy.json`, `groups` block,
Apache-2.0. The useful groups and their sizes:

| group | n | worth taking |
|---|---|---|
| `package_registries` | 15 | yes — npm, PyPI + `files.pythonhosted.org`, crates.io ×3, rubygems, packagist, maven ×2, gradle, yarn, jsdelivr, unpkg, esm.sh |
| `github` | 8 | yes — apex, api, codeload, raw, objects, releases, ghcr.io, pkg-containers |
| `documentation` | 8 | judgment call — docs.python.org, docs.rs, MDN, nodejs.org, pkg.go.dev, learn.microsoft.com |
| `gitlab` | 3 | yes, if a GitLab harness is ever seeded |
| `sigstore` | 4 | only if Proxenos ever verifies Sigstore bundles |
| `llm_apis` | 16 | **no — refused by the negative guard above** |
| `google_cloud` / `azure` / `aws_bedrock` | suffix rules | **no — same reason; these are inference paths** |

The mapping into Proxenos's types is mechanical: a `hosts` entry becomes
`AllowedDestination::new(DnsHostPattern::parse(host)?, vec![443],
vec![Protocol::Https])`; a `suffixes` entry like `".googleapis.com"` becomes
the `*.googleapis.com` glob form. v1.0 egress is CONNECT-passthrough only, so
every destination takes the HTTPS-tunnel form regardless of scheme, and ports
are explicit rather than defaulted.

Take the curation as **input to our own list**, not as a vendored file: the
semantics differ, the `llm_apis` half is refused, and a maintained list we own
is the point. Doing so incurs the `NOTICE` attribution obligation — the
existing third-party section is the template, though note this is data reuse
rather than vendored code and belongs in its own short entry rather than under
"vendors third-party code under `third_party/`".

## Open questions if this is built

- Where a group lives: a compiled-in table beside `defaults.rs`, or data in the
  store that an operator can extend? The former is a smaller change and keeps
  the seed silent; the latter is what makes it useful to someone who is not us.
- Whether a group is referenced by a recipe (`groups: ["package_registries"]`)
  or expanded at seed time. Referencing is reviewable and diffable; expanding
  avoids a new wire concept on `HarnessRecipe`.
- Whether the default seeded policy should change at all, or whether groups
  simply make it *possible* to write a wider one. Widening the default is a
  security posture change and deserves its own argument — this entry does not
  make it.

## References

- `crates/proxenos-recipes/src/defaults.rs` — `harness_egress_destinations`,
  `harness_egress_policy`, and the fixing test.
- `crates/proxenos-capabilities/src/policy.rs` — `AllowedDestination`,
  `DnsHostPattern` and its glob semantics.
- `future/0096` — the bodiless-403 denial surface, which is how an operator
  currently experiences this gap.
- `~/workspace/nono/crates/nono-cli/data/network-policy.json` @ `11fc2446`.

## Measured: what a Rust dev sandbox needs (hermes-daily S2–S4, 2026-10-02/04)

A registered (not seeded) `hermes` recipe that builds Rust needed exactly
three hosts beyond its six install hosts, with no denial in S2's 30 egress
events: `static.rust-lang.org` (rustup and the toolchain), and
`index.crates.io` and `static.crates.io` (crates). The C linker came from
PyPI (ziglang, future/0200), which the install hosts already covered. A
426-crate workspace (OpenVMM) then built from the same list, its agent
fetching protoc, make and cmake as PyPI wheels
(`docs/prds/gortyn/results/hermes-daily.md` §S2 Egress, §S4 OpenVMM). That is
one data point for a `package_registries`-style group: the crates.io pair
plus rustup's host, with PyPI doubling as a general tool source.

## Resolution (release-readiness F3, 2026-10-12)

Each half and each open question, as built. Rulings are the operator's, in
the F3 session (2026-10-12).

- **The vocabulary — shipped.** `proxenos_capabilities::EgressGroup`: seven
  closed groups (`node`, `github`, `github_api`, `github_downloads`, `python`,
  `rust`, `go`), each a list of exact hosts reached as HTTPS:443, one group
  per host. Pinned by `egress_group_table.rs` and its proptest twin
  (`egress_group_proptest.rs`); hand splices of an SSH-over-443 host, a
  suffix-matching lookup, a `requires`-blind expansion and a dependency cycle
  each failed them.
- **The data — shipped, measured.** Every host is one a live install needed:
  `live_macos_egress_group_smoke` installs each group's toolchain and a
  package in an AVF sandbox whose policy is exactly that group (6/6 pass,
  every host used, none denied; `f23026cd`). Measurement dropped
  `objects.githubusercontent.com` and found the one dependency
  (`github_downloads` requires `github`). nono's `llm_apis` and cloud suffix
  groups are refused, as above; the curation is attributed in `NOTICE`.
- **Q1, where a group lives — a compiled-in table**, beside the policy types
  (the egress proxy can classify a host with it, for `future/0214`).
- **Q2, referenced or expanded — expanded.** A recipe stores plain
  destinations and admission never reads a group, so a release that changes a
  group cannot widen a stored recipe. The app reads an allow-list in group
  terms (full, partial `n/m`, absent).
- **Q3, should the default change — no (deviation from the PRD's "curated
  default set").** The operator ruled every group opt-in: the seeded recipes
  keep `registry.npmjs.org` + `github.com`. The first-run gap is closed by the
  recipe editor's **Host groups** picker instead: one click adds a group's
  missing hosts (and what it requires), one click removes a full group's
  HTTPS:443 rows. Pinned by the app core's unit tests in `recipes.rs`
  (splices of the already-permitted skip and the requirer refusal each
  failed them). Not exercised: the rendered picker in a running app.
- **Found on the way, fixed:** corepack (Node's built-in `fetch`) and Yarn 4
  ignored `HTTPS_PROXY` inside a sandbox; every allow-listed sandbox now also
  gets `NODE_USE_ENV_PROXY=1` and `YARN_HTTPS_PROXY` (`7c3519b3`, both live
  splices caught). The seeded reseed generations were removed (`730502fe`).

