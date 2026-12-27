# Windows CI lane (self-hosted runner saga; baldur retired, returning)

> **Since 2026-12-21 the lane runs on GitHub's Windows machines.** The operator unset `vars.WINDOWS_RUNNER`.
> saga is still registered and takes no gate job until the lever is set again. The rest of this page, the
> 2026-09-21 state below included, describes the lane as it was before that.

> **Current state (2026-09-21).** The `windows` lane routes to **saga**
> (runner id 27) via `vars.WINDOWS_RUNNER`, flipped 2026-09-21T07:54:14Z
> after its selftest passed 30/30 (M6.6 below). saga is a stopgap: baldur
> (runner id 26) was retired 2026-09-16 for hardware reclamation (M6.5) and
> returns once more DDR5 turns up; its DHCP reservation is held.
>
> Both arms run the FULL hermetic gate — full-workspace clippy with
> `proxenos-prover`, nextest, doctests, rustdoc and the §5.1 report — so
> unsetting the variable is a neutral failover to hosted, never a coverage
> downgrade (#321). A Windows box is therefore a SPEED decision: 2m26s warm
> on baldur against ~39 min cold hosted.
>
> **Windows Home is sufficient**, and saga proves it. The gate makes no HCS
> call, and enabling `VirtualMachinePlatform` satisfies the `vmcompute`
> and `computecore` assertions; Hyper-V Administrators exists on Home with no
> members, so the provisioner's `Get-LocalGroupMember -ErrorAction Stop` passes
> rather than throwing. Full Hyper-V and `vmms` are Pro-only and not needed.
>
> Everything below the next paragraph is the M6 design and ledger; its
> security findings (the rejected SYSTEM task, the one-shot registration)
> bind every Windows runner, saga included.

The Windows sibling of [`self-hosted-ci-runner.md`](self-hosted-ci-runner.md)
(frigg) and [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md)
(fulla) — read those first; the caching design, trust reasoning, and
go-public posture carry over and are not restated. This doc records only
the Windows deltas and the M6 rollout ledger. Provisioning lives in
the infra repo (`scripts/provision-windows-runner.sh` — a control-node shell
vehicle whose Windows payloads are ASCII PowerShell sent over SSH); the
hardening-spec references (§3.x principles, §4.1 labels,
§4.3 containment, §4.4 bootstrap assertions, §5.1 the Windows test lane)
are to the operator's runner hardening spec. The governing spec item is
**§5.1 — "Execute Windows tests automatically"**, the audit's critical
gap: before this lane, no Windows test had ever executed in CI.

## Decision

- **Exactly one CI job moves: `windows`** (the gate lane), and it CHANGES
  SHAPE when routed: hosted it stayed the byzantion/7.3 check/clippy
  tripwire (§5.1.6, prover excluded — no libz3 on the hosted image) until
  #321 installed the same pinned z3 there and gave both arms the full gate;
  self-hosted it runs the FULL hermetic gate — clippy WITH
  `proxenos-prover` (z3 5.1.0 provisioned; §5.1.2 says the exclusion may
  never be silent), `cargo nextest run --workspace --profile ci`,
  doctests, rustdoc. **Execution truth for hermetic `cfg(windows)` tests
  is this lane once routed — no longer the Mjolnir dev box** (the §5.1
  acceptance line; Mjolnir remains the interactive dev/fleet seat). The
  bundle producer `proxd-artifact-windows` stays HOSTED permanently under
  the same trust reasoning as both sibling producers.
- **`vars.WINDOWS_RUNNER`** is the one-second failover lever (for jobs queued
  after the unset; a queue entry whose job already waits is dequeued and
  enqueued again with fresh merge words, its run cancelled, or left to the
  queue's 120-min check timeout) — a JSON
  label **array** (`["self-hosted","proxenos-ci","windows","x64"]`), the
  MACOS_RUNNER idiom for the same reasons. Unset ⇒ hosted
  `windows-latest`. It is an operational routing lever, not an authorization
  boundary: any reviewed workflow can request runner labels directly.
- **Labels are capabilities, never hostnames** (§3.4/§4.1):
  `self-hosted, proxenos-ci, windows, x64`. The **`hcs` label remains
  unclaimed**. Availability (vmcompute running, computecore.dll present)
  never claims it, and no automated verdict exists until the privileged
  boundary described below is redesigned and reviewed.
- **The Actions service runs exactly as `NT AUTHORITY\NETWORK SERVICE` and
  stays UNELEVATED.** PR code never holds an admin token. Review round 2
  rejected the first on-demand SYSTEM-task design before runner registration:
  live inspection found `C:\proxenos-ci` and the task body inherited
  `Authenticated Users:Modify`, while `hcs-work` also granted Network Service
  Modify. The installed task itself happened to have a SYSTEM/Administrators
  DACL (so Network Service could not yet run it), but making the intended
  workflow functional would have joined a runner-replaceable body to a SYSTEM
  trigger. Independently, its work order selected checkout code and binaries
  to execute as SYSTEM and its result lived in the same runner-writable tree.
  A workflow-side main-ref check cannot protect a machine-wide task from
  another job running as the same service principal. Provisioning unregisters
  the prototype and removes its legacy tree; this repository exposes no
  privileged Windows selftest path. It must never be restored by granting task
  ACLs or weakening a verdict guard; a replacement is a separate security
  design.
- **Registration is a one-shot privilege transition, not a convergent admin
  operation.** Immediately before the only elevated `config.cmd` execution,
  the control-node provisioner downloads the pinned runner archive again,
  verifies its SHA-256, extracts it under an exact Administrators/SYSTEM-only
  DACL at `C:\ProgramData\pxr`, compares the placed tree with the verified
  manifest, and creates an administrator-owned persistent exposure seal. The
  runner first registers with GitHub's supported
  [`--no-default-labels`](https://docs.github.com/en/actions/how-tos/manage-runners/self-hosted-runners/use-in-a-workflow)
  mode and only an unguessable
  transaction label, so no ordinary `self-hosted`/Windows/proxenos selector
  can dispatch a job during the account and service checks. The control node
  binds the resulting API id to that label, proves the exact Network Service
  service and local-group posture, then replaces the private label with
  exactly `self-hosted, proxenos-ci, windows, x64`. Once activation begins,
  every future elevated provisioning invocation refuses the persistent seal,
  runner service/process/configuration markers, or runner-created local
  group. Rollback disables/stops the local surface through trusted Windows
  APIs and deletes only the transaction-bound GitHub runner id; it never runs
  the now runner-writable `config.cmd`. The root and seal remain as evidence,
  and reuse requires operator inspection or a reimage.
- **A warm in-tree `target/`** as the single caching mechanism — the
  frigg/fulla trust-domain argument, producer separation unchanged.
- **Bootstrap assertions every self-hosted run**
  (`scripts/runner-bootstrap-assert-windows.ps1`, §4.4/§3.3): platform
  pins (AMD64, build 26300), rustup channel vs `rust-toolchain.toml`,
  MSVC link.exe, protoc floor, the three z3 artifacts +
  `Z3_SYS_Z3_HEADER`, cargo-nextest/git/bash, vmcompute posture, disk
  floors, fail-closed credential ABSENCE rooted in the protected Network
  Service profile record (not workflow-controlled environment variables), the
  exact Network Service SID plus non-admin token, exclusion from Hyper-V
  Administrators, and absence of the rejected task/tree and privileged helper
  service. A capability the box lost fails the job loudly; nothing
  green-by-skips.

## §5.1.1 test inventory (the three classes)

- **Hermetic Windows** — the cfg(windows) unit + integration surface (IPC
  named pipes and the loopback socket seam, store locks, HCS pure modules,
  kernel dispatch, …). The routed lane sets
  `PROXENOS_RUN_WINDOWS_IPC_TESTS=1`, so all five `windows_seam` assertions
  execute (three until gortyn/8.3 added the host agent door's two); the
  genuinely live HCS opt-ins stay unset. Runs on every PR, on
  either arm (main's post-merge run is usually skipped by `preflight` when
  the merge tree equals the tested PR head).
- **Live HCS/UVM** — env-gated and currently manual (never the gate lane):
  `native_windows_vm::*` (`PROXENOS_RUN_WINDOWS_HCS_TESTS` + staged
  `PROXENOS_WINDOWS_GUEST_KERNEL`/`_ROOTDISK`) and
  `windows_daemon_e2e::*` (`PROXENOS_RUN_WINDOWS_DAEMON_E2E`;
  the recipe-launch arm additionally `PROXENOS_LIVE_INTERNET_TESTS`).
  The brokered-flagship test needs a host LM Studio and stays a
  Mjolnir-manual concern. The older `proxenos-hcs` `hcs_smoke` and
  `hvsocket_async` suites boot their dedicated test initramfs and are also
  manual/live; the production-image capability verdict intentionally used
  the stronger sandbox + daemon suites, but that rejected automation is not
  present in M6. `proxenos-hcs-helper`'s `stop_by_id` tests need the same opt-in
  and guest files; one of them also needs an administrator to restart Windows' VM
  service, and skips itself without `PROXENOS_HCS_RESTART_TEST_DIR`.
- **Unsupported on Windows** — the Unix-only suites are `#![cfg(unix)]`
  or cfg-gated at the module list and never compile here; the linux/macos
  lanes own them.

## Credential posture (the empty deviation ledger)

CI-only, like fulla. The box holds exactly two secrets-adjacent things:
the Actions runner registration (minted on the control node, spent
immediately, never a resident PAT) and its own SSH host keys. Asserted
ABSENT on every run: `gh` + any gh credentials file (no gh ⇒ no PAT),
Bitwarden (app + CLI), private keys under `~\.ssh`, cloud credential
dirs. No signing identity exists on Windows at all (dev bundles are
unsigned; the macOS seat-signing pattern has no Windows analog yet). The
runner service account is `NT AUTHORITY\NETWORK SERVICE` — the "no
passwordless sudo" analog is the both-directions elevation assert.

## Divergences from the hosted windows job

Since #321 the two arms issue **identical cargo invocations** —
full-workspace clippy, nextest, doctests, rustdoc — and both run the §5.1
report step (three executed hermetic IPC tests counted separately from the
thirteen collected live-gated cases). What differs is mechanical, never
coverage. Hosted-only (guarded on `runner.environment`):
`Swatinem/rust-cache`, the cargo-nextest and protoc installs, and the z3
install — the upstream `z3-5.1.0-x64-win.zip`, SHA-256-verified against the
same pin the provisioner uses, so both arms link the same solver bytes.
Self-hosted-only: the no-clean checkout + tree reset and the bootstrap
assertions (AFTER the rustup step — pin-bump ordering). Every step carries
an explicit shell, because the self-hosted box had no pwsh 7; `bash` comes
from Git for Windows on both.

Running the hermetic suite under a second identity was worth something on
its own: `reconcile_deadline_retains_even_unattempted_survivors` had only
ever run as `NT AUTHORITY\NETWORK SERVICE` on dedicated hardware, and on
the first hosted run it reported FLAKY 2/2. It raced a real named-pipe
round trip against a deadline consumed under `tokio::time::pause()`; fixed
in #321 and proved to discriminate with a surgical mutant.

## Live-HCS redesign gate (post-M6)

Do not choose another privileged bridge until a manual experiment on a
dedicated, never-exposed Windows box (baldur, the original candidate, is
retired) establishes the actual privilege floor for `HcsCreateComputeSystem`. Use a
dedicated test identity: first as an ordinary user, then (only if needed) as a
member of Hyper-V Administrators (`S-1-5-32-578`). Never add the Actions
runner's Network Service identity to that group. The earlier HvSocket result
already showed an SDDL-principal gate rather than an elevation gate; the HCS
create call is the unresolved half. This experiment is an operator action on
an unregistered box, not CI automation.

If Hyper-V Administrators is sufficient, any automated live-HCS worker still
uses a separate account and runner from the PR gate. It must be placed in an
organization runner group restricted to the one reviewed workflow: labels are
scheduling selectors, not a security boundary. If SYSTEM is genuinely
required, the privileged component's code, inputs, and result must all be
administrator-owned and outside the runner's write domain. It consumes
hosted-produced, provenance-verified binaries rather than a runner checkout or
a privileged build, and the runner can at most trigger a fixed operation and
read a result it cannot forge. Either design needs a separate review and a
recorded passing verdict before `hcs` is claimed. Keeping live HCS manual on
Mjolnir and leaving §5.1.4 open remains the safe fallback.

## What the first routed runs found

The §5.1 gap was not theoretical. Hermetic `cfg(windows)` code had never
been compiled, tested, or documented by CI, and routing the lane surfaced
five genuine pre-existing defects before it could go green — each fixed,
none worked around:

1. **`shell: powershell` cannot load a step body** under this box's
   `Restricted` execution policy (PR #278). Caught by the §4.4 selftest
   *before* the flip, so it never held the required check hostage.
2. **`windows_seam::host_pipe_dacl_…` matched a raw SID** against a
   descriptor Windows serializes with well-known aliases (`S-1-5-20` →
   `NS`) — it could only ever pass for an interactive user, and the
   runner's service identity is exactly the case it could not read. The
   DACL under test was correct throughout.
3. **The SDDL length counts its terminating NUL**, so the trustee parsed
   out as `"NS)"`; `read_dacl_sddl` had carried the same trailing NUL
   since it was written, harmless only because its callers use
   `contains()`.
4. **Four rustdoc intra-doc links** in `proxenos-ipc` and
   `proxenos-hcs-helper` pointing at private items.
5. **Ten more in `proxenos-sandbox`**, reachable only once (4) unblocked
   rustdoc's traversal — three naming items that do not exist on this
   target at all (`native_macos_vm`, `bind_uds`).

Two lessons worth keeping. Defects (4) and (5) arrived in waves because a
crate that fails to document blocks its dependents, so "the lane is green"
is only trustworthy after a run with no `could not document` line. And
(2) is the sharper one: a platform-gated test that has only ever run under
one identity proves less than its name suggests — the assertion was
correct, its instrument was not, and only executing it somewhere new
distinguished the two.

## Known limits (accepted at M6)

- **Eviction is the nightly wipe** — `nightly-cache-refresh.yml`'s
  `refresh-windows` job wipes the warm in-tree `target/` each night and
  rebuilds it with this lane's commands (the `target/` had reached 298.5 GB);
  the bootstrap disk floor (60 GB against a 1.8 TB drive) stays the backstop.
  The wipe does not touch NETWORK SERVICE's temp folder. The lane's nextest
  run, which filled it, no longer writes there (the Defender bullet below);
  what it already holds needs a hand cleanup, and other steps still use it
  (owed release-readiness/t9/38). A failed or
  interrupted delete leaves `target.wipe-<run>-<attempt>`; the next night's
  wipe deletes it by that exact name after the same checks as `target/` (owed
  release-readiness/t13/143). An aside that fails those checks (a link or a
  reparse point, or one that cannot be read) is never deleted: it is named in
  an error and skipped, `target/` is still wiped, and the wipe step fails, so
  the nightly does, every night until it passes the checks or is removed by
  hand. An earlier aside that passes them but cannot be deleted (a locked or
  denied file, perhaps why it was left) is named in an error and `target/` is
  still renamed and its delete tried, but the wipe step then fails, so that
  night's warm is skipped, each night the aside still cannot be deleted (a
  lock may clear; a denied file is removed by hand). This night's aside that
  cannot be deleted is named in an error too, and the next night retries it.
  Before this, an aside was never looked at and the night went on.
- **One runner serializes** PR windows jobs the hosted pool ran in
  parallel — measured at flip; the variable is the rollback.
- **OS drift is loud, not absorbed**: the build-number pin (26300) fails
  the lane when the box reports another build; a deliberate upgrade bumps the
  pin in the same change.
- **Wi-Fi addressing**: the UniFi reservation tracks the Wi-Fi MAC;
  a wired move re-reserves against the Ethernet MAC.
- **PowerShell steps must use `shell: cmd`, never `shell: powershell`** — the
  runner writes a `shell: powershell` body to a temp `.ps1` and invokes it as
  `powershell -command ". '<tmp>.ps1'"` with no `-ExecutionPolicy` flag, so on
  this box (effective policy `Restricted`; every scope `Undefined`, unlike the
  hosted images' `RemoteSigned`) the WRAPPER fails to load and any `Bypass`
  inside the body is never reached. Found by the §4.4 selftest on the first
  dispatch after registration, before the flip could route the gate lane into
  the same failure. The machine policy is deliberately NOT relaxed: the
  constraint lives in the workflows, where a reviewer sees it.
- **The `target/` size warning is report-only**: `ci-cache-report.sh`
  runs last in the lane and in `refresh-windows` (skipped on a cancelled
  job) and, with `CI_CACHE_REPORT_TARGET_ONLY`, sizes only `target/` and
  free space, `target/` first. A `du` that prints its total past an
  unreadable entry (a file antivirus holds, say) is reported as a lower
  bound and still warns; a `du` or `df` read with no number is printed as
  such, never fatal, and `continue-on-error` with a 10-min step timeout
  keeps a slow `du` from failing the job. Each job's
  60-min timeout still binds: if the steps before it run past ~50 min,
  the report can run into it. In the lane, the longest of 51 PR windows
  jobs (2026-12-06 to 2026-12-09, all self-hosted) took 36.6 min; the
  median, 3.8 min. As of 2026-12-09, the day it landed, `refresh-windows`
  has no recorded run; its timeout comment cites a cold Windows job
  (clippy, nextest, rustdoc) at 17m51s.
- **No automated live-HCS verdict** — the first SYSTEM-task boundary failed
  security review and is removed. The `hcs` label stays absent; redesigning
  the privileged operation and an unforgeable result channel is a separate
  milestone, never a reason to loosen the hermetic gate or availability
  checks.
- **The persistent runner is intentionally not administratively converged
  after exposure.** [GitHub documents](https://docs.github.com/en/actions/reference/security/secure-use#hardening-for-self-hosted-runners)
  that workflow code can persistently compromise a self-hosted runner, and the
  Windows runner grants its service
  identity control of the runner root when it installs the service. Tool or
  runner upgrades therefore retire/audit or reimage baldur first; the
  provisioner never executes runner-writable cargo, rustup, or runner files as
  Administrator after the exposure seal exists.
- **This contains compromise; it does not provide inter-job isolation or a
  public-PR boundary.** A hostile job can poison the warm target tree or other
  Network-Service-writable state for a later job. No secrets, no admin, no HCS,
  and hosted producers limit the blast radius, but do not make baldur clean.
  Before go-public, `WINDOWS_RUNNER` is unset, the service is disabled through
  trusted Windows APIs, and the recorded repo runner id is deleted through
  GitHub's API — never by executing runner-root `config.cmd` after exposure.
  **Done at M6.5, ahead of go-public:** the variable is unset, the service
  disabled, the registration deleted. Public PR/merge-queue Windows checks
  already run the FULL hermetic gate hosted (#321), so go-public loses no
  Windows coverage and needs no disposable worker for it. `hcs` remains
  unclaimed and live HCS remains manual. Any returning Windows hardware
  re-enters under the reviewed-main/manual or disposable-worker tier; no
  guard or privilege boundary is relaxed to bring it back.
- **Defender does not scan the runner's `target\`** (a folder exclusion,
  operator-applied on the box, 2026-09-21). Build outputs there go unscanned;
  sources, the cargo registry, the toolchain and the service account's temp
  folder stay covered. A PROCESS exclusion is ruled out: `C:\tools\rustup` is
  runner-writable, so PR code could replace an excluded binary. The
  measurements live in the infra repo's provisioner header, beside the day-0
  steps.
- **The tests' temp files are scanned** (rr-join-record-place-1). The
  self-hosted lane points nextest's `TEMP` and `TMP` at `test-tmp` in the
  runner's own temp folder, emptied before each run; the step refuses a folder
  under `target\`. For a short time in December 2026 the folder was inside
  `target\`, as a named mask for owed release-readiness/t13/156. The folder has
  an access list of its own (NETWORK SERVICE, SYSTEM, Administrators), since
  the store takes an empty folder as its state directory only if it grants no
  other account or group.
- **Who can run code there.** The exclusion was first accepted while PRs came
  only from the operator and the autofix App. The repository is public now and
  saga still serves the lane, so that condition no longer holds. `ci.yml`
  routes a fork's PR to the hosted runner, but that routing is a tripwire, not
  a security boundary: a fork's run executes the fork's own copy of the file.
  The boundary is fork-run approval, and never approving one while a
  self-hosted runner exists
  ([the go-public transition](self-hosted-ci-runner.md#the-go-public-transition-fleet-wide)).

## M6 rollout ledger

Each row is independently revertible. M6.0, M6.1, M6.2, and M6.4 are the
serial **runner** rollout; M6.5 is baldur's retirement and M6.6 saga's arrival. M6.3 exercises the separately hosted-produced bundle
on Mjolnir, an interactive Windows artifact-consumer seat that has never been a
GitHub Actions runner; it is useful release-path acceptance but is not a baldur
routing prerequisite. The automated scope delivered here remains the hermetic
Windows gate. Live HCS is still manual, with no `hcs` label or automated
privileged verdict.

| # | milestone | acceptance criterion | rollback |
|---|---|---|---|
| M6.0 | baldur day-0 + provisioned (the infra repo's `provision-windows-runner.sh`) — **DONE 2026-08-22**: OpenSSH + fleet key, VirtualMachinePlatform + vmcompute auto, toolchain under protected `C:\tools`, credential sweep clean; the rejected SYSTEM-task prototype and its runner-writable tree were removed before registration; a temporary Limited task ran the exact bootstrap successfully as Network Service and was then removed. A pre-registration sweep also deleted `C:\actions-runner`, an inert unconfigured runner package left by an earlier design: it carried no `.runner`/`.credentials` so no provisioning blocker fired, but it inherited `Authenticated Users:Modify` from the `C:\` root and held `config.cmd` — a runner-writable tree an operator following stale notes could have executed elevated | task/tree/helper service absent; exact bootstrap passes as Network Service outside Administrators and Hyper-V Administrators; static tools are read/execute and only cargo/rustup are runner-writable | wipe the box |
| M6.1 | the integration PR merged (`infra/m6-windows-ci-lane`, PR #277 at `5eb48b5`), `vars.WINDOWS_RUNNER` UNSET — **DONE 2026-08-23**: the hosted `windows` job ran the unchanged tripwire (rust-cache + protoc + prover-excluded clippy; all six self-hosted steps skipped), and main run `32608318168` published `proxd-windows-x86_64-5eb48b5.tar.zst` (126 MB, `proxd.exe` + `proxenos-hcs-helper.exe` + `proxenos-test-client.exe`) | hosted CI preserves the old prover-excluded clippy tripwire behavior; the next main push publishes `proxd-windows-x86_64`; `gh attestation verify` resolves `workflow=.github/workflows/ci.yml ref=refs/heads/main` and both negative controls refuse (wrong repo → 404; one flipped byte → 404 on the changed digest), proving the verify discriminates rather than passing vacuously | revert the offending commit — the linux/macos lanes are untouched |
| M6.2 | runner registered once (`--register`), var still unset, privileged task/tree/helper absent — **DONE 2026-08-23**: runner id 26 online; package sha256 `d59123a4…` matched the pin before the sole elevated `config.cmd`; service `actions.runner.proxenos-systems-proxenos.baldur` Running/Auto as `NT AUTHORITY\NETWORK SERVICE` from `C:\ProgramData\pxr\bin\RunnerService.exe`; sole member of `GITHUB_ActionsRunner_Gb00f1` is S-1-5-20; Hyper-V Administrators empty | private transaction label binds one API id; exact Network Service service/group checks pass before final labels become `[self-hosted, proxenos-ci, windows, x64]`; `runner-selftest-windows.yml` green — 31/31 assertions under a real Network Service runner session (run `32610894807`); no `hcs`. GitHub renders the built-in label as `X64`; `runs-on` matching is case-insensitive, so the workflow's `x64` selects it | keep/unset the var; disable/stop through trusted Windows APIs and delete only the recorded API id, then inspect/reimage — never execute runner-root `config.cmd` after exposure |
| M6.3 | **INDEPENDENT FOLLOW-UP — Windows artifact consumer not implemented** | `tools/selfhost/selfhost` gains reviewed Windows install/update/rollback/promote support; then Mjolnir, as a non-runner consumer host, completes update → health → rollback to LKG → health → reinstall/promote against a real published bundle and the negative controls refuse | revert the consumer PR; baldur routing is independent |
| M6.4 | **FLIP** `vars.WINDOWS_RUNNER` — after M6.2 is green; **FLIPPED 2026-08-23**, `["self-hosted","proxenos-ci","windows","x64"]`. **VERIFIED 2026-08-23**: the routed job is green end to end in **2 minutes warm** — bootstrap assertions, full-workspace clippy INCLUDING `proxenos-prover` (so §5.1.2 needs no documented blocker: z3 5.1.0 links on this box), `1688 tests run: 1688 passed, 12 skipped`, doctests, rustdoc, and all three report lines. Well inside the 30-minute bound | **kill criterion (written before the flip)**: the routed job runs clippy AND the full test gate, so the bound is absolute, not vs the 3m24s clippy-only hosted baseline — routed warm wall ≤ 30 min; no systematic queueing beyond ~15 min; wedged/offline ⇒ immediate unset (the required-check lane queues forever on a dead runner) | unset the var — instant for jobs queued after it (a waiting queue entry: the `vars.WINDOWS_RUNNER` bullet), independent of the other levers |
| M6.5 | **RETIRE baldur; hosted reaches parity** — **DONE 2026-09-16**. (a) #321 gave the hosted arm the full gate: the pinned z3 zip (URL, SHA-256 `6ff368ea…` and the `bin/libz3.lib` + `bin/libz3.dll` + `include/` layout verified against upstream before any run), a hosted cargo-nextest install, and the self-hosted guards dropped from clippy/nextest/doctests/rustdoc/report. Proved on BOTH arms from one branch: a temporary `runs-on: windows-latest` pin gave run `35062377592` (hosted, **37.6 min cold** — clippy 7.2, nextest 22.2, rustdoc 2.8, cache save 3.9; 1974 tests passed, `windows_seam 3/3`, live-gated 12/12, `proxenos-prover::lattice_differential` executed), and restoring the lever gave a **2m26s** self-hosted run on the identical tree. A cache-hit rerun cut clippy to 2.6 min after a 55 s restore; its nextest leg was cancelled by a same-ref push before finishing. (b) The hosted run exposed `reconcile_deadline_retains_even_unattempted_survivors` as FLAKY 2/2; fixed in #321 and proved to discriminate — a first mutant failed at an earlier assertion in 0.091 s and was discarded; a surgical one (helper receives but never records) failed via the added wait at 30.074 s, 1973 passed / 1 failed. (c) `gh variable delete WINDOWS_RUNNER` with the runner idle; `Set-Service -StartupType Disabled` then `Stop-Service` over SSH (`-EncodedCommand`; inline quoting ate the `$n` variable on the first attempt, which changed nothing and was verified unchanged) → Stopped/Disabled, 0 Runner processes; runner id 26 reported offline, then `DELETE /repos/.../actions/runners/26`; zero Windows-labelled runners remain. The box left for hardware reclamation; no replacement | `runners` lists no Windows entry; the next PR's `windows` job runs on `windows-latest` and passes the full gate | re-add hardware from a clean install per `ci-runners.md` "Adding a box" (saga is the named candidate); never restore baldur's exposed tree |
| M6.6 | **saga — replacement runner, cut over** — **DONE 2026-09-21**. (a) Hardware: Windows 11 **Home** build 26200.9457 (the 26200 pin holds; the UBR is not checked), i7-1255U (15 W, 10C/12T), 15.8 GB, Wi-Fi only (a tablet — no Ethernet exists), BitLocker device encryption DISABLED (it had auto-started on the clean install, protection off). (b) The infra repo's provisioner was un-bound first: baldur's name was hard-coded in ten places, now one `RUNNER_NAME` pin (the infra repo's PR #6). (c) Bring-up trap: the OpenSSH `DefaultShell` value was stored as the LITERAL string `$env:SystemRoot\...`; sshd checks the shell exists BEFORE authenticating, so it rejected the user outright (`User proxenos not allowed because shell ... does not exist`) and both password and key auth failed as "invalid user". Found in sshd's `OpenSSH/Operational` event log, not by guessing credentials. (d) Staging ~34.5 min (compiling cargo-nextest alone 13m22s; the per-file `Get-Acl` verification of `C:\tools` — 23k entries, 22.7k of them the cargo registry — is disk-bound and looks idle, not hung). Before the one-shot `--register`, Hyper-V Administrators was confirmed to EXIST on Home with 0 members, since `Get-LocalGroupMember -SID S-1-5-32-578 -ErrorAction Stop` would otherwise have thrown after `config.cmd`, past the point of no return. Registration exit 0 in 8 min: runner id 27, service `actions.runner.proxenos-systems-proxenos.saga` as NETWORK SERVICE. (e) `runner-selftest-windows.yml` run `35574997095`: **30/30 assertions, 0 FAIL**, 83 s — including `vmcompute`, `computecore`, the NETWORK SERVICE identity, not elevated, and Hyper-V Administrators excluded from the token. (f) `WINDOWS_RUNNER` flipped 2026-09-21T07:54:14Z. First routed runs, all green on saga: **COLD 24m38s** (run `35575297838`, the first build ever on the box, ~13 min faster than hosted cold); **16m15s** (#350's run `35575335849`, after a different branch had built — test-binary compile 3m52s, 1976 tests 128 s, rustdoc 3m44s); a **same-tree rerun at 18m20s**, which was SLOWER and so did not measure a clean warm state: a `gortyn/4.4-residuals-decisions` job ran on saga 08:36:57–08:53:51Z in between and dirtied `target/` (recompile 4m55s), and test EXECUTION on identical code slowed 128 s → 153 s, the signature of thermal throttling after an hour of continuous load. **Steady state under real multi-branch use is ~16–18 min**: inside the kill criterion, above the ~10 min bar. The shared single `target/` is the cost driver — alternating branches each dirty it for the other; baldur had the same property but its desktop CPU made a branch switch cost seconds rather than minutes. The nextest step also carried ~5 min that neither compile nor execution explained. It was the first launch of each freshly linked test binary: Smart App Control in evaluation ran a cloud check per new executable, and Defender scanned everything under `target\`. Two day-0 settings, recorded in the infra repo's provisioner header, removed it on 2026-09-21: Smart App Control OFF, and a Defender folder exclusion on `target\`. A branch-switch run now takes **~10¾ min** (20m48s before, on the same tree) | the routed job runs the full gate; **kill criterion (agreed before the flip): warm ≤ 30 min, no systematic queueing beyond ~15 min, wedged/offline ⇒ immediate unset**; success bar ~10 min warm | unset the var — instant for jobs queued after it (a waiting queue entry: the `vars.WINDOWS_RUNNER` bullet), independent of the other levers |

Follow-ons, not M6: a reviewed narrow HCS elevation design + unforgeable
recorded verdict, then the recurring live-HCS CI job (§5.1.4's "second job
with stricter trust condition") · release.yml Windows bundle twin · scheduled runner-health ·
iac disk-sweep timer · guest-image byte-honesty (three platforms) ·
pwsh 7 if a step ever needs it.
