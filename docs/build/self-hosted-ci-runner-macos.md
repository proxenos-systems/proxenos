# Self-hosted macOS CI runner (Apple-Silicon Mac mini)

The macOS sibling of [`self-hosted-ci-runner.md`](self-hosted-ci-runner.md)
(frigg — read that first; the caching design, trust reasoning, and go-public
posture carry over and are not restated). This doc records only the macOS
deltas and the M5 rollout ledger. Provisioning lives in homelab-iac
(shell-script vehicle — one Mac does not justify greenfield macOS Ansible);
the hardening-spec references (§3.x principles, §4.1 labels, §4.3
containment, §4.4 bootstrap assertions) are to the operator's runner
hardening spec.

## Decision

- **Exactly one CI job moves: `macos`** (the gate lane). The bundle producer
  `proxd-artifact-macos` stays HOSTED permanently under the same trust
  reasoning as `proxd-artifact-linux`: this runner executes every PR's
  unreviewed code and keeps a warm ignored `target/`, so it must never
  attest a bundle.
- **`vars.MACOS_RUNNER`** is the one-second failover lever, holding a JSON
  label **array** (`["self-hosted","proxenos-ci","macos","arm64"]`), not a
  scalar — the runner is addressed by its capability-label set, and a scalar
  would silently misroute the day any single label lands on another box.
  Unset ⇒ hosted `macos-15`.
- **Labels are capabilities, never hostnames** (§3.4/§4.1):
  `self-hosted, proxenos-ci, macos, arm64` — **plus `avf`, held on the
  definitive 2026-08-21 replacement verdict, run `32515611909`** at
  `df5b9c2`: both live suites
  (`native_macos_vm` boot round-trip AND the daemon
  `sandbox_live_e2e_macos` set including exec-in-guest and the
  real-internet egress pair) green under a real runner session, ZERO
  test-skip markers, the streamed exec evidence asserted, and guest artifact
  `9440004726` bound into the warm Cargo cache key by its immutable id.
  Availability alone
  (`kern.hv_support`, the framework on disk) never claims the label — the
  tests self-skip on incapable hosts, so only a selftest verdict may.
  Honest instrument history (eight dispatches; the failures were the
  instrument's, never the box's): round 1 hit `gate.sh avf`'s dev-Mac
  assumptions (container engine, unsigned binaries); rounds 2–3 "passed"
  on a guard later shown BLIND to skip markers (libtest captures a passing
  test's stderr); round 4's hardened guard correctly REFUSED the verdict
  over two silently-skipping internet-gated tests; round 5 caught the
  guard's own `--nocapture` line-format regression. Round 6 (run
  `32468515077`) is **superseded, not validated**: review found its zero-skip
  guard still blind to the generic `common::create_live` marker used by six
  daemon tests, and its constant prebuilt-image path did not bind Cargo's
  warm build cache to the downloaded artifact id. Round 7 (run
  `32515051485`) fixed both defects and correctly refused, but its bare
  `skipping` match also caught three successful-path guest/kernel/daemon
  diagnostics; both scoped test processes had exited 0 and no test skip was
  present. Round 8 is the replacement verdict: its guard recognizes the
  complete test-skip grammar while excluding those operational messages,
  requires both suite sentinels, and requires the canonical in-guest exec
  evidence. The `--avf` mode feeds the CI guest-image artifact through the
  prebuilt hatch and does build → sign → run-directly; a `gate.sh avf`-shaped
  CI lane remains a follow-on.
- **A warm in-tree `target/`** as the single caching mechanism, same
  trust-domain argument as frigg: only this repo's PR/main code runs here,
  and nothing built here is ever attested. The §4.3 "no preserved `target/`
  across trust domains" tension is resolved the same way frigg's is —
  producer separation, recorded, revisited at go-public together with the
  forked-PR rules.
- **Bootstrap assertions every self-hosted run**
  (`scripts/runner-bootstrap-assert-macos.sh`, §4.4/§3.3): toolchain vs the
  repo pins, platform, virtualization availability, disk floors, and the
  credential-ABSENCE posture below. A capability the box lost fails the job
  loudly; nothing green-by-skips. `runner-selftest.yml` is the manual
  dispatch of the same script (± `--avf`); a scheduled daily runner-health
  workflow is a follow-on (ledger).

## Runtime identity and credential posture

**As built:** `svc.sh` runs as a per-user LaunchAgent in the auto-login
`proxenos` account, and homelab-iac currently records that account as a local
administrator. It has no passwordless sudo and the self-hosted workflow invokes
no sudo, but administrator-group membership is still a least-privilege
deviation, not an isolation boundary. Before fulla is retained as a post-public
trusted-main/manual tier, demote the runner account to a standard user and
re-run both the default and `--avf` selftests. If the service or AVF unexpectedly
requires administrator membership, disable and remove the runner and review
that requirement; do not add passwordless elevation.

