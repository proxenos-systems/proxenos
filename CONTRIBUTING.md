# Contributing to Proxenos

Thanks for your interest in Proxenos. This repository is the **AGPL-3.0-only open
core**; please read the licensing and contribution model in
[`docs/architecture/licensing-and-contribution.md`](docs/architecture/licensing-and-contribution.md)
before opening a PR.

## Contributor License Agreement (required)

**Every contribution requires a signed CLA.** Proxenos is dual-licensed
(AGPL-3.0-only to the public; a commercial license for organizations that cannot
meet AGPL), and that model only works if the project controls the copyright in
all contributions. We therefore require contributors to sign the project's
Contributor Assignment Agreement:

- Individuals: [`CLA-individual.md`](CLA-individual.md)
- Organizations: [`CLA-entity.md`](CLA-entity.md)

The CLA is enforced automatically — a bot gates each pull request until your
signature is on file. A `Signed-off-by` (DCO) line is also expected on each
commit, but **a DCO alone is not sufficient**: the CLA is what permits the
dual-license.

> The CLAs in this repository are currently **drafts pending legal
> finalization** (see the banner in each file). External contributions are not
> accepted until the CLA is finalized and the enforcement bot is armed.

For the **mobile apps** (iOS/Android, AGPL-3.0-only like core) the CAA is not
merely relicense optionality but a **distribution prerequisite**: App Store
terms are incompatible with (A)GPL obligations (the VLC precedent), so our own
store build is lawful only while Proxenos Systems PBC holds complete copyright
in the app. A single unassigned outside patch would make the store binary an
infringement of that contributor's rights. No outside contribution merges into
an app repo without an executed HA-CAA — enforced in CI alongside the SPDX
checks.

## License headers

Every Rust source file under `crates/` carries an SPDX header:

```
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright <year> <holder>
```

New `.rs` files must include it (the `license` CI job enforces presence). Do
**not** add headers under `third_party/` — vendored code keeps its upstream
license.

## Building and the acceptance gate

See the build prerequisites in [`README.md`](README.md). Every change must leave
`scripts/gate.sh` green (see its header for every step). Its core checks:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace
cargo test --doc --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
```

Dependencies must be license-compatible with AGPL-3.0 outbound distribution;
`cargo deny check licenses` (config in `deny.toml`) enforces this.

## Commit and PR conventions

- One commit per logical unit of work; verbose commit bodies (what changed, what
  tests cover it, deps added, any deviations).
- A commit that rests on a ruling names it in a `Ruling: <id>` trailer, one id
  per line, after `Co-Authored-By:` and before `Draft-Provenance:`. The PR that
  carries the ruling's change adds its entry to
  [`docs/decisions/rulings.md`](docs/decisions/rulings.md), whose header holds the
  rules (newest first, entries immutable, paraphrase only). A `Ruling:` line in
  older history that is not a single id stays as history.
- For any non-trivial change, propose a plan first and get agreement before
  writing code.
- Match the surrounding code's style and conventions; see [`CLAUDE.md`](CLAUDE.md)
  for the project's working rules.

## Security

Report vulnerabilities privately — see [`SECURITY.md`](SECURITY.md). Do not open
public issues for security reports.
