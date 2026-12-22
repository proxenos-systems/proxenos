# tools/fleet — run the real Linux gate from a non-Linux host

On macOS the privileged sandbox tests (youki/`libcontainer`, landlock, cgroup-v2,
seccomp) **cfg-out and false-pass** — a green `scripts/gate.sh` on the Mac does
*not* mean the Linux substrate is green. `remote-gate` closes that gap: it rsyncs
your working tree (uncommitted changes included) to a native-Linux devbox and runs
`scripts/gate.sh` there, host-native, streaming the output back.

It's plain `rsync` + `ssh` + the existing `scripts/gate.sh`. No daemon, no agent —
delete `tools/fleet/` and nothing else breaks.

## Setup

1. **Config.** Copy the example and edit it (the copy is gitignored):
   ```sh
   cp tools/fleet/fleet.env.example tools/fleet/fleet.env
   ```
   Set `FLEET_LINUX_HOST` to the devbox's SSH alias / DNS name. Defaults cover the
   rest. When the devbox role moves to another box, flip that one line.

2. **SSH.** Add the host to `~/.ssh/config` (auth via your existing agent; keep
   `ForwardAgent no`): a `Host` alias (e.g. `odin`) whose `HostName` is the
   box's DNS name. Off-network, the Mac's WireGuard→Unifi tunnel + Technitium
   DNS resolve and route that name unchanged.
   On mac-dev, `ssh odin-dev` is the mesh door (`Host odin-dev` /
   `HostName <uuid>.mesh`), not a LAN path: it rides the standing grant set's
   ssh-admission record on odin-dev for dialer mac-dev, so if that record
   lapses, the remote Linux gate from mac-dev stops. Its renewal is the grant
   ceremony's (`docs/prds/gortyn/phase-1-grant-ceremony-runbook.md`).

3. **Remote toolchain.** On the atomic-Fedora devbox, get the toolchain + build deps
   on the host shell **without rpm-ostree layering** — Homebrew-on-host (recommended;
   the privileged-test path runs host-native, no container nesting):
   ```sh
   brew install rust cargo-nextest protobuf z3 libseccomp dbus
   ```
   Then write the file named by `FLEET_TOOLCHAIN_ENV` (e.g. `~/.fleet-toolchain-env`).
   remote-gate sources it over a NON-interactive ssh, which doesn't load the login
   profile — so put everything the build needs here (note `dbus` is **keg-only**, so
   its `dbus-1.pc` is under `opt/dbus`, not the main pkgconfig dir):
   ```sh
   . "$HOME/.cargo/env"
   eval "$(/home/linuxbrew/.linuxbrew/bin/brew shellenv)"
   export PKG_CONFIG_PATH="/home/linuxbrew/.linuxbrew/lib/pkgconfig:/home/linuxbrew/.linuxbrew/opt/dbus/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
   export LD_LIBRARY_PATH="/home/linuxbrew/.linuxbrew/lib:/home/linuxbrew/.linuxbrew/opt/dbus/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
   # proxenos-factor (the Linux YubiKey helper) and proxenos-piv-card link
   # pcsc-lite. An atomic
   # image ships the runtime libpcsclite.so.1 and no .pc: link that system
   # library directly (the one the box's own pcscd speaks). Or set
   # PROXENOS_GATE_NO_PCSC=1 to have gate.sh skip both crates by name.
   export PCSC_LIB_DIR=/usr/lib64 PCSC_LIB_NAME='dylib:+verbatim=libpcsclite.so.1'
   # Mutation sweeps: cargo-mutants reads this natively. Size it to the box —
   # 8 on odin (32 threads / 60 GiB, 26 GiB available with a vLLM unit up,
   # measured 2026-10-29; a 1-job sweep left it idle). Some crates need 1:
   # the `testing` skill's diff-scoped sweep.
   export CARGO_MUTANTS_JOBS=8
   # The gate's app tier, in the app lanes' CI container — see
   # "The app tier on an atomic box" below.
   export PROXENOS_CI_APP_CONTAINER=1
   ```
   (A Debian-Trixie distrobox with `distrobox-export`ed binaries is the CI-exact-libc
   alternative; leave `FLEET_TOOLCHAIN_ENV` empty then.)

   **Mutation sweeps on the box** (author-side, the `testing` skill's panoptest
   suites — run them here for the Linux-only surfaces): the same command as on the
   Mac, prefixed with `TMPDIR=$HOME/fleet/mutants-tmp` so the per-job scratch
   copies land on disk, not the 16 GiB `/tmp` tmpfs (measured 2026-09-17: 8 jobs
   ≈ 4.7 GiB of copies; the tmpfs is what the sandbox crate's image hatch
   exhausted at byzantion/8.5). A sweep is a gate-class job: run it under
   `fleet-lock.sh`, never beside another gate. `panoptest` is installed on odin
   in the user area (`~/.cargo/bin`, 0.6.0-dev = panoptest `2ee99d61`, built
   2026-12-14 from a `git archive` of that commit, which cargo's install
   record names; kept at mac-dev's version — mjolnir runs the same build, and
   a `declared` suite needs it); the `testing` skill's
   "Discrimination proofs" has the odin steps.

4. **GNU rsync on the Mac.** `brew install rsync` — macOS ships BSD `openrsync`,
   which mishandles the `--filter=':- .gitignore'` rule. `remote-gate` auto-prefers
   a Homebrew rsync and warns otherwise.

## Usage

