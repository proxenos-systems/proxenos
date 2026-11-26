# future/0124 — `remote-gate` cannot finish `gate.sh` on odin: the app-desktop tier needs `-devel` packages an atomic image does not layer

> **Status:** Resolved
> **Kind:** limitation
> **Resolved:** remote-gate app-tier fix (2026-09-21) — none of the three
> recorded options. The measured "before" run found TWO causes, not one:
> (1) the three cargo steps die in `pkg-config` (no GTK/webkit `-devel` on the
> atomic image, as recorded below); (2) `app (bindings drift)` never reached
> the bindings at all: `remote-gate` syncs the tree WITHOUT `.git`, so
> `git diff` exited 129 ("Not a git repository"), red even if the tests had
> run. Shipped: `scripts/ci-app-exec.sh` takes a second trigger,
> `PROXENOS_CI_APP_CONTAINER=1`, set box-side in odin's toolchain env. The
> gate's app tier runs its three cargo steps through that shim, so on odin
> they run in the `linux-app-build` lane's own ubuntu-22.04 image (no
> layering, zero cost per image rebase, undone by deleting one line), and
> each label says ` [ci-app container]`. A tree with no `.git` compares the
> regenerated bindings against a snapshot of the synced ones, as
> `app (bindings drift vs synced tree)`. It is narrower than `git diff`, and
> says so: forgot-to-commit stays with the Mac gate and CI's `app` job.
> `app (frontend)` stays a named SKIP that now says where it runs. A full
> `remote-gate` on odin went from exit 1 (224 s) to exit 0 (267 s). Pinned by
> `scripts/app-gate-table.sh` (panoptest `app-gate-table`, 9 rows), each row
> proved to discriminate by nine hand splices. On odin, three splices turned
> clippy, doc and drift red, and doc's failure shows `-D warnings` reaching
> the container. Side effect, deliberate: the nightly cache refresh's full
> `gate.sh` on the Fedora CI guests (no `-devel` either) takes the same
> container route via `RUNNER_ENVIRONMENT=self-hosted`. Tables below.
> **Blocking:** Nothing today — the tier `remote-gate` exists to cover (fmt, clippy, nextest, doctests, doc) runs and passes, and CI builds the Linux app in the lane `vars.LINUX_APP_RUNNER` selects (`docs/build/ci-runners.md:17`), not here. The cost is that a FULL `remote-gate` on odin can never report green, so its verdict has to be read per-step rather than taken whole.
> **First flagged:** gortyn/4.4 S5a, 2026-09-19 — the C2 (`CheckContext.calling_session: Option`) remote gate, run to cover 16 sites a Mac never compiles.
> **Owner:** founder

`scripts/gate.sh` (full) on odin fails four steps, all in the app tier:

```
PASS  fmt
PASS  clippy
PASS  test (nextest)
PASS  doctests
PASS  doc
FAIL  app (clippy desktop)
FAIL  app (test desktop)
FAIL  app (doc desktop)
FAIL  app (bindings drift)
SKIP  app (frontend): app/node_modules is absent
GATE: FAILED (full)
```

Each failure is the same cause — `wayland-sys v0.31.7`'s build script cannot
find `libwayland-client` through `pkg-config`:

```
error: failed to run custom build command for `wayland-sys v0.31.7`
  cargo:rerun-if-env-changed=WAYLAND_CLIENT_NO_PKG_CONFIG
  …
```

## What is actually missing (measured on the box, 2026-09-19)

Odin runs **Aurora `latest-44.20260918.2` (Kinoite)** — an atomic Fedora KDE
image — with `systemctl get-default` = `graphical.target` and a live seat0
session. It is **not headless**, and it runs the Proxenos GUI itself
(`WEBKIT_DISABLE_DMABUF_RENDERER=1`). So the RUNTIME libraries are present:

```
/usr/lib64/libwayland-client.so.0
/usr/lib64/libwayland-client.so.0.26.0
```

What is absent is the **development** half — the `pkg-config` metadata a
build script needs:

```
wayland-client.pc     : not in /usr/lib64/pkgconfig or /usr/share/pkgconfig
gtk+-3.0.pc           : absent
webkit2gtk-*.pc       : absent
```

