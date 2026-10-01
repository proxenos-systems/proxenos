# Changelog

Notable changes to Proxenos, newest first. The workspace follows SemVer and is
pre-`1.0`: a phase close bumps the minor, and patches carry fixes between
closes ([`docs/versioning.md`](docs/versioning.md)).

**Maintenance.** A user-visible change adds its entry under **Unreleased** in
the commit that makes it: what changed, and what an operator has to do about
it. The commit that bumps the workspace version moves those entries under a new
`## <version> — <date>` heading.

## Unreleased

### Added

- **A sandbox's SSH signature can wait for your Touch ID (macOS).** When a
  sandbox's agent asks this seat's own agent door to sign with a key that
  only a human-in-loop grant (an "allowance", signed on the phone) covers,
  and the sandbox may ask (its agent-brokering capability says `prompt` —
  a recipe's `--agent-approval prompt`, or the same capability supplied at
  a raw create), and a Touch ID factor is enrolled
  (`proxenos-approval enroll`), and grant enforcement is `on`, proxd now
  shows a Touch ID sheet instead of refusing. The sheet names what is being
  signed (the destination by its host key in your own `known_hosts` or pin
  store, the user or the git namespace), the sandbox and its recipe, the
  key and the allowance; a touch signs, Cancel refuses
  `approval_declined`, and no answer within `[approval] timeout_secs`
  (default 30) refuses `approval_timeout`. Each ask spends one use of a
  finite allowance, answered or not. Keys a standing grant covers sign as
  before, with no sheet, and are listed first. At `audit` nothing is
  shown: the sign proceeds and the chain records that it would have
  asked; at `off` nothing changes. A sandbox that may not ask (the default
  `deny`, or no enrolled factor, or a Linux seat) is refused
  `prompt_unavailable` for such a key, and at `on` it is now listed to it
  with the comment `proxenos: some uses may not be available to this
  sandbox; why: /run/proxenos/agent-refusal` (`… may need human approval
  …` where it can ask) so the refusal says where to look. Mounts that
  forward to another seat are unchanged.
- **A sandboxed agent can read why the brokered SSH agent refused it.** A
  sandbox whose agent socket this seat's own agent door serves (not a mount
  that forwards to another seat) now has `/run/proxenos/agent-refusal`: one
  line holding the door's latest refusal, whatever the reason —
  `proxenos-agent-refusal/1 at=<UTC second> reason=<registered reason>
  key=<fingerprint of the key the request named, or -> timeout_secs=<the
  approval timeout for a refused Touch ID ask, or -> meaning="<fixed
  explanation>"`. The ssh-agent protocol's failure reply
  carries no text, so this file is how a harness learns, say, that no grant
  covers its key. Every field is a registered string or a fixed explanation;
  nothing the sandbox sent reaches the file except the fingerprint of the
  key it named. The file is absent until the first refusal, and each later
  refusal replaces it (a byte-identical line within the same second is left
  as it is). On the container tier proxd writes it into the sandbox's
  read-only control directory before it answers the refusal, and nothing in
  the sandbox can write it. On the AVF and Firecracker tiers it arrives over
  the control channel and is written by the guest's entrypoint, so it needs
  a guest image built from this release; an older image logs the new frame
  and ignores it. Windows (HCS) sandboxes have no agent door and no file.
- **Recipes carry an SSH-agent approval setting, `deny` by default.**
  `recipe register --agent-approval prompt` declares that the recipe's
  agent door may ask this seat's operator to approve a signing request
  (the Touch ID entry above); `recipe get` and `recipe list` print it as
  `agent_approval`, and the agent-brokering capability a launch issues
  carries the same setting. proxd refuses `prompt` on a recipe without
  agent brokering or beside a forward target, and refuses a value it does
  not know. Existing recipes and capabilities read as `deny` and are
  unchanged byte for byte, so their content hashes do not move; the desktop
  app has no control for the setting yet and keeps it when it saves a
  recipe.

### Fixed

- **A hosted-inference or fleet-SSH request that disconnects while its
  grant is checked no longer loses its audit row.** Both checks already
  finished spending a counted grant use after the caller went away, but
  the caller wrote the `grant.allowed` row. A request cancelled while the
  ledger was busy could therefore consume one use with no record. The row
  is now written by the same background task that spends the use (the
  gortyn/6 security Codex review, SC-Q04).

