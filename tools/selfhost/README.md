# selfhost — a persistent, self-hosted Proxenos daemon for dogfooding

A small lifecycle tool (plus a Claude Code skill + slash-command) that stands up
a **separate, persistent** Proxenos daemon (`proxd`) and lets you **update** it to
the latest dev code with one command, keep a **Last-Known-Good** build, and
**rollback** instantly. It powers the in-repo offload tooling (`/draft-commit`,
`/draft-critic`, `/local-summarize`), which POST to proxd's HTTP endpoint at
`http://127.0.0.1:8645` and route to whichever backends the daemon has registered
(see [Backends](#backends-selfhost_backends)).

> macOS (launchd) and Linux (systemd `--user`). The lifecycle, smoke/LKG/rollback
> logic, and offload wiring are identical; only the service manager and the
> binary-signing step differ per platform (see below).

## Why it's separate from the build tree

The dev/test build tree churns `target/debug/proxd` constantly: `cargo build`
relinks it, and the AVF/sandbox live-test harness `codesign --force`s it on every
run. A daemon running from there gets re-signed and relinked **out from under the
running process** (the likely cause of the offload listener silently dying mid-run).

So this daemon is a **fully separate artifact**:

- **Binary** lives in `~/.proxenos/selfhost/bin/` as a **copy** — `cargo build`,
  `cargo clean`, and the test harness never touch it.
- **State** lives in `~/.proxenos/selfhost/state/` (its own `config.toml`, `store.db`,
  audit log, and discovery file) — survives binary updates.
- **macOS: signed with a stable identity** (`Developer ID Application: …`, not
  ad-hoc), so the keychain recognizes proxd across updates — one "Always Allow"
  becomes permanent, until the identity changes (see Prerequisites). **Linux has
  no per-binary signing step** (the Secret Service keys by service name, not
  binary identity), so the copy is run as-is.
- **Fleet member** (2026-07-16, the ADR 0012 dogfood-topology decision): each
  selfhost is an ordinary phone-ceremonied member of the operator's fleet.
  Mesh is the workspace default since 2026-08-07 (the ADR 0015 addendum), so
  a plain build suffices (`SELFHOST_FEATURES` remains an override hook —
  e.g. `--no-default-features` for a mesh-less proxd, which refuses a
  `config.toml` carrying a `[mesh]` table). Off-box models are consumed over the mesh
  (`[mesh] use_fleet_inference`) or served over it (`serve_inference`) — never
  by registering another box's engine at a LAN `endpoint_url`; the daemon
  refuses that at registration (the ADR 0012 addendum, full text in
  `docs/architecture/invariants.md`). The `[mesh]` table is an operator edit;
  `ensure_config` never overwrites an existing `config.toml`.

The dev/test harness still uses a *different* binary (`target/debug/proxd`,
ad-hoc-signed on macOS) and runs `--backend memory` with the host listener off,
so there is **no** collision on `:8645`, the IPC socket, or the keychain
(`proxenos` vs `proxenos-test`). See **Test isolation** below for the full
enumeration.

> **Do not** run this alongside the *installed app*'s bundled proxd login-item —
> they'd collide on `:8645`, the per-user IPC socket, and (macOS) the keychain.
> On Linux the units are distinct names (`proxenos-dogfood.service` vs the app's
> `proxd.service`), but they still share the socket + `:8645`. Run one or the
> other.

## Layout

```
~/.proxenos/selfhost/
  bin/
    proxd-<gitsha>[-dirty]   # stamped copies (one per build; macOS-signed)
    current -> proxd-<sha>   # the symlink the service runs
    lkg     -> proxd-<sha>   # last promoted-good
  state/                     # persistent: config.toml, store.db, audit, discovery
    config.toml              # http_listen = "127.0.0.1:8645"
    http-listen.key          # the endpoint's key; proxd makes it at its first start
  logs/                      # macOS only (launchd StandardOut/ErrorPath)
    proxd.out.log            # proxd's log; Linux logs to the journal: journalctl --user -u proxenos-dogfood
    proxd.err.log            # launchd's stderr file; proxd leaves it empty
```

> Namespaced under `~/.proxenos/selfhost/` so it never disturbs sibling files
> there (e.g. the phase-8 `updater.key`). `uninstall --purge` deletes only this
> subtree.

The service runs `current` at login and is restarted by repointing the symlink —
the service definition itself never changes:

- **macOS:** a LaunchAgent (`systems.proxenos.dogfood`) with `KeepAlive`;
  `update`/`rollback` `kickstart -k` it.
- **Linux:** a systemd `--user` unit (`proxenos-dogfood.service`,
  `Restart=on-failure`); `update`/`rollback` `systemctl --user restart` it.
  Note a `--user` service runs only while you're logged in unless you enable
  lingering (`loginctl enable-linger $USER`) — fine for a dev dogfood box.

## A laptop seat and sleep

A seat is only on the mesh while its host is awake. When a laptop sleeps, its
peers time out its connections and the relay drops its session; nothing is
wrong with either. Each wake then logs a burst that reads like a relay fault:

```
INFO mesh: host_resumed slept_secs=482 resumed_at=2026-09-26T17:06:21Z
WARN … relay-actor: Lost connection to relay server: … Connection reset by peer (os error 54)
INFO mesh: conn_closed peer=… reason=transport_error("reset by peer")
```

The `host_resumed` line is the cause; the resets are the peers and the relay
refusing connections they already gave up on. The seat reconnects within a
few seconds of each wake. A lid-closed Mac also makes short scheduled
"DarkWake"s through the night, so expect a burst every few minutes, some on a
fixed minute of the hour. The Fleet pane's "Host last woke" row shows the
same fact, and while a seat sleeps, other seats' requests for a model only it
serves get a `503` naming it rather than a `404`. Windows seats do not log
the line (measured blind 2026-10-13) ([future/0154](../../docs/future/0154-host-resume-detector-is-likely-blind-on-windows.md)).

To confirm on macOS, match the times in `pmset -g log | grep -E 'DarkWake|Wake from|Entering Sleep'`
(local time) against the log (UTC).

To keep a Mac seat online with the lid closed:

- **Clamshell mode**: power, an external display, and an external keyboard or
  mouse keep a closed MacBook awake. A Thunderbolt connection that powers the
  Mac but drives no display does not.
- `caffeinate -i` (which some tools, Claude Code among them, run while busy)
  only blocks *idle* sleep and does not stop lid-closed sleep.
- `sudo pmset -a disablesleep 1` blocks all sleep, lid-closed included. It is
  undocumented, applies to the whole machine, and stays set until
  `sudo pmset -a disablesleep 0`.

## Test isolation (no cargo-nextest collision)

The dogfood daemon runs from the *real* per-user environment, so it shares some
namespaces with anything else that runs `proxd`. Each potential collision and how
it's avoided:

| Surface | Dogfood daemon | cargo-nextest test daemons | Verdict |
|---|---|---|---|
| **State dir** | `~/.proxenos/selfhost/state` | a per-test `TempDir` | distinct → no collision |
| **IPC + discovery socket** (`$XDG_RUNTIME_DIR/proxenos-<uid>.sock`) | the real `$XDG_RUNTIME_DIR` | sets `XDG_RUNTIME_DIR` to the tempdir | nextest never touches the real socket; the **smoke** also pins `XDG_RUNTIME_DIR`/`TMPDIR` to its throwaway dir so it can't hijack the running socket (`Listener::bind` removes-and-rebinds on `AddrInUse`) |
| **Offload `:8645`** | binds it | `--backend memory`, no `--http-listen` → binds nothing | no collision; the smoke uses a throwaway port (`:8646`) |
| **Keychain** (`proxenos` vs `proxenos-test`) | prod `proxenos`, but enrolls **no** keys (selfhost registers keyless backends only) | `--backend memory` (no keychain) / gated live tests use `proxenos-test` | no collision |
| **systemd scopes** (`user.slice:proxenos:<id>`) | launches **no** sandboxes (routes inference only) → creates none | `native_linux` tests create per-UUID scopes | no name collision; the dogfood adds no scope pressure |

The one collision the tool cannot dissolve is the **installed app's login-item
proxd** (shares the real socket + `:8645`) — run one or the other (see above).

## Commands

```
tools/selfhost/selfhost install      # one-time setup (or just run `update` once)
tools/selfhost/selfhost update       # build dev tree -> sign -> smoke -> swap -> restart -> verify
tools/selfhost/selfhost rollback     # current -> lkg, restart (instant recovery)
tools/selfhost/selfhost promote      # mark the running build as lkg
tools/selfhost/selfhost status       # sha's, daemon up?, :8645, registered backends, app, aliases
tools/selfhost/selfhost app          # build + launch the Tauri control-plane app (auto-connects; macOS only)
tools/selfhost/selfhost app-stop     # stop the app (macOS only)
tools/selfhost/selfhost start|stop   # load / unload the daemon service
tools/selfhost/selfhost logs [-f]    # tail proxd stderr
tools/selfhost/selfhost uninstall [--purge]
```

## Installing a prebuilt bundle (`--from`)

`install` and `update` normally compile the tree they live in. `--from` installs
a **CI-built bundle** instead, so a seat needs neither a Rust toolchain nor a
checkout:

```
selfhost update --from latest              # newest green ci.yml bundle from main
selfhost update --from v0.24.1             # the bundle attached to that release
selfhost update --from ./proxd-linux-x86_64-abc1234.tar.zst
selfhost update --from run:12345678 --accept-unattested     # a branch-bundles run
selfhost update --from branch:feat/x --accept-unattested    # newest bundled commit on that branch
```

This exists because building on the target host is not free. `selfhost update`
used to run `cargo build --release` in the checkout **on the machine being
updated**; on frigg that is an ~11 GiB build sharing a 30 GiB box with two
12 GiB CI guests, and on 2026-08-18 the kernel resolved the contention by
OOM-killing a guest. Half the CI pool went down for eight hours while the
deploy itself reported success. The build belongs in CI.

**How `latest` picks a build.** From commits, not from `gh run list`: GitHub's
run listing is intermittently stale (on 2026-10-02 the same query returned
09-28 runs first, then today's half an hour later). `selfhost` reads main's
HEAD, then walks the commit listing, checking at most 40 **builds**: commits
whose **CI run on main** ran the `proxd-artifact-<os>` job. A commit's
`workflow_dispatch` runs are asked first, then its push runs, and the commit
gets one verdict across both. Main builds bundles on demand since 2026-10-14
(`gh workflow run ci.yml --ref main`); before that every push run carried
them, and those stay installable while they live. A commit with no run, or
whose runs skipped the producer (every push run since 2026-10-14), is not a
build: it consumes only the separate 100-commit probe budget, which includes
the prepended HEAD, so a run of merges since the last dispatch cannot crowd
it out. A commit committed after the cutover (`LATEST_PUSH_PRODUCERS_UNTIL`,
set a little after it) is not asked for push runs at all; HEAD always is.
The first success wins. If HEAD itself has no green build for this
platform (never dispatched, still building, failed, or its run not
registered yet) it says so, names the dispatch that would build it, and
installs the newest green one, naming how many builds it passed over. An API error stops the install; it is never read as "no run". The
attested manifest must name the commit it resolved. (`branch:` walks the same
way: see "How `branch:` picks a build" below.) The budgets are not a time
window; a green main build outside either limit requires an explicit source
or a later update after a newer main build succeeds.

An older installed `bin/selfhost` keeps its old resolver until a successful
bundle update replaces it. For the first update using this fix, run
`tools/selfhost/selfhost update --from latest` from a checkout containing it.
A bundle containing the fix then supplies the updater for later invocations.

**What is verified, in order, before anything is installed:**

1. **Provenance** — `gh attestation verify` against the *sealed* tarball,
   pinned with `--signer-workflow` and `--source-ref` to the lane that should
   have produced it (`ci.yml` at `refs/heads/main`, or `release.yml` at the
   requested tag). Checked first so unverified bytes are never extracted.
2. **Checksums** — `SHA256SUMS` over the extracted payload.
3. **Platform** — the manifest's `os`/`arch` against this host. Cheap and
   local, so it runs before the second network round-trip.
4. **Commit** — a second `gh attestation verify`, restating workflow and ref
   *and* adding `--source-digest` for the commit the manifest claims. All three
   constraints go in one call on purpose: each `gh attestation verify` succeeds
   if **any** attestation on the artifact satisfies the flags it was given, so
   splitting them would prove only that *some* attestation matches the lane and
   *some* attestation matches the commit — possibly two different ones. This
   forces a single attestation to carry the whole claim.
5. **No downgrade** — a `behind` result from the GitHub compare API is
   refused for an attested bundle. A `diverged` pair (typically a branch
   build moving to main) cannot be ordered from here: it installs with a
   warning, and `selfhost rollback` restores the last promoted-good build
   (`lkg`), which can differ from the previously running build. Identical
   commits pass this ancestry check; the stamp check below still protects
   current and `lkg`. Skipped when there is no running build or its
   stamp is dirty; skipped with a warning when the comparison is unavailable;
   overridden per run by `SELFHOST_ALLOW_DOWNGRADE=1`.
6. **Smoke** — the existing isolated boot, exactly as for a local build.

Any failure aborts and the running daemon keeps serving. Two details worth
being exact about, because both are easy to overstate:

- Steps 2–4 necessarily follow extraction into a throwaway directory, since
  those files live *inside* the archive. What is guaranteed is that nothing is
  **installed**, not that nothing is unpacked.
- A candidate *is* written into `bin/` as `proxd-<sha>` before smoke runs —
  smoke boots that stamped copy. What smoke gates is the **swap**: `current`
  does not move, and the service is not restarted, until it passes.
- A stamp already named by `current` or `lkg` is refused before any of its
  files change. Dirty rebuilds at one commit share `<sha>-dirty`; reusing
  that directory would change a running daemon's helper before smoke and
  destroy its rollback copy. Commit the changes or install a different
  build first; use `rollback` to select the existing `lkg`. An unreferenced
  stamp can still be rebuilt, removing any helpers the new build lacks.

**Prerequisites:** `gh`, authenticated. It is needed for `latest` and tag
fetches *and* to verify provenance on a local file, so a local path is not
credential-free. No `jq` is required: the commit binding is enforced by `gh
attestation verify --source-digest`, not by parsing JSON here.

**A bundle you built yourself** has no attestation. `SELFHOST_ALLOW_UNATTESTED=1`
accepts one; it is the only legitimate use, and it is deliberately not the
default.

**A release bundle saved to disk** is signed by `release.yml` at its tag, not by
`ci.yml` at `main`, and nothing in the file says so. Name the release when
installing it from a path, or verification will correctly reject it:

```
selfhost update --from ./proxd-linux-x86_64-abc1234.tar.zst --tag v0.24.1
```

**Branch bundles (`run:` / `branch:`) — unattested by design.** For pre-merge
fleet testing, `.github/workflows/branch-bundles.yml` (dispatch:
`gh workflow run branch-bundles.yml --ref <branch>`) builds the same three
platform bundles from a branch head on hosted runners — with **no provenance
attestation minted, deliberately**: attestations are a permanent public
record, and unmerged branch heads that may never merge do not belong in it.
The honest posture is "unattested test build, operator-acked":

- `--accept-unattested` is required on **every** invocation (flag-only — no
  env twin, so consent never outlives the decision). Without it the install
  refuses loudly, naming the run id, branch, and head sha; the re-run with
  the flag is therefore an informed acceptance of a concrete run. It is
  refused for every other source, and `SELFHOST_ALLOW_UNATTESTED` ("I built
  this file myself") does **not** substitute — the two hatches are distinct
  on purpose.
- Verification steps 1 and 4 above are replaced by the ack plus a cross-check
  of the manifest's commit against the run's head sha (API-trust, not
  cryptographic — exactly the trust the operator exercised by dispatching
  the run). Steps 2 and 3 run unchanged; the downgrade check in step 5 applies
  only to attested bundles.
- **How `branch:` picks a build.** Through the same commit walker as `latest`
  (never `gh run list`, `docs/future/0191`): the branch's head from
  `branches/<name>`, then its commits, HEAD first, asking each for its
  `branch-bundles.yml` `workflow_dispatch` run on that branch. The first commit
  whose run has a successful `proxd-artifact-<os>` job **and a live artifact**
  wins (branch bundles expire after 3 days, so an expired one is skipped, not
  downloaded). The workflow is dispatch-only, so HEAD is often newer than the
  last bundled commit: that prints a warning naming both and installs the
  bundled one, and the ack names the concrete run id. A rebase or force-push
  after dispatching, or a deleted branch, leaves the dispatched commit off the
  branch, so nothing resolves and the error points at `--from run:<id>`
  (there is no fallback to the listing). Branch names are limited to
  `[A-Za-z0-9._/-]`.
- By default, `latest` and release tags require provenance from
  `ci.yml`+main / `release.yml`+tag and verify attestation fail-closed. The
  `SELFHOST_ALLOW_UNATTESTED=1` override skips those checks; it is intended
  only for a local bundle you built yourself. `run:` conversely refuses a
  `ci.yml` run id — the trust mapping stays 1:1.
- `status` shows the installed build's provenance (from the `.origin`
  sidecar below) and warns while a branch bundle is current;
  `update --from latest` restores an attested main build.

**What lands on the seat.** Each install adds a stamped daemon *and* its
matching client, plus the updater from the bundle:

```
bin/builds/<sha>/proxd             the daemon
bin/builds/<sha>/proxenos-approval the approval helper, Touch ID and YubiKey (macOS; gortyn/phase-6, 7)
bin/builds/<sha>/proxenos-factor   the YubiKey approval helper (Linux; gortyn/phase-7)
bin/builds/<sha>/firecracker       the pinned VMM (Linux bundles since 2026-10-01)
bin/proxd-<sha> -> builds/<sha>/proxd
bin/proxd-<sha>.origin             provenance sidecar (origin, attested, run/branch/sha)
bin/proxenos-test-client-<sha>     the client for THAT daemon
bin/current -> proxd-<sha>         what the service runs
bin/test-client -> …-<sha>         moves with `current`, never ahead of it
bin/selfhost                       the updater, refreshed from the bundle
```

Each build has its own directory because proxd finds `proxenos-approval`
beside its own RESOLVED executable (resolved once at startup), so a rollback
can never pair one build's daemon with another's helper — and the helper's
file name stays exactly `proxenos-approval`, the name the Touch ID sheet shows
("proxenos-approval is trying to …"). Installs from before gortyn/6.1 are flat
`bin/proxd-<sha>` files; both shapes coexist, roll back and prune alike. On
macOS the seat signs the helper with the same `PROXD_SIGN_ID` as proxd,
`--identifier proxenos-approval`, no entitlements, and
`check-approval-helper-macos.sh` refuses anything else. On Linux the helper is
`proxenos-factor`, in the same place for the same reason: a Linux bundle must
carry it (`package-proxd-bundle.sh` refuses one without), and a source build
makes it in its own cargo step, so a host without pcsc-lite's development
files still installs a daemon, with a warning that this build has no YubiKey
approval. `status` shows whether the running build has a helper and whether a
factor is enrolled.

```

(gortyn/2.2 follow-up: the bundle now carries a THIRD binary, `proxenos-ssh` —
the OpenSSH ProxyCommand/KnownHostsCommand client. selfhost stages only `proxd` +
`proxenos-test-client` today; a bundle carrying `proxenos-ssh` installs cleanly and
the extra binary is simply not staged. Staging it beside `bin/` as
`proxenos-ssh-<sha>` + a `ssh-client` symlink that moves with `current`, AND
teaching `proxenos-ssh enable` to retain that invoked symlink instead of resolving
it on Unix to the versioned binary, so the generated hook names a stable path, is
the recorded follow-up. The retained path must be the ABSOLUTIZED invocation
path, never raw `argv[0]`: `enable` canonicalizes today precisely so the hook
survives a moved cwd, and a relative invocation retained verbatim would write a
hook that only works from the directory it was run in.)
```

**The micro-VM tier on a Linux seat.** A Linux bundle's `proxd` embeds the
Firecracker guest built from the same commit, and the bundle carries the
pinned `firecracker` VMM beside it (both since 2026-10-01; older bundles have
an empty guest and no VMM). `proxd` unpacks the guest into
`$STATE_DIR/firecracker-guest/` at startup. selfhost stages the VMM in the
build's own directory, as `bin/builds/<sha>/firecracker`, the way it stages
the approval helper.

`proxd` finds it as the `firecracker` beside its resolved executable
(`bin/builds/<sha>/`), after `PROXENOS_FIRECRACKER_BINARY` and
`$STATE_DIR/config.toml` `firecracker_binary`, which still win if set. So a
rollback brings back the VMM its daemon was pinned against, and `prune`
retires it with its daemon. A flat install from before the build directories
kept it as `bin/firecracker-<sha>` with a `bin/firecracker` alias that moves
with `current`; selfhost still maintains that alias for such a build, and a
daemon in `builds/<sha>/` never reads it. The seat's one remaining
prerequisite is read-write `/dev/kvm` for its user.

`journalctl --user -u proxenos-dogfood | grep 'micro-VM'` shows `tier
OFFERED` or the first unmet prerequisite (the binary is probed before the
embedded guest).

The `.origin` sidecar is written on **every** install (so absence means
exactly "pre-sidecar install") and is what `status` and `promote` read to
show — and warn about — an unattested branch build. It retires with its
binary at prune.

`test-client` moving with `current` is load-bearing: `register_backend` and the
alias commands talk to the running daemon's state, so a rollback that left a
newer client behind would have them disagree. `bin/selfhost` is what makes the
checkout disposable — it is refreshed only after a new daemon proves healthy,
since it is also the script that performs a rollback. On a seat with no
checkout, that is the command to run:

```
~/.proxenos/selfhost/bin/selfhost update --from latest
```

**`update`** builds the current tree (with the empty-guest-image hatch by default —
inference-routing-only, so the slow guest build is skipped, exactly as macOS CI does;
**on Linux that default does not boot** — set `SELFHOST_BASE_IMAGE`, see below), copies + signs
a stamped `proxd-<sha>`,
**smoke-tests it in isolation** (a throwaway port + temp state + the default
credential backend with its doctor skipped, so no keychain call:
boot, `GET /v1/models`, expect 200 — no inference cost, no collision with the
running daemon), then repoints `current` and restarts. It **verifies** the live
daemon on `:8645/healthz`, waiting up to 120 s because proxd answers only after
it has verified the whole audit chain (16 s for 1.25 M entries on an M5 Max,
2026-10-05), and says every 5 s what the daemon last logged; if the new build is
not healthy by then it shows the daemon's last 20 log lines and **auto-rolls
back** to the prior binary. `install` and `rollback` wait the same way. After a
successful update, `current != lkg` (you're running an unproven build) until you
`promote`.

**LKG / rollback semantics:** a fresh `update` leaves `current` ahead of `lkg`.
`promote` moves `lkg` up to the running build once you trust it. `rollback` always
lands on the last promoted-good. `status` warns whenever you're on an unpromoted
build, no backend is registered, or a registered backend is not reachable.

A build refuses a `config.toml` with a setting that it does not know, and does
not start. So before a `rollback` to a build from before `http_listen_require_key`,
take that line out of `state/config.toml`.

## Sandbox-capable mode (launching agents)

By default the dogfood daemon is **routing-only**: `build()` uses the empty-guest-image
hatch (both `PROXENOS_PREBUILT_*_IMAGE` → an empty placeholder), so `proxd` embeds no
rootfs and `sandbox create` fails. That's right for the offload tooling — which only
needs inference routing — and it keeps the build a fast plain Rust compile.

> **On Linux the hatch is not optional-but-degraded, it is fatal.** `main.rs` calls
> `proxenos_sandbox::unpack_if_needed` **unconditionally at boot** on Linux, and that
> function hard-errors on an empty archive (`embedded base-image archive is empty --
> build.rs may have skipped the rootfs build`). The macOS and Windows guest-image
> unpackers are conditional; the Linux one is not. So a hatch-built `proxd` fails
> `smoke` on Linux and `install`/`update` abort — **`SELFHOST_BASE_IMAGE` is REQUIRED
> on Linux, even for a routing-only daemon.** (Seen on Odin 2026-06-27 and again on
> frigg 2026-07-26; each costs a full build cycle before the failure surfaces.)

To dogfood the **real product** — launching agents in sandboxes — a Linux seat needs a
`proxd` with the Firecracker guest in it. A bundle (`--from latest`) carries the guest and
the VMM. A build from source takes the guest from its environment, beside the base image
that `proxd` needs to start:

```
SELFHOST_BASE_IMAGE=/abs/path/to/proxenos-base-image.tar.zst \
PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE=/abs/path/to/proxenos-firecracker-guest.tar.zst \
  tools/selfhost/selfhost install        # (or update)
```

- **The base image alone gives no sandbox on Linux:** every sandbox there is a micro-VM
  ([ADR 0039](../../docs/decisions/0039-every-sandbox-is-a-virtual-machine.md)). A source build
  also needs a `firecracker` binary (`PROXENOS_FIRECRACKER_BINARY`, `firecracker_binary` in
  `config.toml`, or `PATH`) and `/dev/kvm`. The guest comes from
  `assets/firecracker-guest/build.sh`.
- **`SELFHOST_BASE_IMAGE`** (Linux) and **`SELFHOST_MACOS_GUEST_IMAGE`** (macOS/AVF) are
  independent — pin only the one for your host. On macOS both are genuinely optional
  (leave the guest knob unset and the daemon stays routing-only); on Linux the base
  image is a boot prerequisite, per the note above.
- **Where to get one without a rebuild:** any prior `cargo build -p proxenos-sandbox`
  on that host already produced one at
  `target/<profile>/build/proxenos-sandbox-*/out/proxenos-base-image.tar.zst` — copy it
  somewhere outside `target/` (`~/.cache/…`) and pin that. Check the size first: a tree
  whose last build used the hatch has a **0-byte** artifact in that path.
- **Footgun:** the image must live **outside** the repo `target/` tree. build.rs's
  `copy_prebuilt` copies the source onto `OUT_DIR/<artifact>`, so a same-tree source
  aliases the destination and is **truncated to 0 bytes** → an empty (broken) embedded
  image. selfhost refuses a `target/`-tree path; stage a copy elsewhere and verify it
  with `zstd -t`.
- **Tradeoffs:** the stamped `proxd` grows from ~28 MB to ~123 MB (it now carries the
  embedded rootfs), so `SELFHOST_KEEP=5` keeps ~0.6 GB of stamped copies; lower `KEEP`
  if that's tight. The build is a fast **copy** of the staged image (no podman rebuild).
- **Verification:** the isolated `smoke` only boots the daemon and checks `/v1/models`,
  so it can **not** see sandbox capability — that's provable only by an actual agent
  launch (`recipe launch …`). Don't run the live sandbox test suite while the daemon is
  actively launching agents (rootless user-manager contention).

## Backends (`SELFHOST_BACKENDS`)

`install` registers the backends named in **`SELFHOST_BACKENDS`**: a newline-separated
list where each line is a full `proxenos-test-client backend register` argument string
(one backend per line). Unset, it registers **nothing** and warns — which engine a seat
runs is a per-seat fact (oMLX is macOS-only; the Linux seats run llama.cpp or vLLM), so
there is no default. selfhost is **kind-agnostic** — it never parses `--kind` — so future
engines (Lemonade, vLLM, …) work with no selfhost change once their daemon adapters
land. Registration is idempotent (keyed on the `--endpoint` URL).

```
# The macOS offload default (local oMLX, keyless):
SELFHOST_BACKENDS='--kind mlx --paging-policy demand-paged --endpoint http://127.0.0.1:8000/v1 --concurrency-budget 4 --concurrency-profile concurrent-ok' \
  tools/selfhost/selfhost install

# LM Studio (local) + LAN oMLX, on one install:
SELFHOST_BACKENDS='--kind lm-studio --paging-policy demand-paged --endpoint http://127.0.0.1:1234/v1 --concurrency-budget 4 --concurrency-profile concurrent-ok
--kind mlx --paging-policy demand-paged --endpoint http://192.0.2.34:8000/v1 --concurrency-budget 4 --concurrency-profile concurrent-ok' \
  tools/selfhost/selfhost install
```

For full flag coverage (model filters, sovereignty, hosted credentials, …) register by
hand with `proxenos-test-client backend register` — selfhost's list is just a convenience
wrapper over the same command. Registrations persist in `state/store.db`, so `update`
never re-registers and an existing seat keeps what it has. `status` lists every
registered backend with the daemon's own reachability for it (`backend list`). After install/update selfhost also **asserts** the
auto-seeded `claude-code` recipe is present (a warning if not); it does **not** register
recipes or enroll credentials — the interactive-broker variant + its `sk-ant-api` key
stay manual runtime steps.

## Control-plane app (UI)

> **macOS only.** `app`/`app-stop` build a macOS `.app` bundle. On Linux the
> control-plane app builds via the `proxenos-build` distrobox (the webkit2gtk
> toolchain — see [`docs/architecture/linux-packaging.md`](../../docs/architecture/linux-packaging.md));
> point **Settings → State directory** at `~/.proxenos/selfhost/state` so a
> hand-launched app connects to this daemon.

`selfhost app` builds the Tauri control-plane app and launches it **wired to this
daemon**, so it connects automatically — no manual Settings step. It:

1. builds a macOS **`.app` bundle** via `tauri build --bundles app` — a prod
   build (which embeds the frontend `app/dist`, so it runs with no vite dev
   server) packaged as a real bundle so the dock and app-switcher show the
   **symbolon** icon. (A bare `cargo build` gives both a blank window — *dev*
   mode bakes in the dev-server URL — and a generic executable icon.)
2. copies the bundle out of `target/` to `~/.proxenos/selfhost/bin/Proxenos.app`
   (churn-safe) and launches its **inner** executable with
   `PROXENOS_STATE_DIR=~/.proxenos/selfhost/state` (which `open` can't pass, while
   macOS still sources the dock icon from the enclosing bundle) so its socket
   discovery points at this daemon;
3. records the build sha (`app.sha`) and pid (`app.pid`); re-running `app`
   replaces the running instance, so it doubles as "resync the UI".

The app is an **on-demand GUI**, not a KeepAlive daemon — it's launched when you
ask, not at login. **In-sync updates:** if the app is running when you
`selfhost update`, the daemon update also rebuilds + relaunches the app so the two
stay on the same tree; if it's not running, `update` stays fast and the next
`selfhost app` picks up the current code. `status` shows the app's run state +
build sha; `app-stop` stops it; `uninstall` stops it too.

The connection relies on a small, additive app change: `resolve_socket_path` falls
back to `PROXENOS_STATE_DIR` before the per-OS default (an explicit Settings
override still wins; an unset env var leaves the shipped app unchanged). Without
the env wiring you can still connect any app by setting **Settings → State
directory** to `~/.proxenos/selfhost/state` and "Apply & reconnect" (persists in
localStorage).

## Prerequisites

- **macOS:** a **stable signing identity** in the keychain (default the
  company's `Developer ID Application: Proxenos Systems PBC`; override with
  `PROXD_SIGN_ID`, or `-` for ad-hoc, accepting per-rebuild keychain re-prompts;
  a non-empty value always wins, and an empty one counts as unset). A Mac that
  holds another identity, or none, fails at the sign step before anything is
  swapped: import the identity or name one it holds. Two valid company Developer
  ID certificates in one keychain (an overlapping renewal) match the name twice;
  codesign is documented to refuse such a name as ambiguous (not measured here),
  so name one by its SHA-1. The first boot triggers **one** "Always Allow"
  prompt; thereafter the stable signature is recognized silently. A change of
  identity (a seat moving from another Developer ID to this default) can prompt
  once more (one such prompt was seen on one Mac, by the operator's account), on
  the first boot under the new one. Approve that prompt outside `selfhost
  update`, whose 120 s health wait can roll the update back while it is open:
  boot the new proxd once in the foreground first, as the release-readiness
  runbook does
  ([`docs/prds/release-readiness/README.md`](../../docs/prds/release-readiness/README.md),
  W2 step 7). The approval helper keeps its identifier, `proxenos-approval`, and
  its existing enrollment read `ready` after such a change, measured on one Mac.
  **Linux:** a running systemd `--user` manager (the default on a logged-in
  desktop session); `loginctl enable-linger $USER` if you want it up before
  login. No signing.
- **A running inference engine, registered as a backend,** for inference to actually
  route (see [Backends](#backends-selfhost_backends)). The daemon and endpoint serve
  `/v1/models` and `/healthz` even while it is down.

## Aliases

Route aliases live in `state/store.db` and survive updates. After install, point
the curated `local/*` aliases at your models exactly as in
[`tools/offload/README.md`](../offload/README.md):

```
target/release/proxenos-test-client --state-dir ~/.proxenos/selfhost/state \
  route-alias set local/draft --model <model-id>
```

`selfhost status` lists the routable models/aliases the endpoint currently serves.

The endpoint asks for a key. To see it, for an app that uses the endpoint:

```
~/.proxenos/selfhost/bin/current http-key --state-dir ~/.proxenos/selfhost/state
```

## Env overrides

| Var | Default | Meaning |
|---|---|---|
| `SELFHOST_HOME` | `~/.proxenos/selfhost` | Root for `bin/`, `state/`, `logs/` |
| `PROXD_SIGN_ID` | the company Developer ID | Code-signing identity, **macOS only** (`-` = ad-hoc; ignored on Linux) |
| `SELFHOST_PROFILE` | `release` | `release` or `debug` (debug compiles faster) |
| `SELFHOST_HTTP_LISTEN` | `127.0.0.1:8645` | Host endpoint address (written to `config.toml`) |
| `SELFHOST_SMOKE_PORT` | `8646` | Throwaway port for the isolated smoke boot |
| `SELFHOST_KEEP` | `5` | Stamped binaries to keep (plus current/lkg) |
| `SELFHOST_ARTIFACT` | _(unset)_ | Env twin of `--from <path>` (a bundle tarball on disk) |
| `SELFHOST_ARTIFACT_REF` | _(unset)_ | Env twin of `--from` for the fetched forms (`latest`, a tag, `run:`, `branch:`) |
| `SELFHOST_ARTIFACT_TAG` | _(unset)_ | Env twin of `--tag` (names the release a local file came from) |
| `SELFHOST_GH_REPO` | `proxenos-systems/proxenos` | Repo to fetch bundles + verify provenance against |
| `SELFHOST_ALLOW_UNATTESTED` | `0` | `1` accepts a bundle **you built yourself** with no attestation. Does NOT cover branch bundles — their ack is `--accept-unattested`, flag-only by design (no env twin). |
| `SELFHOST_ALLOW_DOWNGRADE` | `0` | `1` accepts an attested bundle whose commit is OLDER than the running build. A `behind` compare result is refused otherwise, including for a path or tag. A `diverged` result warns and installs; a failed comparison also warns and installs. `selfhost rollback` is the usual way back. |
| `SELFHOST_BASE_IMAGE` | _(unset)_ | Real Linux base image, which `proxd` needs to start on Linux. Gives no sandbox by itself ("Sandbox-capable mode"). Must live outside `target/`. |
| `SELFHOST_MACOS_GUEST_IMAGE` | _(unset)_ | Real macOS/AVF guest image → sandbox-capable on macOS (unset = routing-only). |
| `SELFHOST_BACKENDS` | _(unset)_ | Newline-separated `backend register` arg-strings, one backend/line, kind-agnostic (unset = none registered). |
