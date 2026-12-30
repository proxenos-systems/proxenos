# future/0240 — The advisories lane scans two of eleven lockfiles

> **Status:** Resolved
> **Kind:** limitation
> **Blocking:** **Track release-engineering (T9)** of the release-readiness
> PRD (docs/prds/release-readiness/README.md). T9's own warrant added no lane or
> check; it was built later, outside T9's record, on the ruling advlane-3.
> **Resolved:** PR #1050 (2026-12-23) — the daily lane also checks the two shipped locks that it did not read,
> `ios/mesh-cert-ffi` and `macos/proxenos-factor-ffi`, each with a `deny.toml` of its own: the targets that are built,
> yanked releases refused, unsound crates reported at any depth. The seven other locks stay unscanned, each with its reason
> in `.github/dependabot.yml`. Deviation: `spikes/iroh-mesh` is not shipped but its ceremony tools are in use, so it is
> tracked as `owed/release-readiness/t9/176`. `pin none no test covers a workflow step; run none`: the evidence is in
> "Closed" at the end.
> **Trigger:** an advisory against a crate in `ios/mesh-cert-ffi`'s lock; a
> new tracked `Cargo.lock`; the advisories lane's next change.
> **Related:** `.github/workflows/advisories.yml` (the lane);
> `scripts/check-lockfiles.sh` and `.github/dependabot.yml` (the lockfile
> lists); `future/0172` (vendored crates are invisible to cargo-deny).

Filed by release-readiness T9 (2026-10-12).

## The gap

`advisories.yml` runs `cargo deny check advisories` on the root and `ee/`
workspaces. Nine `Cargo.lock` files were tracked at filing, and eleven are now
(see the updates below). At filing, the other seven got no cargo-deny check
from any lane:

- `ios/mesh-cert-ffi` ships in the iOS app. It is the one shipped graph the
  lane misses (Dependabot alerts still reach it; see below).
- `crates/proxenos-ssh-agent-broker/fuzz` and
  `crates/proxenos-sandbox/tests/fixtures/seccomp-probe` are test-only.
- `spikes/context-delta` and `spikes/iroh-mesh` are spikes.
- `third_party/arcbox-vz` and `third_party/iroh` are upstream's lockfiles.
  The build resolves those crates from the root lock, and cargo-deny cannot
  load either manifest standalone (each believes it is in the root
  workspace).

  **Note (2026-11-05):** both have since left. `arcbox-vz` went with #796, and
  `third_party/iroh` went when iroh moved to registry 1.4.1 (`future/0121`
  part A). `third_party/p9` carries no lockfile, so no vendored lock is left
  to scan. The table below is as measured.

Dependabot covers part of this. Its ALERTS stay on for every directory
(`.github/dependabot.yml:37-38`): `ios/mesh-cert-ffi`, both spikes and
`third_party/*` sit in the no-PR entry, so an advisory in GitHub's
advisory database against a crate in their locks does raise an alert
(alerts #8 and #9, rustls GHSA-2mjx-qc3c-rqvc, were raised against
`spikes/context-delta/Cargo.lock` and `spikes/iroh-mesh/Cargo.lock` on
2026-10-07 and marked fixed on 2026-10-08). `ee/`, the fuzz package and the
seccomp-probe fixture also get grouped security PRs. What no lane gives
those locks is a cargo-deny run: none of its unmaintained or yanked
findings, and no per-entry disposition. For the iOS lock, the one shipped
graph here, the gap is those checks and the disposition, not detection of
a vulnerability GitHub's database carries.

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
(Note, 2026-12-23: that is so in 0.19.8. In 0.20.2, which the lane installs, it
is the other way round: `--config` goes before `check`, and is refused after it.)

## Update (2026-10-30): twelve lockfiles

The trigger "a new tracked `Cargo.lock`" fired three times since filing, so
twelve are tracked and ten get no cargo-deny run. The three new ones:

- `spikes/piv-approval` (gortyn/7.0, 2026-10-13), a spike;
- `macos/proxenos-factor-ffi` (gortyn/7.2b, 2026-10-14), a C-interface shim
  with its own workspace;
- `crates/proxenos-mesh-cert/fuzz` (release-readiness T8.4), test-only, in
  the same Dependabot entry as the broker's fuzz package (grouped security
  PRs).