## 0.28.0 — 2026-09-28

### Added

- **A sandbox can SSH to a fleet seat its recipe declares.** A sandbox
  launched from a recipe declaring `<uuid>.mesh` (on a seat armed `on`) can
  now run `ssh user@<uuid>.mesh`. proxd's egress proxy hands the connection to
  the same mesh dialer the host's `ssh <uuid>.mesh` uses, never to DNS, and
  checks the seat's host key against the host's pin store. The sandbox never
  pins a seat: dial it once from the host first. The target admits the
  sandbox as the dialing seat, under that seat's `ssh-admission` grant, and
  the brokered agent signs only under an `ssh-signing` grant for the
  destination. A sandbox holds at most 4 such connections at once. A refusal
  before proxd contacts the seat is a `403` whose `network.connection_denied`
  reason says why: `destination_not_in_policy` (not declared),
  `mesh_seat_unpinned`, `mesh_self_target`, `mesh_stream_limit`,
  `mesh_unavailable` (no mesh on this seat), `internal` (the pin store could
  not be read), or a capability reason. Once proxd has dialed, a failed dial, a pin removed in
  the meantime, or a host key that no longer matches the pin (a rotated seat
  key, say) answers `502` and closes with no data; proxd writes no pin. For a
  rotated key: remove the pin on the host (`ssh-keygen -R <uuid>.mesh -f
  <state_dir>/ssh/host-pins`), dial the seat once from the host, then
  relaunch the sandbox. How to declare a seat, log in, run `remote-gate` from
  the sandbox and use a host alias (`~/.ssh/config` in the sandbox is not
  read; use `ssh -F`): `docs/architecture/harness-recipes.md` §"Declaring a
  fleet seat".
- **proxd says why a sandbox lost its egress, once per capability.** A
  sandbox's network capabilities are bound to the session that launched it,
  so when that session closes, every connection the sandbox then makes is
  refused `capability_revoked` — silently, apart from the audit rows. proxd
  now logs one WARN per revoked capability (the `NetworkPolicy`, and the
  `SshDial` for its declared fleet seats), naming the capability, what its
  loss refuses and the recorded revoke reason, with the remedy if the
  launching session closed: relaunch it from a session that stays open
  ([future/0073](docs/future/0073-session-bound-network-policy-outlives-nothing.md)).

### Changed

