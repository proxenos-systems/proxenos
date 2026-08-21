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
  Unset ⇒ hosted `macos-14`.
- **Labels are capabilities, never hostnames** (§3.4/§4.1):
  `self-hosted, proxenos-ci, macos, arm64` — **plus `avf`, held on the
  definitive 2026-08-21 verdict, run `32468515077`**: both live suites
  (`native_macos_vm` boot round-trip AND the daemon
  `sandbox_live_e2e_macos` set including exec-in-guest and the
  real-internet egress pair) green under a real runner session, ZERO
  skips, the streamed exec evidence asserted. Availability alone
  (`kern.hv_support`, the framework on disk) never claims the label — the
  tests self-skip on incapable hosts, so only a selftest verdict may.
  Honest instrument history (six dispatches; the failures were the
  instrument's, never the box's): round 1 hit `gate.sh avf`'s dev-Mac
  assumptions (container engine, unsigned binaries); rounds 2–3 "passed"
  on a guard later shown BLIND to skip markers (libtest captures a passing
  test's stderr); round 4's hardened guard correctly REFUSED the verdict
  over two silently-skipping internet-gated tests; round 5 caught the
  guard's own `--nocapture` line-format regression; round 6 is the verdict
  that stands, on an instrument proven to discriminate in both directions
  against the real pipeline. The `--avf` mode feeds the CI guest-image
  artifact through the prebuilt hatch and does build → sign →
  run-directly; a `gate.sh avf`-shaped CI lane remains a follow-on.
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

## Credential posture (the empty deviation ledger)

The box is CI-only and holds exactly two secrets-adjacent things: the
Actions runner registration (minted on the control node, spent immediately,
never a resident PAT) and its own SSH host keys. Asserted ABSENT on every
run: Bitwarden (app + CLI), `gh` + any gh credentials file (no gh ⇒ no PAT),
private keys under `~/.ssh`, cloud credential dirs, and **any** codesigning
identity — dev bundles are signed by the SEAT at install from the bundled
script, never by CI (§3.6). No passwordless sudo exists; the guarded
`ci.yml` never calls sudo on a self-hosted runner (Gatekeeper stays ON; the
persistent per-code-hash syspolicyd cache plus the warm-up step replace the
hosted lane's `spctl` disable).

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

- **No disk eviction timer yet** — the bootstrap disk floor plus the cache
  report are the only backstops (follow-on: an iac sweep timer like
  frigg's).
- **One runner** serializes PR macos jobs the hosted pool ran in parallel —
  a measured decision at flip time; the variable is the rollback.
- **OS drift is loud, not absorbed**: the box runs a newer macOS than
  hosted `macos-14`; the assert script pins the major and a deliberate
  upgrade bumps the pin in the same change.

## M5 rollout ledger

Each row independently revertible; none entered until the previous is green.

| # | milestone | acceptance criterion | rollback |
|---|---|---|---|
| M5.0 | Box provisioned (homelab-iac scripts): toolchain, credential sweep, runner agent staged | `runner-bootstrap-assert-macos.sh` default mode passes on the box, and FAILS on a dev Mac (the credential checks must fire somewhere) | wipe the box |
| M5.1 | the integration PR merged (`infra/m5-macos-ci-lane` — five serial commits, ONE PR per the parallel-batch protocol: guest-image emulation fix + evidence, resolver exact-match, bootstrap-assert, producer, gate routing; each commit an individually revertible unit), `vars.MACOS_RUNNER` UNSET | CI green hosted proves every guard no-ops; the next main push publishes `proxd-macos-arm64`; `gh attestation verify` passes; a Mac seat completes `selfhost update --from latest`; resolver negative controls pass per-platform | revert the offending commit — the Linux lane is untouched by every one of them |
| M5.2 | ~~Runner registered, var still unset~~ — **DONE 2026-08-21** | **MET:** fulla online, labels `[self-hosted, macOS, ARM64, proxenos-ci]`; selftest default green under the runner session (run `32463441329`); `--avf` took SIX dispatches to a trustworthy verdict — the instrument history is in the Decision section above; the verdict that stands is run `32468515077` (zero skips, exec evidence asserted); `avf` label held via the runner-labels API | `config.sh remove` |
| M5.3 | ~~**Flip** — set the variable~~ — **DONE 2026-08-21** | **Kill criterion (written before the flip):** warm routed `macos` runs ≤ 2× the hosted control (11m48s, run `32461472516` ⇒ ~24 min ceiling); no systematic single-runner queueing beyond ~15 min; wedged/offline ⇒ immediate unset. **MET, decisively:** first routed run **3m27s** (run `32465829757`, target part-warmed by the avf selftest — a truly cold sample was not taken), warm rerun **1m42s**, both on `fulla`, runner identity API-verified. The avf verdict was re-established through the full instrument-hardening sequence, landing on run `32468515077` | unset the variable — instant, independent of the Linux levers |

Follow-ons, not M5: scheduled runner-health workflow · release.yml macOS
bundle twin (`--from <tag>` has no macOS asset until then) · the `avf` lane
(verdict-gated) · iac disk-sweep timer · guest-image build cache.