A one-off check of the mesh-cert fuzz lock (cargo-deny 0.19.8, advisory-db
`2295466c`, the minimal config above) reported RUSTSEC-2026-0387
(`crypto-bigint` 0.5.5). The root lock carries the same release, so the
advisory belongs to the shipped graph, not to this item: it has its own
release-readiness item (opened 2026-10-30 at the operator's request), which
holds its disposition.

## What a fix looks like

Add `ios/mesh-cert-ffi` to the lane (it needs the iOS targets in its graph,
not the root `[graph].targets` list). Decide the same for
`macos/proxenos-factor-ffi`, the other shipped shim. Decide whether the
test-only locks (both fuzz packages, the seccomp-probe fixture) and the spike
locks (`spikes/context-delta`, `spikes/iroh-mesh`, `spikes/piv-approval`) are
worth a check at all, and write the answer next to the lockfile lists, so the
next tracked lockfile gets a decision instead of silence.

## Update (2026-11-01): eleven lockfiles

`third_party/arcbox-vz/Cargo.lock` left with #796 (`aa0c82f7`): eleven are tracked and nine get no
cargo-deny run.

## Update (2026-12-16): the nine unscanned locks checked again

The same one-off check (cargo-deny 0.19.8, advisory-db `6ec1da01`), after the
dependency-advisories PR moved the aligned locks:

| Lockfile | Still reported |
|---|---|
| `ios/mesh-cert-ffi`, mesh-cert fuzz package, `spikes/piv-approval` | RUSTSEC-2026-0620 (`curve25519-dalek` 4.1.3): the root mask's finding |
| broker fuzz package | RUSTSEC-2026-0620, RUSTSEC-2026-0387, RUSTSEC-2023-0071: the root masks' findings |
| `macos/proxenos-factor-ffi`, seccomp-probe fixture, `tools/release/updater-verify` | `advisories ok` |
| `spikes/context-delta`, `spikes/iroh-mesh` | their own findings, left: neither ships, and no lane builds them |

The trigger "an advisory against a crate in `ios/mesh-cert-ffi`'s lock" has
fired with RUSTSEC-2026-0620. It is accepted there as in the root: the affected
code is x86_64 only and needs a nightly rustc.

## Closed (2026-12-23)

What the two new checks report today, with cargo-deny 0.20.2: the iOS lock has RUSTSEC-2026-0620, accepted with the root's
reason, and the macOS lock has nothing.

The lane ran once on the branch, at 3bdb3e22 (run 51459518789): both new steps passed with `advisories ok`.

No lock is red today, so the red cases were made by hand, on a Mac. The step scripts were taken from `advisories.yml` at
3bdb3e22 and run in copies of that tree with cargo-deny 0.20.2. The made-up advisories came from a local advisory database.
What each step printed:

| Case | `ios/mesh-cert-ffi` | `macos/proxenos-factor-ffi` |
|---|---|---|
| unchanged | exit 0, `advisories ok` | exit 0, `advisories ok` |
| the accepted entry taken out | exit 1, `error[vulnerability]`, RUSTSEC-2026-0620 | exit 0 (it has no entry) |
| a made-up advisory | exit 1, `error[vulnerability]: fixture prost` | exit 1, `error[vulnerability]: fixture pcsc-sys` |
| a made-up unsound advisory, crate behind another one | exit 1, `error[unsound]: fixture typenum` | exit 1, the same, and `der_derive` |
| the same without `unsound = "all"` | not reported | not reported |
| `subtle` set to the yanked 2.6.0 | exit 1, `error[yanked]` | exit 1, `error[yanked]` |
| the same without `yanked = "deny"` | exit 0, `warning[yanked]` | exit 0, `warning[yanked]` |
| `deny.toml` missing | exit 1, "is missing, so this lock was not checked" | exit 1, the same |

With only the iOS check red, the remediation step names only that lock. With both red it answers for each on its own.

The root and `ee/` configurations did not report every unsound crate then. Since 2026-12-27 they ask for all of them:
`owed/release-readiness/t9/175`. An advisory that RustSec has published without a number yet is still not reported by any
of the four checks: `owed/release-readiness/t9/180`.

Since 2026-12-28 the broker's fuzz lock holds neither `rsa` 0.9.10 nor `crypto-bigint` 0.5.5 (`ssh-key` 0.7.1), and
every lock that held `curve25519-dalek` 4.1.3 is on 4.1.4 (`owed/release-readiness/t9/142`).
