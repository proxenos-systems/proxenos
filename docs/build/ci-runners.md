# CI runners — the fleet at a glance

The developer-facing map of where CI runs and how to operate it. Per-box
design, trust reasoning, and rollout ledgers live in the deep-dives:
[`self-hosted-ci-runner.md`](self-hosted-ci-runner.md) (frigg + the guest
pool) and [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md)
(the Mac). This page only answers: which lane runs where, which lever moves
it, and what to check when something queues.

## Lanes and levers

| ci.yml job | runs on | lever (repo variable) | unset ⇒ |
|---|---|---|---|
| `linux` | guest pool on frigg (hlin/syn) | `vars.LINUX_RUNNER` | `ubuntu-latest` |
| `linux-app-build` | guest pool (ubuntu-22.04 container) | `vars.LINUX_APP_RUNNER` | `ubuntu-22.04` |
| `macos` | fulla | `vars.MACOS_RUNNER` (JSON label ARRAY) | `macos-14` |
| `windows` | hosted (clippy tripwire) | — (baldur lane pending, M6) | `windows-latest` |
| `preflight`, `app`, `license`, `ee`, `docs-tracker`, `agent-hooks` | hosted always | — | — |
| `guest-image-macos`, `proxd-artifact-linux`, `proxd-artifact-macos` | HOSTED permanently (trust tier: bundle producers never run on PR-touched hardware) | — | — |
| nightly cache refresh | per-member fan-out | `vars.LINUX_POOL_MEMBERS` | — |

Every lever is an instant, deploy-free rollback: unset the variable and the
lane is hosted again on the next run. The levers are independent.

## The boxes

| box | labels | lanes | deep-dive |
|---|---|---|---|
| frigg (bare metal) | `[self-hosted, Linux, X64, frigg-ci]` | legacy label, cutover complete to the guests | `self-hosted-ci-runner.md` |
| hlin / syn (VM guests on frigg) | `linux-vm, nested-kvm, host-frigg, guest-<name>` | `linux`, `linux-app-build`, nightly refresh | `self-hosted-ci-runner.md` (Phase 2 + nightly sections) |
| fulla (Mac mini, arm64) | `[self-hosted, proxenos-ci, macos, arm64, avf]` (`avf` claimed on the recorded 2026-08-21 verdict) | `macos` gate lane | `self-hosted-ci-runner-macos.md` |
| baldur (Windows, PENDING — M6) | TBD (`hcs` capability per the hardening spec) | hermetic Windows tests + live HCS, behind the §5.1 lane | not yet written |

Labels are CAPABILITIES, never hostnames (a hostname appears only in ops
docs). `.github/actionlint.yaml` mirrors the label set for local linting.

## Operating notes

- **Runner health (macOS):** dispatch `runner-selftest.yml` (Actions → Runner
  selftest → Run workflow). Default mode runs the §4.4 bootstrap assertions
  under a real runner session; the `avf` input additionally runs the live AVF
  self-test. A dispatch that sits QUEUED means no online runner carries the
  label set — the runner is offline or mislabeled; cancel and look there
  (GitHub queues forever rather than failing an unsatisfiable runs-on).
- **A wedged self-hosted job** is bounded by `timeout-minutes` (linux 45,
  macos 60). If a box wedges repeatedly: unset its lever, then debug.
- **Bundle consumption:** `selfhost update --from latest` resolves the
  newest main run whose `proxd-artifact-<os>` job succeeded — per-platform,
  exact job-name match. Producers are hosted-only by trust design.
- **Credential posture:** no runner holds a PAT, signing identity, or
  password store. fulla asserts ABSENCE on every run (bootstrap step);
  registration tokens are minted on the control node and spent immediately
  (homelab-iac `scripts/provision-macos-runner.sh`, the guest playbooks).
- **Measured baselines:** `linux` warm 472–625s on the pool vs 1585s hosted;
  `macos` on fulla 3m27s first routed run (target part-warmed by the avf
  selftest; a truly cold sample was not taken) and 1m42s warm rerun, vs the
  11m48s hosted control (run `32461472516`). Kill criteria and samples: the
  per-box ledgers.

## Adding a box (the shape to follow)

1. Provision + credential-sweep it (homelab-iac; script or playbook).
2. Write/extend the platform bootstrap-assert script (§4.4) and prove it
   discriminates (it must FAIL somewhere real).
3. Register with capability labels only; NO routing variable set.
4. Prove the lane green on hosted with every self-hosted guard a no-op.
5. Selftest under a real runner session; claim capability labels only on a
   recorded passing verdict.
6. Flip the lane's variable with a kill criterion written down first.