```sh
tools/fleet/remote-gate          # full gate, host-native, on FLEET_LINUX_HOST
tools/fleet/remote-gate fast     # inner-loop (fmt, clippy, nextest)
tools/fleet/remote-sh            # sync + an interactive shell to debug a failure
tools/fleet/remote-sh --no-sync  # just connect

FLEET_LOCK=0 tools/fleet/remote-gate     # skip the box lock (you know it's yours)
tools/fleet/fleet-lock.sh --self-test    # prove the lock still engages
```

## How it's wired (and why)

- **Dirty tree, not commits.** rsync sends exactly what's on disk (honoring
  `.gitignore`), so you can gate uncommitted work. Each `remote-gate` invocation
  uploads to a unique staging tree; only after it owns the fleet lock does it
  promote that snapshot into `FLEET_LINUX_DIR` and run the gate. A queued upload therefore
  cannot rewrite sources under the gate already running. Staging is removed on
  success, gate failure, or lock refusal. `test-remote-gate.sh` proves the
  queued/refused cases hermetically with fake SSH and a real local rsync.
  `remote-sh` uses its own disposable scratch tree unless `--no-sync` is given,
  so an interactive sync cannot rewrite the stable gate sources either.
- **`PROXENOS_REQUIRE_*` switches travel with the gate.** ssh carries no local
  environment, so remote-gate exports every `PROXENOS_REQUIRE_*` variable set
  where you run it (e.g. `PROXENOS_REQUIRE_LANDLOCK=1
  PROXENOS_REQUIRE_SECCOMP_PROBE=1 tools/fleet/remote-gate`) into the remote
  gate, quoted. That includes an assignment in the sourced `fleet.env`,
  exported or not, so a switch left there applies to EVERY later gate. Most
  consumers test presence (`var_os(..).is_some()`), so an empty value or `0`
  can still mean "required" (`PROXENOS_REQUIRE_LIFECYCLE_PARITY` treats empty
  as off; `PROXENOS_REQUIRE_SPDX_SBOM` wants exactly `1`). Delete the line to
  turn a switch off. Before 2026-10-15 they were silently dropped, so a gated test
  could defer on the box while the gate read green. `test-remote-gate.sh`
  pins the forwarding; its fake ssh strips them as real ssh would.
- **No target-dir aliasing, no override.** The tree lands in `FLEET_LINUX_DIR` (its
  own dir, distinct from any native checkout), so its **in-tree `target/`** is already
  isolated. remote-gate sets **no `CARGO_TARGET_DIR` override** — one would redirect
  fixture builds (the musl `seccomp-probe`) away from the in-tree path the tests look
  for, silently skipping the landlock/seccomp/memory enforcement tests. rsync excludes
  `target/`, so `--delete` never wipes it and rebuilds stay warm.
- **Privileged container tests need a rootfs.** The youki create/exec/landlock/seccomp
  tests self-skip without a base image. Set `FLEET_BASE_IMAGE` (passed through as
  `PROXENOS_PREBUILT_BASE_IMAGE`) to a **current** one on the devbox — stale → false
  results; rebuild (`assets/base-image/build.sh`, needs podman) when unsure.
- **A Firecracker build embeds whatever guest image you name.**
  `crates/proxenos-sandbox/build.rs` copies
  `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` into proxd as is. It reruns when
  the path or the file changes, but nothing compares the image to the tree.
  The image carries the guest `proxenos-agent-entrypoint`, so a stale image
  runs the OLD guest against the new host. On 2026-12-11, #929's Firecracker
  leg on odin failed on a read-only `/harness`. The cause was a 2026-09-09
  image that predated the harness-image attach in 8dcdca268. With CI's image
  for the same commit, the leg passed 31/31 (the record:
  `docs/prds/release-readiness/owed/t13/151-attach-stalls-on-a-1-mib-echo-in-the-daemon-s-control-channel.md`).
  - **The reliable way:** an image built from the exact commit you build
    proxd at, or CI's `firecracker-guest-image` artifact for that commit (the
    `guest-image-firecracker` job; `gh run download <run> -n
    firecracker-guest-image`). CI keeps it for ONE day (`retention-days: 1`).
    A push to main uploads none: for a commit on main, take the run the merge
    queue made for it. A commit merged directly, with the queue off, has no such
    run: rebuild the image. After that day, rebuild it with
    `assets/firecracker-guest/build.sh`, or re-run the run that uploaded it. Put
    it on its own path: never overwrite an image another run may be using. Then
    point the variable at it and rebuild proxd.
  - **A quick catch, one way only:** an image whose mtime
    (`ls -l --time-style=full-iso <image>`) is older than
    `git log -1 --format=%ci -- crates/proxenos-agent-entrypoint assets/firecracker-guest`
    at the commit you build is stale. A newer mtime proves nothing: a copy
    can reset it, and a build can come from an older checkout.
- **Where each gate class runs:** the full gate runs on the **host shell**
  (rootless, no sudo — cgroup-v2 + unprivileged userns are on by default on
  Fedora/Atomic), because rootless youki doesn't nest cleanly inside a default
  rootless distrobox. fmt/clippy/doc can run in a distrobox; the base-image rebuild
  needs the host + podman.
