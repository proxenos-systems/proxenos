# Changelog

Notable changes to Proxenos, newest first. The workspace follows SemVer and is
pre-`1.0`: a phase close bumps the minor, and patches carry fixes between
closes ([`docs/versioning.md`](docs/versioning.md)).

**Maintenance.** A user-visible change adds one fragment,
`changelog.d/<slug>.md`, in the commit that makes it: what changed, and what an
operator has to do about it ([`changelog.d/README.md`](changelog.d/README.md)).
There is no Unreleased section. The commit that bumps the workspace version
runs `node tools/release/changelog.mjs assemble <version> <date>`, which moves
the fragments under a new `## <version> — <date>` heading with their PR links.

## 0.29.0 — 2026-10-07

### Added

- **Codex shares the existing Claude Code workflow, skills, and guard checks.**
  Follow [the local setup guide](.agents/README.md) to connect the optional
  private memory store and review the Codex hook definition before use.
  ([#497](https://github.com/proxenos-systems/proxenos/pull/497))
- **`harness-recipes.md` §Hermes gains a daily-use runbook:** a Flash-Next
  recipe with a userland Rust toolchain (rustup plus zig as the C linker),
  the panoptest MCP entry, the serving seat's budget, and the known limits
  with their future items.
  ([#458](https://github.com/proxenos-systems/proxenos/pull/458))
- **A sandboxed agent can read why the brokered SSH agent refused it,** in
  `/run/proxenos/agent-refusal`. AVF and Firecracker sandboxes need a guest
  image from this release.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **Recipes carry an SSH-agent approval setting, `deny` by default.**
  `recipe register --agent-approval prompt` lets a recipe's sandboxes ask;
  existing recipes keep their content hashes.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **A sandbox's SSH signature can wait for your Touch ID (macOS).** When
  grant enforcement is `on` and a sandbox may ask
  (`--agent-approval prompt`), a key only a phone-signed allowance covers
  raises a Touch ID sheet instead of a refusal. Enroll once with
  `proxenos-approval enroll`, and again after adding or removing a
  fingerprint.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))

### Changed

- **An `[approval]` table in `config.toml` blocks a rollback below
  0.29.0.** Remove it before rolling back.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **selfhost installs each build in its own directory, `bin/builds/<sha>/`,**
  with the Touch ID helper (macOS) or the Firecracker VMM (Linux) beside its
  `proxd`. Older flat installs still roll back and prune.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))

### Fixed