The box's **resident at-rest inventory** contains exactly two secrets-adjacent
things: the Actions runner registration (minted on the control node, spent
immediately, never a resident PAT) and its own SSH host keys. Asserted ABSENT on
every run: Bitwarden (app + CLI), `gh` + any gh credentials file (no gh ⇒ no
PAT), private keys under `~/.ssh`, cloud credential dirs, and **any** codesigning
identity — dev bundles are signed by the SEAT at install from the bundled
script, never by CI (§3.6). No passwordless sudo is provisioned; the guarded
`ci.yml` never calls sudo on a self-hosted runner (Gatekeeper stays ON; the
persistent per-code-hash syspolicyd cache plus the warm-up step replace the
hosted lane's `spctl` disable).

A running job also receives an ephemeral `GITHUB_TOKEN`; `ci.yml` limits it to
`contents: read`, but checkout v5 persists it for authenticated Git operations
until post-job cleanup. That is not a resident PAT and does not make untrusted
execution safe. The per-job `sudo -n true` probe detects the broad passwordless
path; provisioning/operator inspection owns the stronger claim that no
command-specific `NOPASSWD` grant exists.

## Divergences from the hosted macos job

Hosted-only (guarded on `runner.environment`): `Swatinem/rust-cache`,
cargo-nextest install, `brew install protobuf z3`, `sudo spctl`. Self-hosted
gains: the no-`-x` checkout + tree reset, and the bootstrap assertions
(placed AFTER the rustup step so a `rust-toolchain.toml` pin bump installs
itself before being asserted). Unconditional in both worlds: the rustup
idiom, the empty guest-image hatch (no container engine on either), the
syspolicyd warm-up, the cache report. The desktop-feature steps are
unchanged — no bun exists in either lane.

## Known limits (accepted at M5)

- **Private-state runner only** — before go-public, unset `MACOS_RUNNER`,
  disable the LaunchAgent, and remove fulla's repo-scoped registration. Public
  PR/merge-queue macOS gates use `macos-15`. A retained fulla tier is
  organization-group-restricted and main-ref-only; JIT registration on the
  same warm auto-login Mac is not a disposable machine.
- **No disk eviction timer yet** — the bootstrap disk floor plus the cache
  report are the only backstops (follow-on: an iac sweep timer like
  frigg's).
- **One runner** serializes PR macos jobs the hosted pool ran in parallel —
  a measured decision at flip time; the variable is the rollback.
- **OS drift is loud, not absorbed**: the box runs a newer macOS than
  hosted `macos-15`; the assert script pins the major and a deliberate
  upgrade bumps the pin in the same change.

## M5 rollout ledger

Each row independently revertible; none entered until the previous is green.

| # | milestone | acceptance criterion | rollback |
|---|---|---|---|
| M5.0 | Box provisioned (homelab-iac scripts): toolchain, credential sweep, runner agent staged | `runner-bootstrap-assert-macos.sh` default mode passes on the box, and FAILS on a dev Mac (the credential checks must fire somewhere) | wipe the box |
| M5.1 | the integration PR merged (`infra/m5-macos-ci-lane` — five serial commits, ONE PR per the parallel-batch protocol: guest-image emulation fix + evidence, resolver exact-match, bootstrap-assert, producer, gate routing; each commit an individually revertible unit), `vars.MACOS_RUNNER` UNSET | CI green hosted proves every guard no-ops; the next main push publishes `proxd-macos-arm64`; `gh attestation verify` passes; a Mac seat completes `selfhost update --from latest`; resolver negative controls pass per-platform | revert the offending commit — the Linux lane is untouched by every one of them |
| M5.2 | ~~Runner registered, var still unset~~ — **DONE 2026-08-21** | **MET:** fulla online, labels `[self-hosted, macOS, ARM64, proxenos-ci]`; selftest default green under the runner session (run `32463441329`); `--avf` took EIGHT dispatches to a trustworthy verdict — the instrument history is in the Decision section above; replacement verdict run `32515611909` selected both suites, rejected the complete test-skip grammar, asserted exec evidence, and bound artifact `9440004726` into the build-cache path; `avf` label held via the runner-labels API | `config.sh remove` |
| M5.3 | ~~**Flip** — set the variable~~ — **DONE 2026-08-21** | **Kill criterion (written before the flip):** warm routed `macos` runs ≤ 2× the hosted control (11m48s, run `32461472516` ⇒ ~24 min ceiling); no systematic single-runner queueing beyond ~15 min; wedged/offline ⇒ immediate unset. **MET, decisively:** first routed run **3m27s** (run `32465829757`, target part-warmed by the avf selftest — a truly cold sample was not taken), warm rerun **1m42s**, both on `fulla`, runner identity API-verified. The avf verdict was replaced after the complete instrument-hardening sequence by run `32515611909`; superseded round-6 run `32468515077` is not evidence for the label | unset the variable — instant, independent of the Linux levers |

Follow-ons, not M5: scheduled runner-health workflow · release.yml macOS
bundle twin (`--from <tag>` has no macOS asset until then) · the `avf` lane
(verdict-gated) · iac disk-sweep timer · guest-image build cache.