- **The app tier on an atomic box.** The full gate's `app (…)` steps build
  `proxenos-app --features desktop`, which needs the GTK/webkit `-devel`
  packages. An atomic Fedora image ships the runtime and not the `-devel` half,
  and this README avoids `rpm-ostree` layering. So with
  `PROXENOS_CI_APP_CONTAINER=1` in the toolchain env, `gate.sh` runs those three
  cargo steps through `scripts/ci-app-exec.sh`. That is the CI app lanes' own
  shim and ubuntu-22.04 image (built on demand by rootless podman, cached under
  `~/ci-app-cache`), so a green step here predicts `linux-app-check`, which runs
  the same three cargo steps. The
  labels say where the steps ran (`PASS  app (test desktop) [ci-app container]`).
  Two consequences of the synced tree:
  - **It has no `.git`**, so the drift check becomes `app (bindings drift vs
    synced tree)`. That step proves the regenerated ts-rs bindings equal the
    synced ones. It cannot see a binding you forgot to commit; the Mac gate and
    CI's `app` job cover that.
  - **`app (frontend)` is a named SKIP here.** `bun` and `node_modules` are
    absent, and the frontend is platform-neutral: the Mac gate and CI run it.

  The nightly cache refresh's `scripts/gate.sh` on the CI guests takes the same
  route via `RUNNER_ENVIRONMENT=self-hosted`. Undo on a box: delete the export.
  Measurements are in `docs/future/0124`.
