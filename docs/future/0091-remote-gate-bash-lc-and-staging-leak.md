# future/0091 — `remote-gate`'s `bash -lc` reloads the login profile the toolchain env exists to replace, and a killed run leaks its staging tree

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** Nothing — fleet tooling only, never shipped. The gate runs
> correctly on the configured devbox;
> these are ways it could stop being reproducible on a differently-configured
> one, plus a disk leak on an abnormal exit.
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20), reading the staged-promotion change.
> **Owner:** founder

## 1 — the environment is decided twice

`FLEET_TOOLCHAIN_ENV` exists so the remote command runs under an explicit,
version-pinned toolchain rather than whatever the login shell happens to put on
`PATH`. The remote invocation is:

```
ssh -tt HOST "cd STAGE; TOOLCHAIN exec bash -lc PROMOTE_AND_GATE"
```

`bash -l` reads the login profile, so `~/.bash_profile` / `~/.profile` /
`/etc/profile.d/*` run AFTER the toolchain env has been applied and can prepend
to `PATH` — silently selecting a different `cargo` than the one that was pinned.
On odin they do not, which is why this has never bitten; on a devbox with a
`rustup` shim ahead of the pin, or a `mise`/`asdf` hook, the pin becomes
advisory.

The `-l` is there because the promote step needs a real shell with the profile's
`PATH` for `rsync`, `find` and `xargs`. The fix is to stop needing it: source the
toolchain env INSIDE the remote script, after the profile, rather than exporting
it around a login shell — or drop `-l` and set the handful of paths explicitly.

## 2 — a killed local process leaks the remote staging tree

Uploads land in `${FLEET_LINUX_DIR}.upload.<suffix>` and are promoted to the
stable tree under the lock. `cleanup_staged_upload` runs from an `EXIT` trap, so
an ordinary failure or Ctrl-C cleans up. A `kill -9` of the local `remote-gate`
(or a dropped laptop lid that kills the ssh with no local trap) leaves the
staging directory on the devbox forever. Each is a full source tree.

Options, cheapest first:

1. A sweep at the START of every run: remove `${FLEET_LINUX_DIR}.upload.*`
   directories older than, say, a day, before staging. Self-healing, no remote
   state, and it cannot race a concurrent run's fresh stage.
2. Have the remote side own the cleanup — stage into a directory whose removal
   is trapped in the remote script rather than the local one.

(1) is the obvious one and is a few lines.

## Not urgent

Neither affects gate CORRECTNESS on the configured fleet, which is why this is a
note rather than a patch. Item 1 becomes real the moment a second devbox joins;
item 2 becomes real the first time someone runs out of disk on odin and cannot
explain why.
