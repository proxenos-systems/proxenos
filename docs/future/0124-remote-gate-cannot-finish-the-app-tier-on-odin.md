# future/0124 — `remote-gate` cannot finish `gate.sh` on odin: the app-desktop tier needs `-devel` packages an atomic image does not layer

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Nothing today — the tier `remote-gate` exists to cover (fmt, clippy, nextest, doctests, doc) runs and passes, and CI builds the Linux app in frigg's containerized lane, not here. It is a READING hazard: `remote-gate` prints `GATE: FAILED (full)` on a green workspace, and its own wrapper still exits 0, so a session that checks only the exit status or only the last line draws the wrong conclusion in both directions.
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

## Why this is a reading hazard, not just a gap

Two failure modes compound:

- **`remote-gate`'s wrapper exits 0 even when the remote gate failed** — the
  same shape as the already-known "no `fleet.env` ⇒ error and exit 0" trap. A
  caller that checks `$?` sees success.
- **The last line says `GATE: FAILED (full)`** — a caller that reads only the
  tail sees a failure that is not theirs, and may go looking for it in a diff
  that touches no app file.

Reading the per-step lines is what tells them apart, and that is not written
down anywhere a session would find it.

## Options, none taken yet

- **Layer the `-devel` packages on odin** (`wayland-devel`, `gtk3-devel`,
  `webkit2gtk4.1-devel`, …). It would work, but it is precisely the
  `rpm-ostree` layering `tools/fleet/README.md` avoids, and it makes every
  image rebase a re-layering step.
- **Give `remote-gate` an app-tier opt-out** — a `FLEET_GATE_TIER`, or a
  `gate.sh` tier that runs the workspace steps only. This matches what the box
  is FOR: the privileged sandbox tests, which is why a Mac session reaches for
  it in the first place.
- **Make `remote-gate` propagate the remote gate's exit status**, independently
  of the tier question. The wrapper swallowing a real failure is the more
  dangerous half, and it is a one-line fix worth doing either way.
- **Run the app tier where CI runs it** — frigg's ubuntu-22.04 podman lane
  (`vars.LINUX_APP_RUNNER=frigg-ci`, live since PR #179) already builds the
  Linux app in a container that HAS the dev packages. `remote-gate` could
  declare the app tier out of scope and say so in its output.

Until one is chosen, a session running `remote-gate` should read the per-step
results and treat a failing `app (…)` step as environmental unless its own diff
touches `app/` or `crates/proxenos-app/`.
