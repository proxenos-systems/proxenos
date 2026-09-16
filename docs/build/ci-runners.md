# CI runners — the fleet at a glance

The developer-facing map of where CI runs and how to operate it. Per-box
design, trust reasoning, and rollout ledgers live in the deep-dives:
[`self-hosted-ci-runner.md`](self-hosted-ci-runner.md) (frigg + the guest
pool), [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md)
(the Mac), and
[`self-hosted-ci-runner-windows.md`](self-hosted-ci-runner-windows.md)
(the Windows lane, and the retired Windows box). This page only answers: which lane runs where, which lever moves
it, and what to check when something queues.

## Lanes and levers

| job (workflow; bare = ci.yml) | runs on | lever (repo variable) | unset ⇒ |
|---|---|---|---|
| `linux` | guest pool on frigg (hlin/syn) | `vars.LINUX_RUNNER` | `ubuntu-latest` |
| `linux-app-build` | guest pool (ubuntu-22.04 container) | `vars.LINUX_APP_RUNNER` | `ubuntu-22.04` |
| `macos` | fulla | `vars.MACOS_RUNNER` (JSON label ARRAY) | `macos-14` |
| `windows` | hosted `windows-latest` — the FULL hermetic gate on either arm (#321); **no self-hosted Windows runner is registered** (baldur retired 2026-09-16) | `vars.WINDOWS_RUNNER` (JSON label ARRAY) — **UNSET** | `windows-latest` |
| `preflight`, `app`, `license`, `ee`, `docs-tracker`, `agent-hooks` | hosted always | — | — |
| `guest-image-macos`, `guest-image-windows`, `proxd-artifact-linux`, `proxd-artifact-macos`, `proxd-artifact-windows` | HOSTED permanently (trust tier: bundle producers never run on PR-touched hardware) | — | — |
| the same five jobs (`branch-bundles.yml`, `workflow_dispatch` only) | HOSTED permanently (same producer trust tier; opt-in, UNATTESTED by design — the deliberate contrast with the attested producer row above) | — | — |
| nightly cache refresh | per-member fan-out | `vars.LINUX_POOL_MEMBERS` | — |

Every lever is an instant, deploy-free rollback: unset the variable and the
lane is hosted again on the next run. The levers are independent.

**Visibility boundary.** This table describes the current private-repository
routing. Before public launch, delete `LINUX_RUNNER`, `LINUX_APP_RUNNER`,
`MACOS_RUNNER`, and `WINDOWS_RUNNER`, and clear `LINUX_POOL_MEMBERS`; then
disable and remove every repo-scoped runner. All `pull_request` and
`merge_group` gates run hosted. Hardware may return only in the reviewed-main
or manual tier, or as a clean disposable worker, defined by the
[fleet go-public design](self-hosted-ci-runner.md#the-go-public-transition-fleet-wide).
Labels and these failover variables select capacity; neither authorizes
untrusted code.

## The boxes

| box | labels | lanes | deep-dive |
|---|---|---|---|
| frigg (bare metal) | `[self-hosted, Linux, X64, frigg-ci]` | legacy label, cutover complete to the guests | `self-hosted-ci-runner.md` |
| hlin / syn (VM guests on frigg) | `linux-vm, nested-kvm, host-frigg, guest-<name>` | `linux`, `linux-app-build`, nightly refresh | `self-hosted-ci-runner.md` (Phase 2 + nightly sections) |
| fulla (Mac mini, arm64) | `[self-hosted, proxenos-ci, macos, arm64, avf]` (`avf` claimed on the recorded 2026-08-21 verdict) | `macos` gate lane | `self-hosted-ci-runner-macos.md` |

No Windows box: baldur (runner id 26) served the `windows` lane
2026-08-23 → 2026-09-16 and was retired for hardware reclamation once the
hosted arm reached parity; its registration is deleted. The lane's
self-hosted steps stay in `ci.yml`, `if:`-guarded and dormant. **Re-adding
Windows hardware** is a speed decision, not a coverage one — hosted runs the
same five commands — and follows "Adding a box" below from a clean install;
the operator's spare Windows machine (saga) is the named candidate if hosted
wall time becomes the bottleneck.

Labels are CAPABILITIES, never hostnames (a hostname appears only in ops
docs). `.github/actionlint.yaml` mirrors the label set for local linting.

## Operating notes

- **Runner health (macOS / Windows):** dispatch `runner-selftest.yml` or
  `runner-selftest-windows.yml` (separate files so one platform's dispatch
  never queues against the other's offline box). Both run the §4.4 bootstrap
  assertions under a real runner session; the macOS `avf` input additionally
  runs its recorded live capability self-test. Windows deliberately has no
  privileged dispatch until the rejected scheduled-task boundary is
  redesigned. A dispatch that sits QUEUED means no online runner carries the
  label set — the runner is offline or mislabeled; cancel and look there
  (GitHub queues forever rather than failing an unsatisfiable runs-on).
  **`runner-selftest-windows.yml` currently has no runner to land on** —
  a dispatch will queue until a Windows box is registered again.
- **Windows:** hosted only. Mjolnir is a separate Windows artifact-consumer
  seat, never a runner; its missing install/update/rollback/promote support
  remains an independent follow-up. Live HCS remains manual on Mjolnir and
  `hcs` remains unclaimed.
- **Actions cache budget:** 10 GB per repository, LRU-evicted, each entry
  scoped to the ref that wrote it. `cache-cleanup.yml` deletes a pull
  request's entries when it closes, since a closed PR's cache can never be
  restored again but would otherwise out-rank older live entries under LRU.
  The gate jobs do NOT cache on main: `preflight` skips their post-merge run
  whenever the merge tree equals the tested PR-head tree, so a PR's first
  push is cold and later pushes restore its own entries.
- **A wedged self-hosted job** is bounded by `timeout-minutes` (linux gate 45,
  macos gate 60, windows gate 60; the manual Windows selftest is 90). If a box
  wedges repeatedly: unset its lever, then debug.
- **Bundle consumption:** `selfhost update --from latest` resolves the
  newest main run whose `proxd-artifact-<os>` job succeeded — per-platform,
  exact job-name match. Producers are hosted-only by trust design.
  `--from run:<id>` / `branch:<name>` install a pre-merge branch bundle
  instead — UNATTESTED by design, so every invocation requires the explicit
  `--accept-unattested` ack; checksums, os/arch, and the manifest commit
  (cross-checked against the run's head sha) still verify, and `status`
  shows the provenance. A branch-bundles run is never selected by `latest`
  (that resolver filters on ci.yml + main, and the attestation verify is
  the fail-closed backstop).
- **Branch bundles (opt-in, pre-merge fleet testing):** dispatch with
  `gh workflow run branch-bundles.yml --ref <branch>`; a re-dispatch on the
  same branch cancels its stale in-flight run. The lane is cache-READ-ONLY
  (it restores main's kernel + rust caches, never writes), so a branch
  Windows guest build is ~5 min while `build-kernel.sh` is untouched and a
  full ~21-min kernel rebuild on every dispatch once it is edited. No
  attestation is minted — the drift/coupling contracts live in the workflow
  file headers.
- **Credential posture:** no runner holds a PAT, signing identity, or
  password store. fulla asserts ABSENCE on every run (bootstrap step);
  registration tokens are minted on the control node and spent immediately
  (homelab-iac `scripts/provision-macos-runner.sh`, the guest playbooks).
- **Measured baselines:** `linux` warm 472–625s on the pool vs 1585s hosted;
  `macos` on fulla 3m27s first routed run (target part-warmed by the avf
  selftest; a truly cold sample was not taken) and 1m42s warm rerun, vs the
  11m48s hosted control (run `32461472516`). `windows` on baldur 2m26s
  warm; hosted 37.6 min cold (run `35062377592`: clippy 7.2, nextest 22.2 of
  which 5.4 is test execution, rustdoc 2.8, cache save 3.9), and on a cache
  hit clippy fell to 2.6 min with a 55 s restore — the warm nextest sample
  was cancelled before completing. Kill criteria and samples: the per-box
  ledgers.

## Adding a box (the shape to follow)

1. Provision + credential-sweep it (homelab-iac; script or playbook).
2. Write/extend the platform bootstrap-assert script (§4.4) and prove it
   discriminates (it must FAIL somewhere real).
3. Register with capability labels only; NO routing variable set.
4. Prove the lane green on hosted with every self-hosted guard a no-op.
5. Selftest under a real runner session; claim capability labels only on a
   recorded passing verdict.
6. Flip the lane's variable with a kill criterion written down first.