That is the ordinary shape of an atomic image: the runtime ships, the `-devel`
packages do not, and adding them means `rpm-ostree` layering — which
`tools/fleet/README.md` explicitly steers away from ("get the toolchain + build
deps on the host shell **without rpm-ostree layering**"). The Rust toolchain is
Homebrew-on-host for exactly that reason, and Homebrew does not carry a usable
GTK/webkit2gtk stack.

So this is not "the box has no GUI"; it is "the box's GUI is not a build
environment, by design", and the app tier is the one part of `gate.sh` that
needs one.

## How to read the verdict

`remote-gate` reports honestly: it does `set +e; ssh -tt …; gate_status=$?;
set -e; exit "$gate_status"`, and `ssh -tt` propagates the remote status
(measured: a remote `exit 42` comes back as 42). A full run on odin therefore
exits NON-ZERO, correctly, because the gate really did fail.

The trap is only that the failure is not yours: the last line reads
`GATE: FAILED (full)` on a workspace that is entirely green, so a session
reading the tail — or trusting the exit status without asking WHICH step failed
— goes looking for a defect in a diff that touches no app file.

**Read the per-step lines.** A failing `app (…)` step is environmental unless
the diff touches `app/` or `crates/proxenos-app/`. Until the app tier is either
buildable here or out of scope, a full `remote-gate` on odin cannot return
green, and that is the thing to know before running one.

## Options, none taken yet

- **Layer the `-devel` packages on odin** (`wayland-devel`, `gtk3-devel`,
  `webkit2gtk4.1-devel`, …). It would work, but it is precisely the
  `rpm-ostree` layering `tools/fleet/README.md` avoids, and it makes every
  image rebase a re-layering step.
- **Give `remote-gate` an app-tier opt-out** — a `FLEET_GATE_TIER`, or a
  `gate.sh` tier that runs the workspace steps only. This matches what the box
  is FOR: the privileged sandbox tests, which is why a Mac session reaches for
  it in the first place.
- **Run the app tier where CI runs it** — the lane `vars.LINUX_APP_RUNNER`
  selects (`gh variable list` shows its value) builds the
  Linux app with the dev packages present whether the variable is set or unset. `remote-gate` could
  declare the app tier out of scope and say so in its output.

Until one is chosen, a session running `remote-gate` should read the per-step
results and treat a failing `app (…)` step as environmental unless its own diff
touches `app/` or `crates/proxenos-app/`.

*Corrected 2026-09-19, same day as filing.* This note first claimed
`remote-gate`'s wrapper "exits 0 even when the remote gate failed". That is
FALSE — the script propagates, and the missing-`fleet.env` path exits 2, not 0.
The original claim came from misreading a shell invocation
(`remote-gate > log 2>&1; echo $?`, whose reported status is the `echo`'s). The
"propagate the exit status" option has been dropped with it. Note the same
"exits 0" belief appears in `.claude/plan-gortyn-4.4.md` and
`.claude/kickoff-gortyn-4.4-s5a.md` about the missing-`fleet.env` case; it is
stale there too.

## Resolution — measured on odin (2026-09-21)

All runs were `tools/fleet/remote-gate` from the Mac to `odin-dev`
(Aurora `latest-44.20260918.2`, 32 cores). Each output line was timestamped
on the Mac, and the exit status is `remote-gate`'s own (`PIPESTATUS`).
Seconds are cumulative from the start of the invocation, so the first step
also carries the upload + promotion.

| Step | E0 before, `4ef842d2` | s | E1 after, `ef5d185a` | s |
|---|---|---|---|---|
| fmt | PASS | 38 | PASS | 33 |
| clippy | PASS | 41 | PASS | 37 |
| test (nextest) | PASS | 167 | PASS | 165 |
| doctests | PASS | 169 | PASS | 167 |
| doc | PASS | 220 | PASS | 220 |
| app (clippy desktop) | FAIL (`wayland-sys` et al.: `pkg-config`) | 220 | PASS `[ci-app container]` | 247 |
| app (test desktop) | FAIL (same) | 221 | PASS `[ci-app container]` | 261 |
| app (doc desktop) | FAIL (same) | 223 | PASS `[ci-app container]` | 267 |
| app (bindings drift) | FAIL (`git diff`: not a git repository) | 224 | PASS (`… vs synced tree`) | 267 |
| app (frontend) | SKIP (no `node_modules`) | 224 | SKIP, names where it runs | 267 |
| **verdict** | `GATE: FAILED (full)`, **exit 1** | 224 | `GATE: PASSED (full)`, **exit 0** | 267 |

The app tier costs a full gate **47 s** on odin (clippy 27, test 14, doc 6).
E1's container cache (`~/ci-app-cache/target-local`) was last used
2026-08-19, so it was partly warm.

**The app tier alone** (`remote-gate app`, tree unchanged):

| Run | clippy (incl. upload + promotion) | test | doc | total | exit |
|---|---|---|---|---|---|
| E2, warm | 35 s | +3 s | +4 s | 42 s | 0 |
| E2b, warm, after E3 | 35 s | +5 s | +3 s | 43 s | 0 |

**True cold**, run on odin under `fleet-lock.sh` with a fresh
`CARGO_TARGET_DIR` (`RUNNER_NAME=cold-0124`). The persistent `/root` mount
(rustup + cargo registry, 2.1 GB) stayed warm. Both artifacts were removed
afterwards; `:current` was untouched.

| What | Time | Notes |
|---|---|---|
| clippy | 27 s | 319 crates compiled, 169 checked |
| test | 37 s | 448 compiled; 175 tests, 175 passed |
| doc | 6 s | |
| target dir | 7.0 GB | per `RUNNER_NAME`; odin's is `target-local` |
| image, `podman build --no-cache` | 45 s | 1.17 GB; the digest-pinned base was already local |

**E3 — discrimination on odin** (`remote-gate app`, three uncommitted splices
synced together, then reverted; E2b re-proved the clean tree):

| Splice | Step | Result |
|---|---|---|
| `v.len() == 0` in `systemd.rs` (compiled ONLY for `linux` + `desktop`) | app (clippy desktop) | FAIL, `clippy::len_zero` the lib target's one error |
| ``[`NoSuchItemFuture0124`]`` on `DaemonStatus`'s doc | app (doc desktop) | FAIL, `unresolved link` (a warning unless `-D warnings` reaches the container) |
| a hand edit to the synced `AppError.ts` | app (bindings drift vs synced tree) | FAIL, and it ALSO flagged `DaemonStatus.ts`: ts-rs exports doc comments, so the doc splice was a DTO change without regenerated bindings, which is exactly this step's scope |

**Why the ci-app container over the alternatives.** The gate should test the
property the merge authority enforces. `linux-app-build` builds in this exact
image, so a green step on odin predicts that lane. A Fedora toolbox would test
against newer host GTK/webkit and could pass where CI fails. `rpm-ostree`
layering re-layers on every rebase and reboots the GUI + vLLM box. Declaring
the tier out of scope would drop coverage the container gives for 47 s.