- **`selfhost update --from branch:<name>` now resolves from the branch's
  commits, not GitHub's stale run listing.** It checks every artifact page,
  skips expired bundles and warns when HEAD was never dispatched. For a deleted
  or rebased branch, use `--from run:<id>`.
  ([#493](https://github.com/proxenos-systems/proxenos/pull/493))
- **`selfhost update --from latest` no longer trusts GitHub's stale run
  listing.** It now takes the newest main commit with a green
  `proxd-artifact-<os>` push build, and a `diverged` running build installs
  with a warning. An older installed updater keeps its old resolver: for the
  first update, run `tools/selfhost/selfhost update --from latest` from a
  checkout containing this fix.
  ([#490](https://github.com/proxenos-systems/proxenos/pull/490))
- **A hosted-inference or fleet-SSH request cancelled mid-check no longer
  loses its audit row.** The task that spends the grant use now writes it.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **On macOS, launchd now waits 50 s for proxd's shutdown drain, up from its
  5 s default.** The app no longer freezes while a restart waits. Existing
  installs keep 5 s until re-registered: toggle launch at login off and on, or
  run `selfhost stop`, then `selfhost start`.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **selfhost no longer rolls back a healthy update whose daemon is still
  verifying its audit chain.** `install`, `update` and `rollback` wait up to
  120 s, report progress every 5 s, and on a timeout show proxd's own log.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))

## 0.28.2 — 2026-10-02

### Added

- **Linux proxd bundles now carry the Firecracker guest image and the pinned
  `firecracker` VMM, so bundle-installed seats offer the micro-VM tier.** The
  seat must still provide read-write `/dev/kvm`. A VMM set by
  `PROXENOS_FIRECRACKER_BINARY` or `firecracker_binary` in config.toml still
  wins, and `proxenos-doctor virtualization` now reads config.toml too (pass
  `--state-dir` for a non-default state directory).
  ([#469](https://github.com/proxenos-systems/proxenos/pull/469))
- **`proxenos-test-client sandbox attach <sandbox>` mints its own exec
  capability, so `--exec-cap` is no longer needed.** The target can be a UUID,
  a unique UUID prefix or a name. For a wildcard name it refuses to mint and
  asks for `--exec-cap`.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach --tmux[=SESSION]` starts or rejoins a tmux session in the
  sandbox** (default `main`), so closing your terminal detaches instead of
  ending the work. Write `--tmux=work`, not `--tmux work`. A Windows sandbox
  refuses it. Any process in the sandbox can drive the session.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach` restores your terminal on every exit.** Type `~.` at the
  start of a line to detach. `--term` sets the guest's TERM.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **The app warns before a launch that would over-commit this computer's
  memory,** with Launch anyway or Cancel. It counts only your own sandboxes
  and only launches from the app; proxd does not check yet.
  ([#463](https://github.com/proxenos-systems/proxenos/pull/463))

### Changed

- **Container-tier sandboxes can write `/tmp`,** unless the recipe mounts at
  or under `/tmp`. ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **Firecracker sandboxes get a writable `/tmp`,** unless the recipe mounts
  at or under `/tmp`. Every VM-guest tmpfs is now `nosuid,nodev`.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach` works on Firecracker sandboxes.** Rebuild the guest image
  (`assets/firecracker-guest/build.sh`) to pick it up.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`/dev/tty` works in an attach on both Linux tiers,** so ssh, git and less
  can prompt. Rebuild the base and Firecracker guest images to pick it up.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **A container sandbox's devpts is capped at 256 ptys,** so one sandbox can
  no longer take the host's whole pty pool.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach` filters the sandbox's output by default,** dropping the
  escape sequences that make a terminal act on the host (clipboard, file
  transfer, notifications, C1 controls). `--raw-output` turns the filter off;
  inline images need it.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **The app's recipe editor offers more CPU and memory sizes, bounded by this
  computer.** Nothing to do.
  ([#463](https://github.com/proxenos-systems/proxenos/pull/463))

### Security

- **A sandbox's mount destinations can no longer widen its own confinement.**
  Create, recipe registration and launch now refuse, with a `bad_request`, a
  guest mount path that holds `:`, whitespace, `"`, a control or non-ASCII
  character, is not absolute or not in normal form, is `/` or at or under
  `/dev`, `/proc` or `/sys`, or exceeds 4,095 bytes. Spell paths plainly
  (`/tmp`, not `/tmp/`) and move mounts out of `/dev`, `/proc` and `/sys`; a
  recipe stored earlier with such a path will not launch until registered
  again. ([#468](https://github.com/proxenos-systems/proxenos/pull/468))
- **A literal env value can no longer forge a guest kernel parameter or stop
  a VM from booting.** On the VM tiers, create refuses a literal holding `"`
  or a character whose UTF-8 holds byte 0xA0 (`à`), and on Firecracker any
  non-ASCII literal. Pass such a value through a file or a credential.
  ([#468](https://github.com/proxenos-systems/proxenos/pull/468))

## 0.28.1 — 2026-10-01

### Fixed

- **A seat no longer leaves a mesh connection open for every fleet inference
  request,** which had piled up until proxd restarted. Nothing to do: the
  update's restart frees the connections a seat already holds.
  ([#461](https://github.com/proxenos-systems/proxenos/pull/461))

## 0.28.0 — 2026-09-28

### Added

- **A sandbox can SSH to a fleet seat its recipe declares.** On a seat armed
  `on`, a sandbox from a recipe declaring `<uuid>.mesh` can run `ssh
  user@<uuid>.mesh` (at most 4 connections at once); signing needs an
  `ssh-signing` grant. Dial the seat once from the host first, to pin its host
  key. For a rotated key, run `ssh-keygen -R <uuid>.mesh -f
  <state_dir>/ssh/host-pins`, dial again, then relaunch the sandbox. Refusals
  are a `403` with a `network.connection_denied` reason, or a `502` once proxd
  has dialed. See `docs/architecture/harness-recipes.md` §"Declaring a fleet
  seat". ([#411](https://github.com/proxenos-systems/proxenos/pull/411))
- **proxd logs one WARN per revoked sandbox network capability,** naming what
  its loss refuses. If the launching session closed, relaunch the sandbox from
  a session that stays open.
  ([#414](https://github.com/proxenos-systems/proxenos/pull/414))

### Changed

- **A `.mesh` destination must name exactly one fleet seat:** `<uuid>.mesh`,
  over `ssh`, on port 22. `recipe register --ssh`, the app, `IssueCapability`
  and attenuation refuse anything else. A recipe stored earlier still lists
  but cannot launch: remove it and register a corrected one.
  ([#410](https://github.com/proxenos-systems/proxenos/pull/410))
- **A recipe declaring a fleet seat launches only on a seat whose `[grants]
  enforce` is `on`;** `recipe launch` refuses it otherwise. A raw
  `SandboxCreate` carrying such a destination is refused.
  ([#410](https://github.com/proxenos-systems/proxenos/pull/410))
- **A sandbox trusts a declared fleet seat's host key only from the host's pin
  store.** Your `known_hosts` lines can revoke a key but never vouch for one.
  For an unpinned seat, proxd warns at launch: dial it once with `ssh
  <uuid>.mesh`, then relaunch.
  ([#410](https://github.com/proxenos-systems/proxenos/pull/410))
- **A failed `recipe launch` revokes the capabilities it pre-issued** at
  once, not at session close.
  ([#414](https://github.com/proxenos-systems/proxenos/pull/414))
- **A sandbox's signing verdicts name the sandbox in the audit log:**
  `grant.allowed` and `grant.denied` rows now carry `actor_sandbox`. Nothing
  to do. ([#411](https://github.com/proxenos-systems/proxenos/pull/411))
- **An `ssh-admission` grant now also admits that seat's sandboxes** whose
  recipes declare the target; the gortyn/5 ceremony re-presented the four
  affected grants. What a sandbox may sign is still decided by `ssh-signing`
  grants. ([#422](https://github.com/proxenos-systems/proxenos/pull/422))
- **Dialing your own seat over fleet SSH is refused as `bad_request`,** not
  `unavailable`; a sandbox's CONNECT to its own seat is refused
  `mesh_self_target`.
  ([#411](https://github.com/proxenos-systems/proxenos/pull/411))

## 0.27.2 — 2026-09-28

### Added

- **proxd logs `host_resumed` when its host woke from sleep,** so the relay
  resets after a wake are not mistaken for a relay fault. Nothing to do.
  ([#405](https://github.com/proxenos-systems/proxenos/pull/405))
- **The Fleet pane shows when this seat's host last woke,** from a new
  mesh-status field (tag 98, field 11) that `proxenos-test-client fleet
  status` also prints.
  ([#405](https://github.com/proxenos-systems/proxenos/pull/405))

### Changed

- **A model served only by an unreachable mesh peer is a `503`, not a
  `404`,** so clients retry. Nothing to do.
  ([#405](https://github.com/proxenos-systems/proxenos/pull/405))
- **Dependencies: iroh 1.0.1 → 1.2.0,** vendored in `third_party/iroh` with
  one patch and pinned `=1.2.0`. Nothing to do.
  ([#413](https://github.com/proxenos-systems/proxenos/pull/413))

### Fixed

- **A mesh seat no longer floods the network and runs out of memory after
  losing its relay.** Before, only restarting proxd cured it. Nothing to do.
  ([#413](https://github.com/proxenos-systems/proxenos/pull/413))

## 0.27.1 — 2026-09-24

### Added

- **The `hermes` harness recipe.** `recipe register --harness hermes` builds a
  keyless brokered Hermes Agent recipe on the VM floor; it is not seeded.
  Pass `--model` naming a tool-calling model with a context window of at least
  131,072 tokens.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))

### Changed

- **Breaking (CLI):** `recipe register --tier separate-kernel` is now `--tier
  virtualized`, with no alias; the old value is refused. Registered recipes
  are unaffected.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))
- **`recipe register --interactive --tier virtualized` is accepted;** it still
  defaults to the container tier. Log in with `/login` inside the guest, and
  allow `api.anthropic.com`, `claude.ai` and `platform.claude.com`.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))

### Fixed

- **Security: the seeded recipes no longer allow `*.github.com`,** which
  admitted `ssh.github.com:443`; they allow `registry.npmjs.org` and
  `github.com` only. Seeded rows flip on the next daemon start. A recipe you
  registered from the `claude-code` base keeps the glob (above all with
  `--agent-brokering`): `recipe remove` it and register it again. ([#395](https://github.com/proxenos-systems/proxenos/pull/395))
- **A sandbox that would boot without its mounts is now refused** with
  `bad_request`: a VM kernel command line past 2,047 bytes. Shorten
  `extra_env`.
  ([#395](https://github.com/proxenos-systems/proxenos/pull/395))
- **`tools/offload/README.md` no longer claims a brokered recipe injects
  `PROXENOS_ENDPOINT`.** To run `offload` in a sandbox, set
  `PROXENOS_ENDPOINT=http://127.0.0.1:52002` in the recipe's `extra_env`.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))
- **App:** the Recipes pane labels a VM-floor recipe `virtualized`, not
  `micro-VM`, and the Grants pane names ssh signing among the live
  enforcement points.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))

## Earlier versions (0.0.1 – 0.27.0)

These rows were reconstructed when this file was started (2026-09-24) from the
phase ↔ version table in [`docs/versioning.md`](docs/versioning.md), which stays
the authority for what each version marks, and from the merge that bumped the
workspace version on `main`. There are no release tags yet, so a row's date is
the day its version landed on `main`. Each close text lives in the linked PRD
or phase summary.

| Version | Landed on `main` | What it marks | Details |
|---|---|---|---|
| `0.27.0` | 2026-09-23 ([#337](https://github.com/proxenos-systems/proxenos/pull/337)) | gortyn/phase-4 close: mesh agent forwarding | [PRD](docs/prds/gortyn/phase-4-mesh-agent-forwarding.md) |
| `0.26.0` | 2026-09-15 ([#316](https://github.com/proxenos-systems/proxenos/pull/316)) | gortyn/phase-3 close: sandbox ssh-agent brokering | [PRD](docs/prds/gortyn/phase-3-ssh-agent-brokering.md) |
| `0.25.0` | 2026-09-02 ([#294](https://github.com/proxenos-systems/proxenos/pull/294)) | gortyn/phase-2 close: the SSH stream bridge; loopback-only seats behind the mesh | [PRD](docs/prds/gortyn/phase-2-ssh-stream-bridge.md) |
| `0.24.1` | 2026-08-20 ([#235](https://github.com/proxenos-systems/proxenos/pull/235)) | patch: the repo-correctness hardening batch | [PRD](docs/prds/repo-correctness-hardening.md) |
| `0.24.0` | 2026-08-18 ([#226](https://github.com/proxenos-systems/proxenos/pull/226)) | gortyn/phase-1 close: the factor-signed grant plane, ceremony v5 on the phone | [PRD](docs/prds/gortyn/phase-1-capability-grant-model.md) |
| `0.23.0` | 2026-08-18 ([#225](https://github.com/proxenos-systems/proxenos/pull/225)) | gortyn/phase-1 spike close: ADR 0029 ratified by execution | [PRD](docs/prds/gortyn/phase-1-capability-grant-model.md) |
| `0.22.0` | 2026-08-07 ([#168](https://github.com/proxenos-systems/proxenos/pull/168)) | byzantion/phase-10 close: billing & subscription | [PRD](docs/prds/byzantion/phase-10-billing-and-subscription.md) |
| `0.21.0` | 2026-07-22 ([#155](https://github.com/proxenos-systems/proxenos/pull/155)) | byzantion/phase-9 close: writable workspace on all four backends | [PRD](docs/prds/byzantion/phase-9-writable-workspace.md) |
| `0.20.0` | 2026-07-17 ([#72](https://github.com/proxenos-systems/proxenos/pull/72)) | byzantion/phase-8 close: the Firecracker micro-VM tier | [PRD](docs/prds/byzantion/phase-8-firecracker-microvm.md) |
| `0.19.1` | 2026-07-16 ([#70](https://github.com/proxenos-systems/proxenos/pull/70)) | patch: the vLLM backend | [PRD](docs/prds/byzantion/vllm-backend.md) |
| `0.19.0` | 2026-07-16 ([#69](https://github.com/proxenos-systems/proxenos/pull/69)) | byzantion/phase-7 close: the Windows seat | [PRD](docs/prds/byzantion/phase-7-windows-seat.md) |
| `0.18.1` | 2026-07-13 ([#66](https://github.com/proxenos-systems/proxenos/pull/66)) | patch: the adversarial-review fix batch | [versioning.md](docs/versioning.md) |
| `0.18.0` | 2026-07-12 ([#65](https://github.com/proxenos-systems/proxenos/pull/65)) | byzantion/phase-6 close: fleet UI and relay selection | [PRD](docs/prds/byzantion/phase-6-fleet-ui-and-relay-selection.md) |
| `0.17.0` | 2026-07-10 ([#64](https://github.com/proxenos-systems/proxenos/pull/64)) | byzantion/phase-5 close: fleet discovery and the embedded coordinator | [PRD](docs/prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md) |
| `0.16.1` | 2026-07-09 ([#63](https://github.com/proxenos-systems/proxenos/pull/63)) | patch: copyright holder is Proxenos Systems PBC | [versioning.md](docs/versioning.md) |
| `0.16.0` | 2026-07-09 ([#62](https://github.com/proxenos-systems/proxenos/pull/62)) | byzantion/phase-4 close: fleet-aware routing | [PRD](docs/prds/byzantion/phase-4-fleet-aware-routing.md) |
| `0.15.0` | 2026-07-06 ([#61](https://github.com/proxenos-systems/proxenos/pull/61)) | byzantion/phase-3 close: cross-machine identity and audit | [PRD](docs/prds/byzantion/phase-3-cross-machine-identity.md) |
| `0.14.0` | 2026-07-05 ([#57](https://github.com/proxenos-systems/proxenos/pull/57)) | byzantion/phase-2 close: fleet coordination | [PRD](docs/prds/byzantion/phase-2-fleet-coordination.md) |
| `0.13.0` | 2026-07-04 ([#52](https://github.com/proxenos-systems/proxenos/pull/52)) | byzantion/phase-1 close: mesh transport | [PRD](docs/prds/byzantion/phase-1-mesh-transport.md) |
| `0.12.1` | 2026-06-30 (`15a64037`) | patch: post-phase-12 docs de-risk (`future/0031` Path B) | [versioning.md](docs/versioning.md) |
| `0.12.0` | 2026-06-30 ([#46](https://github.com/proxenos-systems/proxenos/pull/46)) | v1.0/phase-12 close: the Windows-native HCS sandbox | [PRD](docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md) |
| `0.11.0` | 2026-06-27 ([#43](https://github.com/proxenos-systems/proxenos/pull/43)) | v1.0/phase-11 close: the Pi and OpenCode harnesses | [PRD](docs/prds/v1.0/phase-11-additional-harnesses.md) |
| `0.10.8` | 2026-06-23 ([#42](https://github.com/proxenos-systems/proxenos/pull/42)) | patch: pre-1.0 release readiness (the defer-`1.0.0` decision) | [PRD](docs/prds/v1.0/pre-1.0-release-readiness.md) |
| `0.10.1`–`0.10.7` | 2026-06-23 ([#41](https://github.com/proxenos-systems/proxenos/pull/41)) | v1.0/phase-10: the Linux app and AppImage (per-milestone patches), then Linux-app polish, the sandbox-capable selfhost and the PR #41 remediation | [PRD](docs/prds/v1.0/phase-10-linux-app.md), [10.5](docs/prds/v1.0/10.5-linux-app-polish.md) |
| `0.9.0` | 2026-06-20 ([#40](https://github.com/proxenos-systems/proxenos/pull/40)) | v1.0/phase-9 close: the LM Studio backend | [PRD](docs/prds/v1.0/phase-9-lmstudio-backend.md) |
| `0.8.2` | 2026-06-15 ([#30](https://github.com/proxenos-systems/proxenos/pull/30)) | patch: CI/CD housekeeping | [versioning.md](docs/versioning.md) |
| `0.8.1` | 2026-06-14 ([#29](https://github.com/proxenos-systems/proxenos/pull/29)) | patch: the 8r cleanup | [PRD](docs/prds/v1.0/8r-cleanup-milestone.md) |
| `0.8.0` | 2026-06-14 ([#28](https://github.com/proxenos-systems/proxenos/pull/28)) | v1.0/phase-8 close: the control-plane app and distribution; v1.0 feature-complete | [PRD](docs/prds/v1.0/phase-8-control-plane.md) |
| `0.7.0` | 2026-06-12 ([#27](https://github.com/proxenos-systems/proxenos/pull/27)) | v1.0/phase-7 close: the unified inference endpoint | [PRD](docs/prds/v1.0/phase-7-endpoint.md) |
| `0.6.0` | 2026-06-11 ([#26](https://github.com/proxenos-systems/proxenos/pull/26)) | v1.0/phase-6 close: the routing engine | [PRD](docs/prds/v1.0/phase-6-routing.md) |
| `0.5.0` | 2026-06-10 ([#25](https://github.com/proxenos-systems/proxenos/pull/25)) | v1.0/phase-5 close: hosted adapters | [PRD](docs/prds/v1.0/phase-5-hosted-adapters.md) |
| `0.4.0` | 2026-06-09 ([#24](https://github.com/proxenos-systems/proxenos/pull/24)) | v1.0/phase-4 close: harness recipes | [PRD](docs/prds/v1.0/phase-4-harness-recipes.md) |
| `0.3.0` | 2026-06-09 ([#24](https://github.com/proxenos-systems/proxenos/pull/24), with `0.4.0`) | v1.0/phase-3 close: network policy, stamped at v1.0/4.5 | [PRD](docs/prds/v1.0/phase-3-network-policy.md) |
| `0.2.0` | 2026-06-08 ([#23](https://github.com/proxenos-systems/proxenos/pull/23)) | v1.0/phase-2 close: the oMLX adapter | [PRD](docs/prds/v1.0/phase-2-omlx-adapter.md) |
| `0.1.0` | 2026-06-07 ([#22](https://github.com/proxenos-systems/proxenos/pull/22)) | v1.0/phase-1 close: the pool registry | [PRD](docs/prds/v1.0/phase-1-pool-registry.md) |
| `0.0.4` | 2026-06-04 (`64608562`) | doc census and housekeeping | [versioning.md](docs/versioning.md) |
| `0.0.3` | 2026-05-21 (`91ea8360`) | the foundation → v1.0 boundary | [versioning.md](docs/versioning.md) |
| `0.0.2` | 2026-05-05 (`f3246861`) | foundation/phase-3 close: the credential broker | [summary](docs/foundation/phase-3-summary.md) |
| `0.0.1` | 2026-04-21 (`e322d383`, the workspace skeleton) | foundation/phases 1–2: identity and the capability system | [1](docs/foundation/phase-1-summary.md), [2](docs/foundation/phase-2-summary.md) |