- **Two full gates on the same box at once is now refused, not just discouraged.**
  `remote-gate` wraps itself in [`fleet-lock.sh`](#fleet-locksh--serialize-heavy-work-on-a-shared-box);
  the second gate waits for the first instead of contending. The rootless
  user-manager serializes poorly, and the nextest `serial-sandboxes` group only
  serializes the container tests *within* a run — nothing serialized *across*
  runs until the lock existed.

## fleet-lock.sh — serialize heavy work on a shared box

On 2026-08-19 a `cargo mutants` sweep was started on odin beside two running
gates. Its build script runs a podman image build in **every** mutant tree; the
box reached load 109, `sshd` could not fork, and it was unreachable for ~35
minutes. The README said "don't run two full gates at once". Prose is not a
mechanism.

```sh
tools/fleet/fleet-lock.sh [--wait SEC] [--eta MIN] [--name NAME] -- CMD...
```

A cooperative, advisory lock — one atomic `mkdir` of `/tmp/proxenos-fleet.lock.d`
on the **remote** box, with the holder's identity written into it immediately
after. A second heavy command waits (default 1 h) and prints who it is waiting
for; if the wait expires it **refuses with exit 75** rather than piling on.
75 is `EX_TEMPFAIL`, deliberately distinct from `gate.sh`'s 1, so "the box was
busy" never reads as "the gate is red".

**You decide what is heavy.** Never wrap `ls`, `grep`, `git status`, or tailing
a log — making light commands queue behind a 40-minute gate is worse than the
contention it avoids. Wrap what saturates the box: a full gate, a cargo build, a
podman image build, a mutation sweep, an FC live arm.

- `remote-gate` **wraps itself by default** — it is the one caller that never has
  to make the judgement. `FLEET_LOCK=0` opts out.
- `remote-sh` does **not**, because an interactive shell is usually light. Take
  the lock by hand once you are on the box and about to do something heavy:
  ```sh
  tools/fleet/fleet-lock.sh --name 'cargo build' --eta 20 -- cargo build --workspace
  ```
- **Degraded, never failing** — an unusable lock root warns loudly and runs the
  command anyway; a broken lock must not become a broken fleet. Contention is
  *not* degradation: a genuinely held lock refuses.
- **The lock lives exactly as long as the wrapped command's process group.** The
  command runs in a process group of its own. INT, TERM or HUP to the wrapper
  (Ctrl-C, a harness stopping its task, the box's side of a closed ssh session)
  is sent to that whole group, and the lock is released only when the group is
  empty; after a normal exit, too, anything the command left running in its
  group holds the lock until it ends. Before this, a signal reached only the
  wrapper's direct child: a cancelled remote gate kept odin's lock with its
  cargo running, and Ctrl-C stopped nothing, because a background command
  started by a script ignores SIGINT (owed t9/06, t9/07). A process that leaves
  the group (`setsid`, nextest's per-test groups, which nextest stops itself) is
  not waited for. Two costs of the separate group: a wrapped command that
  prompts on the terminal stops, and the run waits silently until a signal,
  which the wrapper CONT-backs (stdin is `/dev/null`, as before; owed t9/09);
  and a SIGKILL to the caller's group (`timeout -k`'s escalation) kills only
  the wrapper; the work keeps the lock until it ends.
- **A client that dies without exiting gets no cleanup.** `remote-gate` forwards
  INT/TERM/HUP to its ssh, whose exit closes the session and gives the box's
  wrapper its SIGHUP. A client SIGKILLed, a laptop asleep or a VPN gone may
  close nothing: the box's gate runs to its end and holds the lock. A waiter's
  busy message names the holder's pid and the commands that check it on the
  box; its owner can stop it with `kill -TERM <pid>`.
- Abandoned locks are broken automatically (the wrapper, its published child
  and the child's process group are all gone, or the lock predates the last
  reboot). A `kill -9`'d wrapper leaves its still-running heavy work
  authoritative; the lock becomes stale only after that work exits.
- `--self-test` runs the whole check set, including a **positive control** — a
  lock that silently never engages would otherwise print the same PASS as one
  that works. It prints its own count; this file deliberately does not restate
  it (`docs/future/0079` — a literal count in prose is drift waiting to happen).
  Run it on any box whose shell or coreutils flavor is new.

The lock is keyed to the **box**, not to `FLEET_LINUX_DIR`: two different synced
trees on one machine contend with each other, which is the point.

- **Nesting runs inside, never waits on itself.** A command already inside a lock
  that reaches a second acquire of the SAME lock dir runs straight through,
  taking and releasing nothing, when the holder exported that dir to its child
  (`FLEET_LOCK_HELD_DIRS`, set by the script, never by hand) AND the lock's
  recorded pid is the caller or an ancestor of it. Either alone does not count:
  an inherited marker can be stale, and a pid can be recycled. An ancestor
  holding the lock WITHOUT the marker (a wrapper from an older `fleet-lock.sh`)
  is refused with 75 at once, naming the cause, rather than waited on — that
  wait would be on itself. A different lock dir is acquired as usual. Paths are compared after resolving the parent's
  symlinks, so `/tmp/…` and `/private/tmp/…` on macOS are one lock.

### The mac-dev lock: the AVF gate takes it

`scripts/gate.sh avf` on macOS runs under `/tmp/proxenos-macdev.lock.d`, and so
does the full or fast tier with `PROXENOS_LIVE_AVF_TESTS` set (to any value: the
tests count `=0` as on), which runs the same VMs and holds the lock for its whole
run, so a measurement queued behind it waits that long (on
2026-10-20 the pre-push hook ran the AVF suite beside an AVF cost measurement
holding that lock, and 15 chunks had to be re-run). The tier takes the lock
itself, so the pre-push hook, a hand-run and a builder's run all wait; a held
lock waits `FLEET_LOCK_WAIT` (default 3600 s), then exits 75 with the suite not
run, and the hook blocks the push saying so. A `git push` already wrapped in the
lock (`FLEET_LOCK_DIR=/tmp/proxenos-macdev.lock.d tools/fleet/fleet-lock.sh
--wait 3600 --name … -- git push …`) still works: the hook's run nests inside it.
Wrapping is no longer needed for the hook's sake, only to hold the box across
the whole push. `scripts/gate-avf-lock-table.sh` pins the tier's behaviour.

## wave-preview — predict a merge wave

On 2026-10-02 #459 and #468 were each green alone, but together they carried two
semantic conflicts (a changed fn signature; a proptest oracle that does not model
Firecracker's `/tmp` tmpfs), found only after #468 merged, and textual conflicts
in the future index and `CHANGELOG.md` stopped the serial merge script twice. A
merge queue tests the tree that lands; `wave-preview` predicts what the queue
will do with a wave *before* anything is enqueued, so the operator approves a
composition and an order whose conflicts are already known.

```sh
tools/fleet/wave-preview [--gate remote|local|both|none] [--stop-on-conflict] \
                         [--keep] [--replay --base SHA] <pr>[=SHA]...
tools/fleet/wave-preview 470 469 459 471            # live: the open PRs, in enqueue order
tools/fleet/wave-preview --replay --base b4330a17 468=1bf49528 459=e844cce6
```

PR order is the enqueue order. It models the queue at group size 1: entry k is
merged (`--no-ff`, diff3, hooks run) onto main + the kept entries ahead of it, in
a detached worktree `.claude/worktrees/wave-preview-<UTC>-<pid>` (an existing
path is refused). Then on the final tree it runs `tracker.mjs lint` +
`evidence.mjs validate` (full output in the report) and the gate:
`FLEET_SYNC_ROOT=<worktree> tools/fleet/remote-gate fast` by default, run from
this checkout so its gitignored `fleet.env` is found. A failed index regeneration
keeps validation red even if final lint passes; a missing evidence validator is
also red.

- **Live mode** (default) reads each PR with `gh pr view` from this checkout:
  OPEN, based on `main`,
  not a draft (a draft cannot be merged, so it cannot be enqueued). It fetches
  `origin/main` + `refs/pull/N/head`, pins every head, and re-reads the heads at
  the end — a moved head voids the preview. `<pr>=SHA` is the approved head; a
  different current head is refused. Abbreviations must resolve unambiguously
  to that exact commit in this clone.
- **`--replay`** is for merged history: `--base` and `=SHA` on every PR, no
  PR-state checks or fetches, each SHA must exist locally; the report says REPLAY.
  Base and head pins are 7–40 hex digits; symbolic refs are refused.

**Classes.** Any textual conflict means the queue will eject that PR (GitHub
cannot build its merge-group commit). The class decides only whether the preview
keeps the PR so the gate still sees its code:

- **clean** — merged with no conflict.
- **MECHANICAL** — every conflicted file is a `docs/{future,decisions}/README.md`
  whose hunks all sit inside the `tracker:index` block (resolved by `tracker.mjs
  index`), or `CHANGELOG.md` whose every diff3 hunk has an empty base (both sides
  added: a preview-only union, ours then theirs — never `merge=union`). Kept.
  Changes now add `changelog.d/` fragments, so only a version bump edits
  `CHANGELOG.md` and this case is rare.
  Classification requires complete diff3 hunks in regular files; binary conflicts,
  symlinks and ambiguous or unsupported marker syntax are EJECTED. CRLF hunks
  are supported.
- **EJECTED** — anything else: `merge --abort`, the files listed, the rest of the
  wave still merges (`--stop-on-conflict` stops instead). The line says **NOT
  GATED — semantic conflicts unknown until it takes main**: an eject hides that
  PR's semantic conflicts, exactly as the queue would, and the tool never tries a
  trial resolution. The PR's re-preview after it takes main gates that half.

The report names each fix ("enqueue #N after #M lands, then take main") and, per
kept PR, its step commit and delta against the cumulative tree.

**Exit:** 0 green · 1 lint or gate red (beats 75 and 3) · 75 the fleet box was
busy (passed through from `remote-gate`) · 3 a conflict predicted · 2 usage, a
refused PR, a moved head, or a merge that failed without a conflict. On 0 or 3
the worktree is removed (`git worktree remove`) unless `--keep`, and exit 3
prints `resolution: git show <sha>` per MECHANICAL entry; every other exit keeps
it and prints its path. INT, TERM, or HUP before removal exits 130 and keeps the
worktree. Once removal starts, those signals are ignored so cleanup and its
report finish with the verdict status.

**What it never does:** write to GitHub (the only `gh` calls are the two `pr
view` reads), push, sign or bypass hooks (`--no-verify`), resolve a real
conflict, or `rm -rf` anything. Its merges are local, unsigned
(`commit.gpgsign=false`) preview commits.
Before any merge it refuses configured `merge.<name>.driver` keys at every
scope the preview sees, and merge attributes outside default/`-merge`, `text`
and `binary` in the base or any pinned head; `union` is refused too, including
`merge.default=union`. It checks both committed attributes and local overrides,
and does not normalize merge configuration.

`tools/fleet/test-wave-preview.sh` is the hermetic table (panoptest
`wave-preview-table`): a fixture repo with a stub tracker, a mocked `gh` that
fails loudly on any call outside the two reads, and the `WAVE_PREVIEW_REMOTE_GATE`
seam in place of `remote-gate` (`WAVE_PREVIEW_WORKTREE` pins the worktree path).

**Proven on** 2026-10-02's wave, `--replay`, `remote-gate fast` on odin, tool at
`baf67ac1` (after the Codex review; first run at `082e7fe6`, same verdicts):
- The hand-run preview came back the same: #469 and #459 MECHANICAL, gate green,
  exit 3.
- #468 then #459's pre-merge head: #459 EJECTED, NOT GATED, on `invariants.md`.
- #459 after a docs-only take-main: the gate went RED on both semantic conflicts.
  First E0061 in `cmdline.rs`; with only that call site fixed, the guest-mount
  proptest oracle (shrinking to a one-character path such as `/A`).

The pins and run details are in this paragraph's commit.

## enqueue.sh — put a green PR into main's merge queue

`main` merges only through the merge queue (ruleset 24759463), and `gh pr
merge` cannot enqueue there: it sends `enablePullRequestAutoMerge`, which is
refused while auto-merge is off. `enqueue.sh` makes the GraphQL
`enqueuePullRequest` call instead, always with the PR's full head as
`expectedHeadOid`.

```sh
tools/fleet/enqueue.sh <pr> --head SHA [--watch | --resume]
tools/fleet/enqueue.sh 565 --head 1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b --watch  # the approved head, all 40 digits
tools/fleet/enqueue.sh 565 --head 1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b --resume # after exit 3 or 4: watch, never enqueue
```

- It prints the PR's number, title and full head, then refuses (exit 1)
  unless the head is exactly `--head` and the PR is not already in the
  queue, OPEN, not a draft, based on `main`, MERGEABLE and CLEAN. Any merge
  state but CLEAN is refused, by choice, and the refusal says what it means:
  UNSTABLE (a check that is not required failed or is still running),
  BLOCKED (a required check or a rule not satisfied), BEHIND, DIRTY, UNKNOWN
  (GitHub still computing; retry), HAS_HOOKS, DRAFT.
- With `--watch` or `--resume`, a PR whose head reads as the approved one
  and that is already in the queue is watched instead of refused (its branch
  cannot be pushed while queued), and its state is not checked; one that has
  already merged at the approved head exits 0 at once. `--resume` is how to
  pick a watch back up after a lost enqueue response (exit 4) or the
  deadline (exit 3): it never enqueues, so a PR that left the queue unmerged
  in between (an ejection) is refused, not enqueued again — that would be a
  new enqueue, and it needs a fresh approval.
- `--head` is REQUIRED, with no opt-out, and is the FULL 40-digit SHA you
  approved (any case). A prefix is refused: someone who can push to the branch
  can grind a commit to match one (12 digits is about 2^48 tries). A current
  head that is not exactly it is refused, and GitHub, sent the same 40
  digits, refuses the enqueue itself if a push lands between the read and the
  call. A failed enqueue call says only that it failed and exits 4: a
  refusal and a lost response look alike, so whether the PR is queued is
  unknown. Re-run with `--resume`: it watches a PR that did get queued and
  refuses one that did not.
- An enqueue is not a merge: keep the branch until the PR shows MERGED,
  because an ejected PR still needs it. A queued branch cannot be pushed
  (GH006); dequeue it first (`dequeuePullRequest`).
- `--watch` polls every `ENQUEUE_POLL_SECS` (default 60) and prints a line
  when the PR state, the queue entries (`#N:position:state`) or the PR's newest
  `merge_group` run (among the newest 100) changes, until the deadline
  `ENQUEUE_WATCH_MAX_SECS` (default 10800, 3 h); the last wait is cut short
  to the deadline, so the watch ends at it.
- While that run has no conclusion, `--watch` also reads its jobs and prints
  ONE line per run and job for every job that has waited with no runner for
  `ENQUEUE_STALL_SECS` (default 300) or longer, unless every label it waits
  for is a GitHub-hosted image name: `linux`, `windows`, `macos`, `ios`,
  `linux-app-check` and `linux-app-build` alike, whichever runner lever routes
  them. That test assumes no self-hosted label starts with `ubuntu-`,
  `windows-` or `macos-`. A job is not named while a sibling in the same run
  is in progress on a runner and asked for every label it asks for: it is
  busy, not down (`macos` and `ios` share one runner and serialize). Four
  limits, read from the code and [`ci-runners.md`](../../docs/build/ci-runners.md),
  not measured: on a pool of several runners (the guest pool has four),
  members that are down are not named while one of them serves a sibling of
  the run, so the line names a pool with no runner serving the run; and only
  siblings in the same run count, so a job waiting behind another run's job
  on a one-runner pool (two queue entries building) is named. The wait counts
  from the job's creation, so a sweep that reads the jobs after a sibling ends
  and before the waiting job gets its runner names it once, with its whole
  wait, on a runner that is up. A runner that dies mid-job keeps its job in
  progress, and so the jobs behind it held, until GitHub gives up on that
  runner (a timeout not measured here). The
  line names the run, the job and the wait, never the labels; the job's
  name is printed with every byte outside printable
  ASCII as a space. It is a report only: unsetting the runner lever or
  re-enqueueing stays a person's call, a failed jobs read prints nothing, and no
  exit status depends on it.

**Exit:** 0 enqueued (with `--watch` or `--resume`: merged) · 1 refused
(nothing was enqueued; with `--resume`, also a PR neither queued nor
merged), or (watching) the PR was CLOSED or OPEN and out of the queue on two
sweeps in a row ("ejected?" — the PR's timeline says why) · 2 usage (a
`--head` that is missing, has no value, or is not 40 hex digits, an unknown
argument, a PR number that is not canonical digits, a poll, deadline or stall threshold
that is not a positive integer, no `gh`), a failed read before the enqueue, or
three failed reads in a row while watching · 3 the watch deadline passed with
the PR still OPEN; the message names its last-seen queue state, and it may
still merge; re-run with `--resume` · 4 the enqueue call failed and the
outcome is unknown; re-run with `--resume`.

It never dequeues, merges, pushes or comments. `tools/fleet/test-enqueue.sh` is
the hermetic table (panoptest `enqueue-table`): a mocked `gh` that records the
id and oid it was sent and fails loudly on any other call, and a `sleep` /
`date` pair on a virtual clock, so the 3 h default deadline runs in seconds.

## scan-ssh-exposure.sh — the fleet's ssh-exposure picture (G2)

gortyn/2.3 P2-14. For every seat: is its sshd reachable from OFF the box, and
what is it bound to ON the box? 2.3 records the BEFORE picture; 2.4 flips the
Linux/macOS seats to loopback-only (P2-16) and re-runs this with
`--expect-loopback`, which turns the same scan into the gate; gortyn/8.4
(P8-26) adds the Windows on-node leg, so Windows seats are gated too.

```sh
tools/fleet/scan-ssh-exposure.sh                    # the table, from FLEET_SEATS
tools/fleet/scan-ssh-exposure.sh --json             # the same, machine-readable
tools/fleet/scan-ssh-exposure.sh --port 2222        # a non-default sshd port
tools/fleet/scan-ssh-exposure.sh --expect-loopback  # gate mode (exit 1 on any exposure not marked expect=open)
tools/fleet/scan-ssh-exposure.sh --self-test        # hermetic; touches no fleet box
```

Seats come from `FLEET_SEATS` in the gitignored `fleet.env` (one
`name os ssh-target [local] [via=<ssh-target>] [expect=open]` line per seat; see
`fleet.env.example`) or from repeated `--seat '…'` flags.

- **Two legs.** *External:* the seat's ssh target is resolved through
  `ssh -G` first — it may carry `user@`, and it is usually a `~/.ssh/config`
  alias that DNS cannot resolve at all — then python3 connects to
  every resolved address, **v4 AND v6** (the M1.4 IPv6-escape lesson: a
  v4-only probe misses a v6 listener entirely). In `--expect-loopback` mode an
  **inconclusive** leg (`unresolved`/`error`) fails the gate: "could not tell"
  must never read as "not exposed". Only a refused connection classifies
  `closed`; timeouts, routing failures, and permission errors classify `error`.
  A malformed probe result also becomes `error`, and `absent` for both
  families fails the gate because no address family was actually tested.
  `nmap -Pn` enriches into the staging dir
  when installed, and is never required (odin has no nmap). *On-node:*
  over `ssh`, Linux `ss -ltnH 'sport = :<port>'` / macOS `netstat -an -p tcp`
  filtered to the port's `LISTEN` rows / Windows `Get-NetTCPConnection
  -State Listen` filtered to the port (below), classified **by address only** —
  `127.0.0.0/8` + `::1` → `loopback`, `0.0.0.0` / `*` / `[::]` → `wildcard`,
  anything else → `lan`. Mixed bindings: **the worst wins**. Not `lsof` on
  macOS: unprivileged `lsof -iTCP:22 -sTCP:LISTEN` cannot see the listener
  launchd holds for sshd — the first real scan had fulla answering `open`
  from off the box while its on-node leg saw nothing; `netstat` shows the
  `*.22` binding to any user.
- **A seat marked `local`** (the operator's own box) runs the on-node leg
  **in place** — no ssh to self, so a Mac with Remote Login off still
  classifies, and an empty table there is a definite `none`. The external
  leg still probes the seat's address like any other. The local short
  hostname must match the declared seat name before that table is trusted,
  just as a remote session must name the seat it claims to represent.
- **A seat marked `via=<ssh-target>`** (gortyn/2.4 P2-16) keeps its LAN
  target for the external leg — that is the `:22` the flip must close —
  and rides the `via` target (a mesh alias, `Host odin-dev` /
  `HostName <uuid>.mesh`) for the on-node leg, because a loopback-only
  sshd cannot be reached over the LAN any more. One target cannot serve
  both legs after a flip: a `<uuid>.mesh` target has no DNS and reads
  `unresolved` (the gate fails closed), a LAN target reads `error`. The
  via target never reaches the report; `local` and `via=` are exclusive.
- **A seat marked `expect=open`** (gortyn/8.4, kickoff Q1) is a seat whose
  sshd is meant to stay on the LAN — saga, whose sshd is the CI runner's
  access path, and mjolnir: no Windows seat is flipped (operator ruling
  2026-10-15), because mjolnir never refused on its LAN address (measured
  2026-10-15, one box, the Private profile), so the external leg cannot read
  `closed` there, and a seat whose proxd is down would be
  reachable only at its console. Strictly mesh-only Windows, and what it
  costs: the phase-2 runbook's §4b. Gate mode does not fail on its exposure, but an inconclusive
  leg (`error`, `unresolved`, no family) still fails it, and so do legs that
  contradict each other — external `open` while the on-node table lists
  `none` or `loopback`, which means the table cannot explain what answered
  off the box. Its row keeps the real class and adds `"expect":"open"`; every
  marked seat also prints an `EXEMPT: seat <name> (expect=open) …` line on
  stderr, and the JSON header lists them all in `"exempted":[…]`. The marker
  is refused on a Linux or macOS seat (decision 9: those keep the loopback
  posture). The reason belongs in the run's transcript beside the row.
  `expect=open` is the only expectation defined.
- **Names and classes only leave the tool.** The raw `ss`/`netstat`/`nmap` lines
  carry addresses, so they stay in a `mktemp` staging dir that the exit trap
  deletes; the table and `--json` carry the seat NAME, its os, the per-family
  external state, and the on-node class. That is what gets committed (the M2.2
  seat-name precedent).
- **Windows seats** (gortyn/8.4 P8-26; 2.3's `n/a-windows` carve-out is
  retired) run the on-node leg over
  [`win-pwsh --batch`](#win-pwsh--run-powershell-on-a-windows-fleet-box-mjolnir):
  `hostname`, then EVERY `Get-NetTCPConnection -State Listen` row filtered to
  the port in PowerShell and printed `[addr]:port`, then an in-band
  `END listeners=<n>` line counting every listener. Not `-LocalPort <port>`
  on the cmdlet: it throws when nothing listens, so a free port would look
  like a failure; the unfiltered list is never empty on a running box, so any
  throw is a real one (exit 1 → `error`). A failed listing and a free port
  print the same rows (none), so the exit code is not the only witness: the
  sentinel must come once, last, with `n > 0`, or the leg is `error`, never
  `none`. The CRLF output is stripped before the hostname comparison, and a
  line in any other shape makes the leg `error` rather than a guess. A
  Windows seat cannot be `local`.
- **An empty result from a successful, hostname-bound on-node session is
  `none`.** An SSH or in-place command failure is `error`, never `none`; it
  therefore fails `--expect-loopback`. The canned command seam is private to
  recursive `--self-test` children and cannot replace a collection's on-node
  observation.
- **No `fleet-lock.sh` wrap**, deliberately: the on-node leg is a single `ss` /
  `netstat`, and this README's own rule is *never wrap light commands*. Queueing
  a two-second scan behind a 40-minute gate would be worse than the contention
  it avoids.
- **`--self-test`** covers the classifier on canned `ss` AND `netstat` output
  from one host (both OS formats, a non-`LISTEN` row ignored, worst-wins,
  empty), the external leg against real local listeners (open, closed, a
  v6-only listener, a non-refusal connect error staying `error`, and —
  where the box has a routable address — that a wildcard bind answers
  off-loopback while a loopback bind does not), the `local` seat
  classifying those same real listeners in place (wildcard, loopback, a
  closed port as `none`, a wrong local hostname failing the gate, and a
  FAILING in-place `ss`/`netstat` — shadowed on `PATH` by a stub — as
  `error`), the seat driver end to end with a self-test-only canned
  on-node command (a failing canned command as `error`, a positive AND a
  negative `--expect-loopback` control, an inconclusive probe failing the
  gate, malformed/addressless external results failing it, a
  `<uuid>.mesh` target without `via=` failing it), the `via=` marker
  (a fake `ssh` on `PATH` records that the on-node leg dialed the via target
  while the external leg probed the LAN target and the gate passed; the via
  target absent from the report; an unreachable via target failing the
  gate), the Windows leg through the real `win-pwsh` (a fake `ssh` decodes
  the `-EncodedCommand` and records the target, `BatchMode` and that the
  cmdlet, the port, `Stop`, the catch's `exit 1` and the END sentinel were
  carried; CRLF rows classifying wildcard,
  loopback, a mixed table's worst and an empty table's `none`; a failing
  remote, a wrong hostname, a stray line, a missing, zero or non-final
  END sentinel each `error`; a positive and a
  negative `--expect-loopback` control; `win-pwsh` reading only
  `FLEET_WIN_HOST` from a hostile scratch `--fleet-env` file, and nothing
  under `--host`; with no fleet.env an exported `FLEET_WIN_HOST` names the
  box, and a file's value overrides the export), the `expect=open` marker (a
  wildcard seat passes, its row keeps the class and names the
  expectation, an inconclusive on-node or external leg still fails, a
  missing sentinel fails, an open external leg beside an on-node
  `loopback` or `none` fails while beside a wildcard it passes, each
  marked seat prints one `EXEMPT:` line and is listed in the header, and
  the exemption does not reach an unmarked seat in the same run), the
  `--fleet-env` seam (a comment-only seat file refused, a
  one-seat file read), the canned seam refused outside its parent self-test,
  and input validation (`--port` outside 1..65535 or
  non-numeric refused; a seat name outside `[A-Za-z0-9._-]` refused — the
  port reaches a remote shell and the name reaches the report; `local` with
  `via=`, an empty or shell-active via value, an unknown marker, a `local`
  Windows seat, an `expect=` other than `open`, `expect=open` on a Linux or
  macOS seat and a repeated marker refused). It prints its own check count
  and how many checks it skipped on this box. It runs in panoptest's
  `m24-selftests` suite (`panoptest run m24-selftests`), the recorded "did it
  run"; no CI lane runs it.

The iPad-rooted test mesh (frigg, fulla and saga, one seat per platform): its
setup, maintenance and re-pair are in [`test-mesh.md`](test-mesh.md).

## win-pwsh — run PowerShell on a Windows fleet box (Mjolnir)

The Windows fleet box (Mjolnir — the native-Windows Claude Code host + Windows-Proxenos
/ Lemonade dev host; **not** a Linux gate) is driven from the Mac the same way: over SSH.
But PowerShell-over-SSH has sharp edges — `powershell -Command -` reading a piped script
trips PSReadLine ("Specified method is not supported") on every line over a TTY-less
session and truncates output; nested quoting is fragile; CLIXML progress noise pollutes
stderr; and a big inline command hits the ~8 KB Windows command-line limit. `win-pwsh`
hides all of that:

```sh
tools/fleet/win-pwsh -c 'hostname; whoami'      # inline command
tools/fleet/win-pwsh -f setup.ps1               # run a local .ps1
tools/fleet/win-pwsh < setup.ps1                # script on stdin
tools/fleet/win-pwsh --host other-win -c '...'  # override the default host
tools/fleet/win-pwsh --batch -c '...'           # never prompt: ssh/scp with BatchMode=yes
```

It base64(UTF-16LE)-encodes the script into `powershell -EncodedCommand` (no stdin, no
PSReadLine), **auto-falls-back to `scp` + `-File`** when the script is too long for the
command line, silences the CLIXML stream, and passes the **remote exit code** straight
through. Host = `--host`, else `FLEET_WIN_HOST` as fleet.env (or `--fleet-env FILE`) sets
it, else an exported `FLEET_WIN_HOST`, else the `mjolnir` ssh alias (the order it had
before the file moved into a child shell); the file is read in a child shell for that
one variable, and not at all under `--host`, so nothing else in it (a function, a `PATH`
edit) reaches the session. For files,
plain `scp` is already reliable: `scp x 'mjolnir:C:/Users/dustin/...'`. Background on the
gotchas (the gh-token DPAPI trap, the memory directory-junction) is in the
`project_mjolnir_setup` fleet-memory fact.

## win-custody-probe.ps1 — Credential Manager custody probe (Mjolnir)

`win-custody-probe.ps1` probes the Windows Credential Manager exactly the way
keyring 3's `windows-native` store uses it (`CRED_TYPE_GENERIC`,
`CRED_PERSIST_ENTERPRISE`, target `{account}.{service}`), so its PASS/FAIL in a
given session type predicts what proxd's `KeyringBackend` will see there. Born
for byzantion/7.2's two evidence jobs:

- **The DPAPI session-type matrix**: key-based SSH logons can't unlock the
  user's DPAPI master key (the recorded gh-CLI trap), so vault ops may fail in
  exactly the session type the dev loop uses. Run `-Mode probe` (a put→get→
  delete round-trip plus session context) in each session type and record it:
  ```sh
  tools/fleet/win-pwsh -c 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File <repo>\tools\fleet\win-custody-probe.ps1 -Mode probe'
  ```
- **The per-user custody proof** (`future/0036` item 3): `-Mode write|read|delete
  -Target <name>` single ops, run as a second local user / SYSTEM via
  `schtasks`, against a credential the per-user daemon enrolled — the reads
  MUST fail (per-user vault isolation). A read never prints secret bytes
  (length + SHA-256 prefix only).

Parameters need a real `-File` invocation (`win-pwsh -f` inlines the script
body and cannot pass them — use `-c` with the synced-tree path as above).
Scripts here are ASCII-only: `-EncodedCommand` re-encodes to UTF-16LE and
non-ASCII has burned us in transit before.

## Not yet built

A `--git` reproducible mode (push the branch to a bare fleet remote on the box and
check it out, for exact-commit repro or driving the gate *from* Windows where CRLF
makes rsync fussy) is a clean future addition. The rsync path above is the daily
driver; add `--git` if/when you actually drive gates from the Windows box.
