# Contributing to Proxenos

Thanks for your interest in Proxenos. This repository is the **AGPL-3.0-only open
core**; please read the licensing and contribution model in
[`docs/architecture/licensing-and-contribution.md`](docs/architecture/licensing-and-contribution.md)
before contributing.

## Pull requests and issues

Outside pull requests are not accepted yet. Contributions to the `ee/`
directory are not accepted at this time
([`ee/COMMERCIAL-LICENSE.md`](ee/COMMERCIAL-LICENSE.md)). Issues are welcome:
open one to report a bug or suggest a change. To report a security problem, use
GitHub's private vulnerability reporting.
Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

## Contributor License Agreement (required)

**Every contribution requires a signed CLA.** Contributors sign the project's
Contributor Assignment Agreement:

- Individuals: [`CLA-individual.md`](CLA-individual.md)
- Organizations: [`CLA-entity.md`](CLA-entity.md)

You sign at cla-assistant.io from your first pull request: the CLA Assistant
app, a hosted service operated by SAP, records your GitHub account, the fields
its form asks for, and the time you signed. When you contribute for your
employer, your employer's agreement ([`CLA-entity.md`](CLA-entity.md)) is signed
and sent as that file describes, and is filed before your pull request merges.

The CLA is checked automatically — a bot checks each pull request for your
signature. A `Signed-off-by` (DCO) line is also expected on each
commit, but **a DCO alone is not sufficient**: the signed CLA is required.

> When outside pull requests open, each contributor signs the agreement once,
> from their first pull request.

The **mobile apps** (iOS/Android) take contributions on the same terms: no
outside contribution merges into an app repo without a signed Contributor
Assignment Agreement.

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
cargo clippy --workspace --features proxenos-prover/smt --all-targets -- -D warnings
cargo nextest run --workspace --features proxenos-prover/smt
cargo test --doc --workspace --features proxenos-prover/smt
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --features proxenos-prover/smt
```

The feature needs system `libz3`. Without the feature, these commands leave out the
prover's SMT code and tests.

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

## Review and approval

Every pull request into `main` needs the approval of the maintainer, who is the
code owner of the whole repository
([`.github/CODEOWNERS`](.github/CODEOWNERS)). This includes the pull requests
that AI agents open from the account
[@tayne-bot](https://github.com/tayne-bot). The agents review and test a change
before the maintainer sees it. Their review does not replace the approval. Only
the maintainer can merge without one, for example an urgent fix or a pull
request of their own.

A push that changes the diff cancels the approval. So can a change of the base
branch.

A pull request may build on another open pull request only if it needs that
change. Merge the lower one first.

## Local checks and the git hooks

Turn on the hooks in `.githooks/` once per clone with
`git config core.hooksPath .githooks`; each worktree then runs its own
branch's hooks.

- **commit-msg** checks the message's trailer block and address literals, then
  runs `scripts/checks.sh staged --local-base`: the staged diff and the message,
  judged on a throwaway merge with your clone's own `origin/main`. It makes no
  network call, so `git fetch` keeps that base current; a hand run of
  `scripts/checks.sh staged` fetches it. It refuses a commit on a real hit of
  the disclosure scan (a home or scratch directory path; an address the address
  check refuses; a secret's form), naming each by class and place; on an input
  it cannot read; and when the check or its scanner crashes, saying nothing was
  scanned. Every other line it prints is advisory: listed, and the commit goes
  ahead. A uuid is only listed, at the commit and in every later check. Some
  listed lines must still be cleared later, such as an email address other
  than a reserved example name or the `Co-Authored-By:` noreply trailer (P6),
  or a mention of infrastructure state, such as a firewall or an open port, in
  a commit message or pull-request text (P11): in a pull-request text it fails
  `scripts/checks.sh post`, which reads no answered file, so you reword it; in
  a commit it fails `range` until a maintainer answers it.
  The hook took about 2 seconds on a change outside the folders the tracker
  lint reads, and about 22 when the staged paths include ones it reads.
  git runs no commit-msg hook for `git cherry-pick` or `git revert --no-edit`,
  so those commits are first checked when a maintainer runs the checks on the
  pull request's commits.
- **pre-push** runs its own lanes, listed in its header; this section does not
  change them.

A line that is not a real hit, such as a test fixture, passes once a maintainer
answers it: see [`docs/decisions/answered/README.md`](docs/decisions/answered/README.md).
`scripts/checks.sh --help` lists the other stages (`commit`, `range`, `post`).

**Your own pattern list (optional).** The disclosure scan reads the tracked
classes in `scripts/disclosure-classes.tsv`, then a private list of your own if
you keep one: `$PROXENOS_DISCLOSURE_PATTERNS`, else
`~/.config/proxenos/disclosure-patterns.tsv`, in the same three columns (name,
extended regex, rule). It is judged by the same rules, and reports name it only
by its hash and class count. Without one, the scan prints one notice line and
runs the tracked classes. To make the list required on your clone, so a missing
one refuses the commit, set `git config proxenos.privatePatterns required`.

**`git commit --no-verify`** skips the hooks. Whether to use it is your call; a
maintainer runs the same checks on the pull request's commits before it merges.

## Security

Report vulnerabilities privately — see [`SECURITY.md`](SECURITY.md). Do not open
public issues for security reports.