- **A `.mesh` destination must name exactly one fleet seat.** The `.mesh`
  suffix is reserved for fleet seats (gortyn/phase-5). A recipe or a
  `NetworkPolicy` capability may declare one only as `<uuid>.mesh` (the
  seat's device uuid, hyphenated), over `ssh`, on port 22. `recipe register
  --ssh`, the app, `IssueCapability` and attenuation refuse anything else:
  `*.mesh`, a name such as `odin-dev.mesh`, the 32-hex uuid form, another port
  or protocol. A recipe stored before this rule still lists but cannot launch,
  and the app will not edit or toggle it in place: remove it and register a
  corrected one.
- **A recipe declaring a fleet seat launches only on a seat armed `on`.** A
  recipe with a `<uuid>.mesh` destination registers at any grant posture, but
  `recipe launch` refuses it (`bad_request`, naming the posture and the arming
  runbook) unless this seat's `[grants] enforce` is `on`. At `on` the launch
  pre-issues an `SshDial` capability for exactly the declared seats. Such a
  destination is recipe-only: a raw `SandboxCreate` carrying one is refused.
- **A sandbox trusts a declared fleet seat's host key only from the host's pin
  store.** For a `<uuid>.mesh` destination, the sandbox's derived
  `known_hosts` carries exactly the keys the host pinned for that seat. Your
  own `known_hosts` lines can still revoke a key for it, but no line of yours,
  wildcard or `@cert-authority` included, vouches for it. Your lines for other
  destinations keep working exactly as before. A seat the host has not pinned
  gets a proxd WARN at launch: dial it once from the host (`ssh <uuid>.mesh`),
  then relaunch. The launch-time WARN that nothing in your known_hosts vouches
  for a destination now names only ordinary destinations declared `ssh` or
  `tcp`, never a seat or an HTTPS-only host. It still checks the file as a
  whole: a line for an HTTPS-only host suppresses it even when a declared ssh
  host has none (an ssh client that keeps the injected
  `StrictHostKeyChecking yes` still refuses that host).
- **A recipe launch whose sandbox create fails revokes what it pre-issued.**
  `recipe launch` mints a sandbox's capabilities before it asks the backend to
  create the sandbox. When the create fails, those capabilities are now
  revoked before the error returns (they used to wait for the session to
  close). A backend can fail after the sandbox has started (after a transient
  audit-store fault, say), and the sandbox would otherwise keep a working
  network policy and fleet-seat dial capability
  ([future/0155](docs/future/0155-a-create-that-fails-after-registration-leaves-a-running-sandbox.md)
  records the rest).
- **A sandbox's signing verdicts name the sandbox in the audit log.** When a
  sandbox signs through its brokered SSH agent, the `grant.allowed` and
  `grant.denied` rows now carry that sandbox in `actor_sandbox`; before, they
  joined to it only by sitting next to its `agent.request` row. The same
  column is set on the dialer's `ssh.stream_closed` row for a stream a sandbox
  opens to a fleet seat. The inference endpoint's egress-grant rows still name
  no sandbox ([future/0150](docs/future/0150-grant-denied-rows-carry-no-actor-sandbox.md)).
  Nothing to do.
- **An `ssh-admission` grant now also admits that seat's sandboxes.** A
  target seat cannot tell a sandbox's connection from the dialing seat's own:
  both arrive as the dialing seat. So on a dialing seat armed `on`, every
  installed `ssh-admission` grant for it also admits the sandboxes there whose
  recipes declare the target. The gortyn/5 ceremony re-presented the four
  affected grants under new ids that say so (`…-incl-sandboxes-3`). What a
  sandbox may sign is still decided by the dialing seat's `ssh-signing`
  grants.
- **Dialing your own seat over fleet SSH is refused as a mistake.**
  `ssh <this seat's uuid>.mesh` on the host used to answer `unavailable`,
  because the mesh cannot connect a seat to itself; it now answers
  `bad_request` ("a seat never dials itself") before anything is dialed. A
  sandbox's CONNECT to its own seat is refused `mesh_self_target`.

## 0.27.2 — 2026-09-28

### Added

- **proxd logs `host_resumed` when its host was asleep.** A seat on a laptop
  drops off the mesh while the machine sleeps, and each wake logs a burst of
  relay and peer resets that read like a relay fault. proxd now logs
  `INFO mesh: host_resumed slept_secs=… resumed_at=…` at the wake, just before
  that burst, on macOS and Linux (Windows is likely blind:
  [future/0154](docs/future/0154-host-resume-detector-is-likely-blind-on-windows.md)).
  Nothing to do.
- **The Fleet pane shows when this seat's host last woke.** A new "Host last
  woke" row reads, for example, "3m ago (asleep 9h)", so peers all going
  `gone` at once can be matched to the Mac having slept. It rides a new
  mesh-status field (tag 98, field 11), which `proxenos-test-client fleet
  status` also prints.

### Changed

- **A model served only by an unreachable mesh peer is a `503`, not a `404`.**
  When every pool for the requested model sits on a peer that is asleep or
  offline, the inference endpoint answers `503` naming the peer (for example
  "model `qwen` is served only by mesh peer odin (c41d6486), unreachable right
  now"). The old `404 no eligible pool for this model` read as a pool-config
  fault, and clients never retry a 404; they do retry a 503. The remaining
  `404`'s count now covers only pools for the requested model. Nothing to do.
- **Dependencies: iroh 1.0.1 → 1.2.0, vendored with one patch.** The mesh
  transport now builds from `third_party/iroh`, which is iroh 1.2.0 from
  crates.io plus the one-line fix below, pinned to exactly `=1.2.0`
  ([invariants.md](docs/architecture/invariants.md), the iroh pin bullet).
  The lock also moves `noq` to 1.3.0 and drops `hickory-resolver` for
  `n0-dns-resolver`. Nothing to do.

### Fixed

- **A mesh seat no longer floods the network and runs out of memory after
  losing its relay.** When a seat that dials peers lost its relay (a relay
  outage, or the seat's own network dropping), iroh could start re-queueing
  the same path-open on every retry. proxd then used several cores, sent tens
  of thousands of tiny UDP packets a second at one peer, grew to tens of GB,
  and every new connection to that peer timed out (`fleet-view pull failed …
  dial timed out`). Until now the only cure was restarting proxd. The vendored
  iroh queues each such path-open once
  ([`future/0121`](docs/future/0121-iroh-upstream-path-open-spin-and-relay-token-refresh.md)
  part A). Nothing to do.

## 0.27.1 — 2026-09-24

### Added

- **The `hermes` harness recipe.** `recipe register --harness hermes` builds a
  brokered [Hermes Agent](https://github.com/NousResearch/hermes-agent) recipe:
  keyless, OpenAI-compatible, on the VM floor. It can be registered but is not
  seeded. The setup installs the pinned release (`v2026.9.21`) into the harness
  folder once, then points Hermes at the broker on every launch. Register it
  with `--model` naming a tool-calling model whose context window is at least
  131,072 tokens. See
  [`harness-recipes.md`](docs/architecture/harness-recipes.md) §Hermes.

### Changed

- **Breaking (CLI):** `recipe register --tier separate-kernel` is now
  `--tier virtualized`, with no alias; the old value is refused. Recipes
  already registered are unaffected, because they store the tier, not the
  word. The wire and code identifiers (`ISOLATION_TIER_SEPARATE_KERNEL`,
  `IsolationTier::SeparateKernel`) are unchanged.
- **`recipe register --interactive --tier virtualized` is accepted.** The
  Claude Code subscription runbook now covers the VM tier (operator decision,
  2026-09-24), so the interactive-broker variant can request the VM floor; it
  still defaults to the container tier. The runbook itself is rewritten: log
  in with `/login` inside the guest (on macOS the host's login is in the
  Keychain and cannot be mounted), use the OpenAI flavor so Claude Code keeps
  its own inference on the subscription, and allow `api.anthropic.com`,
  `claude.ai` and `platform.claude.com`. See
  [`harness-recipes.md`](docs/architecture/harness-recipes.md)
  §`claude-code-subscription`.

### Fixed

- **Security: the seeded recipes no longer allow `*.github.com`.** The
  `claude-code`, `pi` and `opencode` seeds' egress was `registry.npmjs.org`,
  `github.com` and `*.github.com`. Egress checks host and port, not the
  protocol inside the tunnel, so the glob also allowed `ssh.github.com:443`,
  GitHub's SSH endpoint on port 443. A sandbox launched with
  `--agent-brokering` from one of these recipes could therefore sign in to
  GitHub with a key a seat grant authorizes for GitHub, without the recipe
  declaring `github.com:22`. The seeds now allow `registry.npmjs.org` and
  `github.com` only (their installs use nothing else), and existing installs
  flip their unmodified seeded rows on the next daemon start.
  **What to do:** a recipe you registered from the `claude-code` base
  (`recipe register`, including `--interactive`) before this release keeps
  `*.github.com`; if it matters to you (above all if it has
  `--agent-brokering`), `recipe remove` it and register it again. A seeded
  recipe you edited is left alone, and the daemon logs a warning naming it.
  ([`future/0148`](docs/future/0148-the-brokered-bases-github-glob-admits-github-ssh-on-443.md))
- **A sandbox that would boot without its mounts is now refused.** On the VM
  tiers each recipe `extra_env` entry rides the guest kernel's command line,
  and the kernel keeps only 2,047 bytes of it, dropping the rest from the end,
  where the mount tokens are. A longer line used to boot without its
  workspace or harness folder and report nothing (on Linux's micro-VM tier,
  where Firecracker adds 95 bytes of its own, it failed to start with an
  unclear error instead). Launching one now fails with `bad_request`, naming
  the line's length and `extra_env` as the thing to shorten. Every recipe
  Proxenos builds fits with at least 500 bytes to spare.
  ([`future/0144`](docs/future/0144-a-guest-kernel-command-line-past-2048-bytes-loses-its-mount-tokens.md))
- [`tools/offload/README.md`](tools/offload/README.md) no longer says a
  brokered recipe injects `PROXENOS_ENDPOINT`; nothing does. To run `offload`
  inside a sandbox, set `PROXENOS_ENDPOINT=http://127.0.0.1:52002` in the
  recipe's `extra_env`.
- **App:** the Recipes pane labels a VM-floor recipe `virtualized`, the CLI's
  word, instead of `micro-VM`, which was wrong on macOS and Windows; off Linux
  a container-tier recipe is labelled `virtualized` too, because it runs the
  same VM there. The Grants pane now names ssh signing among the live
  enforcement points; it listed only inference egress and ssh admission.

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
