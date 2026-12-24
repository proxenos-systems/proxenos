# CI runners — the fleet at a glance

The developer-facing map of where CI runs and how to operate it. Per-box
design, trust reasoning, and rollout ledgers live in the deep-dives:
[`self-hosted-ci-runner.md`](self-hosted-ci-runner.md) (frigg + the guest
pool), [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md)
(the Mac), and
[`self-hosted-ci-runner-windows.md`](self-hosted-ci-runner-windows.md)
(the Windows runner: saga, baldur before it; the lane has been hosted since
2026-12-21). This page only answers: which lane runs where, which lever moves
it, and what to check when something queues.

## Lanes and levers

| job (workflow; bare = ci.yml) | runs on | lever (repo variable) | unset ⇒ |
|---|---|---|---|
| `linux` | guest pool on frigg (eir/gna/hlin/syn) for `pull_request` and merge-queue runs (queue runs since 2026-12-09; hosted 2026-10-08 → 12-09); main-push runs are always hosted | `vars.LINUX_RUNNER` (pull requests and queue runs) | `ubuntu-latest` |
| `linux-app-check`, `linux-app-build` (one lever for both) | the lane the lever names when set: the guest pool's ubuntu-22.04 container when it points there (`gh variable list` shows its value); hosted `ubuntu-22.04` when unset | `vars.LINUX_APP_RUNNER` | `ubuntu-22.04` |
| `macos` | hosted since 2026-12-21, when the lever was unset; fulla when it is set | `vars.MACOS_RUNNER` (JSON label ARRAY) | `macos-15` |
| `ios` | hosted since 2026-12-21, when the lever was unset; fulla when it is set (one runner: it and `macos` serialize there) | `vars.IOS_RUNNER` (JSON label ARRAY) | `macos-26` (macos-15 has no iOS 26.5 simulator SDK) |
| `windows` | hosted since 2026-12-21, when the lever was unset; saga when it is set (the FULL hermetic gate on either arm since #321; hosted is a neutral failover, not a downgrade) | `vars.WINDOWS_RUNNER` (JSON label ARRAY) | `windows-latest` |
| `preflight`, `app`, `license`, `ee`, `docs-tracker`, `agent-hooks` | hosted always | — | — |
| `guest-image-macos` (and `guest-image-macos-again`, which only compares), `guest-image-windows`, `proxd-artifact-linux`, `proxd-artifact-macos`, `proxd-artifact-windows` (with `bundle-sbom`) | HOSTED permanently (trust tier: bundle producers never run on PR-touched hardware); ON DEMAND since 2026-10-14: only a `workflow_dispatch` of `ci.yml` on `main` runs them, never a push; that run skips the test lanes, a dispatch off `main` fails in `preflight`, and dispatches never cancel each other | — | — |
| `guest-image-firecracker` | HOSTED permanently (its image ends up in the attested Linux bundle); runs on every pull request, queue entry and push to `main` (the push run saves main's kernel cache, about 4 hosted minutes per merge) and on a `ci.yml` dispatch on `main`, the only run that uploads the image; the self-hosted `linux` lane builds its own copy for its tests; skips a dispatch off `main` | — | — |
| the same five jobs (`branch-bundles.yml`, `workflow_dispatch` only) | HOSTED permanently (same producer trust tier; opt-in, UNATTESTED by design — the deliberate contrast with the attested producer row above, which is dispatched from `main` only) | — | — |
| nightly cache refresh | per-member fan-out | `vars.LINUX_POOL_MEMBERS` | — |
| `linux-hosted-cache.yml` (main's rust-cache for `linux`'s hosted runs) | hosted always | — | — |

Every lever is a deploy-free rollback: unset the variable and the lane's
jobs queued after the unset run hosted (a job's runner is chosen when it is
queued; a queue entry whose job already waits is dequeued and enqueued again
with fresh merge words, its run cancelled, or left to the queue's 120-min
check timeout). `linux`'s became one on 2026-10-09,
when its hosted lane went green (Measured baselines below); queue and
main-push runs ran it hosted from then until 2026-12-09, when queue runs
moved to the guests. The levers are independent.

**A lever routes this repository's own branches only.** Each lever above
(the six jobs with a `vars.*_RUNNER` lever) reads `preflight`'s
`self_hosted_ok` output first, and a job routes to its hosted default
whatever the lever says unless it is `'true'`. The `route` step decides it
from the event: on a pull request it is `'true'` only when the head is a
branch of this repository (a fork's head, or a deleted fork's, gives
`'false'`); on a push to `main` and a dispatch it is `'true'`, and the levers
apply as set; on any other event it is `'false'`. On a merge-queue run it is
`'true'`, after the tripwire below passes. A crash, or a failed write of the
answer, fails `preflight`, and the run with it, rather than quietly sending a
queue run to hosted runners.

The merge queue runs on owned hardware, so the tree that lands gets the
Firecracker live tier, and a fork's pull request is never enqueued: a wanted
outside change is re-pushed as a branch here after review, and
`tools/fleet/enqueue.sh` refuses a cross-repository pull request. The web
UI's merge button bypasses that refusal, so `route` is also a tripwire: it
reads a queue run's newest entry from the queue branch's name
(`gh-readonly-queue/<base>/pr-<N>-<sha>`), looks up pull request N, and fails
the run when its head is another repository's, or when the name or the lookup
cannot be read, before any job reaches owned hardware. Each entry is the
newest in its own group's run, so a fork's entry fails its own run. The
tripwire catches a fork's pull request enqueued by mistake only while the
fork leaves the workflow files unedited: a queue run executes the workflow
files in its own tree, so a fork that edits `preflight`, or adds a workflow,
defeats it. The stated residual: a pull request enqueued behind a fork's
before that fork entry's run fails, a window of minutes (its `ci-gate` waits
for the jobs that do not need `preflight`), runs on owned hardware with the
fork's change in its tree. A fork's own pull-request run is hosted, and may
fail on a check that needs owned hardware: accepted for now, by the
operator's decision.

`scripts/ci-gate-table.py` pins each lever to its job, and lints every
workflow file line by line: a `runs-on:` must carry, on its own line, a
GitHub-hosted image name on its explicit list, one of `ci.yml`'s pinned lever
lines, or a line on its short list of excepted schedule and dispatch jobs
that use owned hardware today; any other line naming a runner variable or a
`self-hosted` label fails. An excepted line must still be in its file, and an
excepted file's triggers must be exactly its pinned schedule and dispatch
block. No self-hosted runner may carry a label of the hosted form (see
"Labels" below), or the name alone would reach it.

**Neither the routing, the tripwire nor the lint is a security boundary.**
They stop a maintainer's mistake. A fork's pull-request run, and a queue run
holding a fork's change, execute the fork's own workflow file, and a fork can
edit the table too. The boundary at the flip is the repository's settings and
its people: fork-run approval, never approving a fork's run while a
self-hosted runner exists; and never enqueueing a fork's pull request and the
planned cutover below, the only controls against a hostile fork in the queue;
the cutover comes before outside contributions are accepted. Nothing has
exercised the fork path live: no fork can open a pull request before the
flip, so the table's rows are its proof until the operator's synthetic fork
pull request from an outside account after the flip.

**Visibility boundary.** This table describes the current private-repository
routing. Before outside contributions are accepted (REL-3's contributions
part), delete `LINUX_RUNNER`, `LINUX_APP_RUNNER`, `MACOS_RUNNER`,
`IOS_RUNNER`, and `WINDOWS_RUNNER`, and clear
`LINUX_POOL_MEMBERS`; then
disable and remove every repo-scoped runner. All `pull_request` and
`merge_group` gates run hosted. Hardware may return only in the reviewed-main
or manual tier, or as a clean disposable worker, defined by the
[fleet go-public design](self-hosted-ci-runner.md#the-go-public-transition-fleet-wide).
Labels and these failover variables select capacity; neither authorizes
untrusted code.

At the flip itself (REL-3's flip part) the runners may stay for this
repository's branches and the merge queue: the guard above keeps a fork's
pull request on hosted runners, as the workflow files show, and out of the
queue, behind the boundary named above.

## The boxes

| box | labels | lanes | deep-dive |
|---|---|---|---|
| frigg (bare metal) | `[self-hosted, Linux, X64, frigg-ci]` | legacy label, cutover complete to the guests. Not a drop-in failover for `linux`: its runner has not had the guests' 2026-10-10 OpenSSH fix (read 2026-10-10: SELinux enforcing, the runner in `initrc_t`, the guests' old shape), so `LINUX_RUNNER=frigg-ci` would most likely fail `PROXENOS_REQUIRE_SSH_TOOLS` on every PR. Fail over to hosted (unset `LINUX_RUNNER`) | `self-hosted-ci-runner.md` |
| eir / gna / hlin / syn (VM guests on frigg) | `linux-vm, nested-kvm, host-frigg, guest-<name>` | `linux` (pull requests and queue runs), nightly refresh; `linux-app-check` + `linux-app-build` when `vars.LINUX_APP_RUNNER` points here (`gh variable list` shows its value), and then the three share the pool's four runners and queue | `self-hosted-ci-runner.md` (Phase 2 + nightly sections) |
| fulla (Mac mini, arm64) | `[self-hosted, proxenos-ci, macos, arm64, avf]` (`avf` claimed on the recorded 2026-08-21 verdict) | `macos` gate lane, `ios` | `self-hosted-ci-runner-macos.md` |
| saga (Windows 11 Home tablet, x64; registered 2026-09-21, runner id 27) | `[self-hosted, proxenos-ci, windows, x64]` (`hcs` remains unclaimed) | `windows` gate lane (the §5.1 hermetic tests) | `self-hosted-ci-runner-windows.md` |

saga is a stopgap: baldur (runner id 26) served the lane 2026-08-23 →
2026-09-16, was retired for hardware reclamation, and returns once more
DDR5 turns up — its DHCP reservation is held. Because hosted runs the same five
commands, a Windows box is a SPEED decision, not a coverage one. Windows
**Home** is sufficient: the gate makes no HCS call, and `VirtualMachinePlatform`
satisfies the `vmcompute`/`computecore` assertions (proved on saga, 30/30).
Two console settings decide its speed, and the infra repo's provisioner
header records both: Smart App Control OFF, and a Defender exclusion on the
runner's `target\`. Together they took saga from ~21 to ~10¾ min.
Two runners carrying the same labels form a pool, so baldur's return needs no
routing change — only its one-shot registration, during which the provisioner
requires `WINDOWS_RUNNER` to be unset.

Labels are CAPABILITIES, never hostnames (a hostname appears only in ops
docs). `.github/actionlint.yaml` mirrors the label set for local linting.
**Labels: never give a self-hosted runner a GitHub-style label** (`ubuntu-*`,
`macos-*`, `windows-*`): a job asking for that name, a fork's included, could
then land on owned hardware, and `scripts/ci-gate-table.py` would stay green,
since it passes the hosted names in its `HOSTED_IMAGES` list as GitHub's own.
CI's token cannot read the runner list, so this rule is checked by hand when
a runner is added or relabelled (2026-12-11: none of the 7 does).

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
- **Windows:** hosted since 2026-12-21; saga when the lever is set. Mjolnir is
  a separate Windows artifact-consumer seat, never a runner; its missing
  install/update/rollback/promote support remains an independent follow-up.
  Live HCS remains manual on Mjolnir and `hcs` remains unclaimed.
- **Actions cache budget:** 10 GB per repository, LRU-evicted, each entry
  scoped to the ref that wrote it. `cache-cleanup.yml` deletes a pull
  request's entries when it closes, since a closed PR's cache can never be
  restored again but would otherwise out-rank older live entries under LRU.
  Most gate jobs do NOT cache on main: `preflight` skips their post-merge run
  when the merge queue or the PR already tested that tree, so a PR's first
  push is cold and later pushes restore its own entries. `app`, `license`,
  `ee`, `linux-app-check` and `linux-app-build` run on every main push, so they
  restore main's entries. Merge-queue
  runs restore but never save (`save-if`). `linux` runs on the guests for pull
  requests and queue runs (each guest keeps its own `target`) and hosted on
  main-push runs and in the failover. Its hosted main entry
  (`shared-key: linux`) comes from `linux-hosted-cache.yml`, and from a main
  push that runs the lane, which under the queue is rare. That workflow runs
  daily, on a main push that changes an input of the key (any `Cargo.toml`,
  `Cargo.lock`, `rust-toolchain{,.toml}` or `.cargo/config.toml` in the tree,
  nested ones included), and by hand; on an exact hit it builds nothing.
  Without it a failover's hosted queue runs would build cold. A red refresh still saves
  what it built, and that entry then counts as current for its key: delete
  main's `v0-rust-linux-` entry and dispatch the workflow to rebuild it.
- **Docker Hub pulls go through a GHCR mirror on hosted runners:** every image
  a build pulls is pinned by digest, `mirror-images.yml` copies those digests
  to `ghcr.io/proxenos-systems/mirror/<repository>` (`scripts/mirror-images.sh
  --list` prints the set), and `scripts/ci-registry-mirror.sh` makes podman
  try the mirror first in `linux` (hosted), `linux-app-check`,
  `linux-app-build`, `guest-image-firecracker` and `guest-image-windows`. A
  miss or any mirror error falls back to Docker Hub, so a digest bump works
  before it is mirrored. The packages are public by design and GitHub creates
  them private: after a run adds a new repository to the mirror, make that
  package public once in its settings. Until then the lookups fall back with
  every build green, so `mirror-images` ends with an anonymous pull of each
  digest and stays red, naming the package, while any one is private. Not
  covered: `guest-image-macos` (its build prefers Docker, whose mirror setting
  cannot name a GHCR path; main-only) and the self-hosted guests (pre-pulled
  at provision time, and their pulls leave from a home IP).
- **Firecracker tier (`linux`, guests only, since 2026-10-09):** the lane
  embeds this commit's Firecracker guest in proxd and fetches the pinned VMM,
  so the daemon's Firecracker-tier tests run in the main nextest step, the
  G1/notice twins included since 2026-10-10, and
  `PROXENOS_REQUIRE_FIRECRACKER_TIER` turns their give-ups into failures.
  `PROXENOS_REQUIRE_SSH_TOOLS` (both runner kinds) does the same for a test
  that would skip because OpenSSH cannot run on the host. The
  archive is cached at `$RUNNER_TOOL_CACHE/proxenos-fc-guest/<sha256>.tar.zst`,
  one at a time: a content-addressed path keeps an unchanged guest from
  re-running `proxenos-sandbox`'s build script. Test daemons share one unpack
  per guest hash by symlink, kept on the runner's disk
  (`$RUNNER_TOOL_CACHE/proxenos-fc-guest-unpacked`) because the guests' `/tmp`
  is a ~6 GB tmpfs with a per-user quota. Hosted embeds nothing (no
  `/dev/kvm`) and those tests skip. Design: `self-hosted-ci-runner.md`, "The
  daemon's Firecracker tests".
- **A wedged self-hosted job** is bounded by `timeout-minutes` (linux gate 45 on
  the guests and 75 hosted, macos gate 60, ios 45, windows gate 60; the manual Windows selftest is 90). If a box
  wedges repeatedly: unset its lever, then debug.
- **Bundle consumption:** a merge builds no bundle (operator ruling
  2026-10-14). Before a fleet update or a version close, build main's tip:
  `gh workflow run ci.yml --ref main`, then find the run with
  `gh run list --workflow ci.yml --event workflow_dispatch --branch main
  --limit 1` (or `gh run watch` on its id) and wait for the
  `proxd-artifact-<os>` jobs; the run skips the test lanes and `ci-gate`,
  since the queue tested the commit. A dispatch builds the branch's TIP, so
  a version close dispatches while the bump is still main's tip, and
  `tools/release/verify-close.sh` then judges that run (it re-reads main's
  tip from GitHub and says when a dispatch can no longer build the bump).
  A second dispatch of the same commit waits for the first rather than
  cancelling it. `selfhost update --from latest` resolves the newest main
  commit with a ci.yml `workflow_dispatch` run, or failing that a `push` run
  (the producers rode every push until 2026-10-14), whose
  `proxd-artifact-<os>` job succeeded — per-platform, exact job-name match.
  Commits whose runs built no bundle cost the walk no budget. Producers are
  hosted-only by trust design. The sources of the third-party software in the
  bundles are artifacts of the same run, `source-*`, kept as long as the bundles
  (3 days). After a failed dispatch, here or of branch-bundles.yml, use "Re-run
  all jobs": the guest image jobs and the bundle jobs refuse sources of an earlier
  attempt. Delete the run's artifacts first, as in `docs/build/release.md` §3.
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
  (the infra repo's `scripts/provision-macos-runner.sh`, the guest playbooks).
- **Measured baselines:** `linux` warm 472–625s on the pool vs 1585s hosted;
  `macos` on fulla 3m27s first routed run (target part-warmed by the avf
  selftest; a truly cold sample was not taken) and 1m42s warm rerun, vs the
  11m48s hosted control (run `32461472516`). `windows` on baldur 2m26s
  warm; hosted 37.6 min cold (run `35062377592`: clippy 7.2, nextest 22.2 of
  which 5.4 is test execution, rustdoc 2.8, cache save 3.9), and on a cache
  hit clippy fell to 2.6 min with a 55 s restore — the warm nextest sample
  was cancelled before completing. Kill criteria and samples: the per-box
  ledgers.
  `linux` hosted (the `LINUX_RUNNER` failover, every main-push run since #551,
  and every queue run from #551 to 2026-12-09) has been GREEN since 2026-10-09. Before that, five tests
  failed on `ubuntu-latest`, both tries (#551's PR run `37862565123`, 20.5 min
  to the failure with no cache). The measured causes, each fixed:
  - `live_cgroup_oom` and `live_landlock_and_seccomp_deny`: the daemon test
    fixture gives the proxd it spawns its own `XDG_RUNTIME_DIR`, and with no
    `DBUS_SESSION_BUS_ADDRESS` (hosted sets none; the guests' runner unit
    does) libcgroups' systemd driver looks for the bus under that directory,
    so every create fails. The hosted runner HAS a user session bus. The
    fixture now passes the real bus address through (#563).
  - `create_ro_bind_refused_writable_bind_accepted`: hosted caps the hard
    RLIMIT_NOFILE at 65536, which leaves the Firecracker 9p share budget,
    (soft − 65536) / 8196 shares, at 0. The nextest step raises it to 262144,
    the daemon's `NOFILE_TARGET`, on hosted (#563); the guests run at 524288.
  - `a_stale_socket_is_replaced_whether_or_not_anything_answers`: ext4 reuses
    a freed inode number (200 of 200 trials; tmpfs 0 of 200), so the dead
    arm's socket kept its identity; the test now holds a hard link (#563).
  - `openssh_match_rejects_shell_active_hostnames_before_hook_expansion`: a
    real bug. OpenSSH 8.5–9.8 ignore the include's `!*\"*` exclusion (#565).
  - `native_linux::create_destroy_round_trip` ("1 task(s) outlived destroy"),
    a sixth that failed both tries on #565's hosted run `37895538189` alone:
    the instrument, not a leak. The test reopened the store after destroy,
    so a second sqlx pool's maintenance task sat inside the counted window,
    and it passed only when the baseline caught a connection-return task in
    flight. It also failed about 5 runs in 11 on odin, which CI's
    `retries = 1` mostly hid. #566 settles the baseline and opens no pool
    inside the window.
  The first green hosted run was #551's merge-queue run `37970684842`
  (39.3 min, no cache). All 11 hosted queue runs from then to 2026-10-10
  01:35Z passed: 38–39 min before `linux-hosted-cache.yml` had saved main's
  entry, 20–28 min after, restoring it as an exact hit (`full match: true`).

## Adding a box (the shape to follow)

1. Provision + credential-sweep it (the infra repo; script or playbook).
2. Write/extend the platform bootstrap-assert script (§4.4) and prove it
   discriminates (it must FAIL somewhere real).
3. Register with capability labels only; NO routing variable set.
4. Prove the lane green on hosted with every self-hosted guard a no-op.
5. Selftest under a real runner session; claim capability labels only on a
   recorded passing verdict.
6. Flip the lane's variable with a kill criterion written down first.
