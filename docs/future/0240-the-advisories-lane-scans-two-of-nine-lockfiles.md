# future/0240 — The advisories lane scans two of nine lockfiles

> **Status:** Open
> **Kind:** limitation
> **Blocking:** **Track release-engineering (T9)** of the release-readiness
> PRD (docs/prds/release-readiness/README.md). Not built in T9, whose warrant
> adds no lane or check.
> **Trigger:** an advisory against a crate in `ios/mesh-cert-ffi`'s lock; a
> new tracked `Cargo.lock`; the advisories lane's next change.
> **Related:** `.github/workflows/advisories.yml` (the lane);
> `scripts/check-lockfiles.sh` and `.github/dependabot.yml` (the lockfile
> lists); `future/0172` (vendored crates are invisible to cargo-deny).

Filed by release-readiness T9 (2026-10-12).

## The gap

`advisories.yml` runs `cargo deny check advisories` on the root and `ee/`
workspaces. Nine `Cargo.lock` files are tracked. The other seven get no
advisory check from any lane:

- `ios/mesh-cert-ffi` ships in the iOS app. It is the one shipped graph the
  lane misses.
- `crates/proxenos-ssh-agent-broker/fuzz` and
  `crates/proxenos-sandbox/tests/fixtures/seccomp-probe` are test-only.
- `spikes/context-delta` and `spikes/iroh-mesh` are spikes.
- `third_party/arcbox-vz` and `third_party/iroh` are upstream's lockfiles.
  The build resolves those crates from the root lock, and cargo-deny cannot
  load either manifest standalone (each believes it is in the root
  workspace).

Dependabot covers part of this: `ee/`, the fuzz package and the
seccomp-probe fixture get grouped security PRs. The iOS lock and the spikes
are excluded (`docs/release-engineering-followups.md`, the advisory item).

## One-off check (2026-10-12)

cargo-deny 0.19.8, advisory-db `57dcc0f2`, each lock checked with a minimal
config (`[advisories] yanked = "deny"`, no ignore list, all targets):

| Lockfile | Result |
|---|---|
| `ios/mesh-cert-ffi` | `advisories ok` |
| broker fuzz package | RUSTSEC-2023-0071 (`rsa`): the root mask's finding, same crate path |
| seccomp-probe fixture | `advisories ok` |
| `spikes/context-delta` | RUSTSEC-2026-0258 (`h2` 0.4.15), RUSTSEC-2024-0436 (`paste`), yanked `chacha20` |
| `spikes/iroh-mesh` | RUSTSEC-2026-0258, RUSTSEC-2024-0436, yanked `chacha20`, `der`, `spin` |
| `third_party/arcbox-vz`, `third_party/iroh` | not checkable standalone (see above) |

Command per lock: `cargo deny --manifest-path <dir>/Cargo.toml check
--config <minimal.toml> advisories`. The `--config` flag belongs to the
`check` subcommand; placed before it, cargo-deny refuses the argument.

## What a fix looks like

Add `ios/mesh-cert-ffi` to the lane (it needs the iOS targets in its graph,
not the root `[graph].targets` list). Decide whether the test-only and spike
locks are worth a check at all, and write the answer next to the lockfile
lists, so the next tracked lockfile gets a decision instead of silence.
