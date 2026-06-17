# selfhost — a persistent, self-hosted Proxenos daemon for dogfooding

A small lifecycle tool (plus a Claude Code skill + slash-command) that stands up
a **separate, persistent** Proxenos daemon (`proxd`) and lets you **update** it to
the latest dev code with one command, keep a **Last-Known-Good** build, and
**rollback** instantly. It powers the in-repo offload tooling (`/draft-commit`,
`/draft-arena`, `/local-summarize`), which POST to proxd's HTTP endpoint at
`http://127.0.0.1:8645` and route to a local oMLX at `:8000`.

> macOS-only by design (the dev machine). No Linux/systemd support until needed.

## Why it's separate from the build tree

The dev/test build tree churns `target/debug/proxd` constantly: `cargo build`
relinks it, and the AVF/sandbox live-test harness `codesign --force`s it on every
run. A daemon running from there gets re-signed and relinked **out from under the
running process** (the likely cause of the offload listener silently dying mid-run).

So this daemon is a **fully separate artifact**:

- **Binary** lives in `~/.proxenos/selfhost/bin/` as a signed **copy** — `cargo build`,
  `cargo clean`, and the test harness never touch it.
- **State** lives in `~/.proxenos/selfhost/state/` (its own `config.toml`, `store.db`,
  audit log, and IPC socket) — survives binary updates.
- **Signed with a stable identity** (`Developer ID Application: …`, not ad-hoc),
  so the macOS keychain recognizes proxd across updates — one "Always Allow"
  becomes permanent.

The dev/test harness still ad-hoc-signs `target/debug/proxd` (a *different*
binary) and runs `--backend memory` with the host listener off, so there is **no**
collision on `:8645`, the IPC socket, or the keychain (`proxenos` vs
`proxenos-test` service names).

> **Do not** run this alongside the phase-8 *installed app*'s bundled proxd
> login-item — they'd collide on `:8645`, the socket, and the keychain. For active
> dev, this self-host daemon is the alternative to that. Run one or the other.

## Layout

```
~/.proxenos/selfhost/
  bin/
    proxd-<gitsha>[-dirty]   # signed, stamped copies (one per build)
    current -> proxd-<sha>   # the symlink the LaunchAgent runs
    lkg     -> proxd-<sha>   # last promoted-good
  state/                     # persistent: config.toml, store.db, audit, socket
    config.toml              # http_listen = "127.0.0.1:8645"
  logs/
    proxd.out.log
    proxd.err.log
```

> Namespaced under `~/.proxenos/selfhost/` so it never disturbs sibling files
> there (e.g. the phase-8 `updater.key`). `uninstall --purge` deletes only this
> subtree.

A LaunchAgent (`systems.proxenos.dogfood`) runs `current` at login with
`KeepAlive`. `update`/`rollback` just repoint the symlink and `kickstart -k` the
agent — the plist never changes.

## Commands

```
tools/selfhost/selfhost install      # one-time setup (or just run `update` once)
tools/selfhost/selfhost update       # build dev tree -> sign -> smoke -> swap -> restart -> verify
tools/selfhost/selfhost rollback     # current -> lkg, restart (instant recovery)
tools/selfhost/selfhost promote      # mark the running build as lkg
tools/selfhost/selfhost status       # sha's, daemon up?, :8645 + :8000, aliases
tools/selfhost/selfhost start|stop   # load / unload the LaunchAgent
tools/selfhost/selfhost logs [-f]    # tail proxd stderr
tools/selfhost/selfhost uninstall [--purge]
```

**`update`** builds the current tree with the empty-guest-image hatch (the daemon
only routes inference here — it never launches sandboxes — so the slow guest build
is skipped, exactly as macOS CI does), copies + signs a stamped `proxd-<sha>`,
**smoke-tests it in isolation** (a throwaway port + temp state + memory backend:
boot, `GET /v1/models`, expect 200 — no inference cost, no collision with the
running daemon), then repoints `current` and restarts. It **verifies** the live
daemon on `:8645/healthz`; if the new build is unhealthy it **auto-rolls back** to
the prior binary. After a successful update, `current != lkg` (you're running an
unproven build) until you `promote`.

**LKG / rollback semantics:** a fresh `update` leaves `current` ahead of `lkg`.
`promote` moves `lkg` up to the running build once you trust it. `rollback` always
lands on the last promoted-good. `status` warns whenever you're on an unpromoted
build or oMLX is down.

## Prerequisites

- A **stable signing identity** in the keychain. Defaults to `Developer ID
  Application: Dustin Douglas (9ZFZ9363G2)`; override with `PROXD_SIGN_ID` (or set
  it to `-` for ad-hoc, accepting per-rebuild keychain re-prompts).
- **oMLX running on `:8000`** for inference to actually route. `install` registers
  the oMLX backend once (persists in `state/store.db`); the daemon and endpoint
  serve `/v1/models` and `/healthz` even while oMLX is down.
- The first boot triggers **one** keychain "Always Allow" prompt (the daemon's
  keyring backend); thereafter the stable signature is recognized silently.

## Aliases

Route aliases live in `state/store.db` and survive updates. After install, point
the curated `local/*` aliases at your models exactly as in
[`tools/offload/README.md`](../offload/README.md):

```
target/release/proxenos-test-client --state-dir ~/.proxenos/selfhost/state \
  route-alias set local/draft --model <oMLX-model-id>
```

`selfhost status` lists the routable models/aliases the endpoint currently serves.

## Env overrides

| Var | Default | Meaning |
|---|---|---|
| `SELFHOST_HOME` | `~/.proxenos/selfhost` | Root for `bin/`, `state/`, `logs/` |
| `PROXD_SIGN_ID` | the stable Developer ID | Code-signing identity (`-` = ad-hoc) |
| `SELFHOST_PROFILE` | `release` | `release` or `debug` (debug compiles faster) |
| `SELFHOST_HTTP_LISTEN` | `127.0.0.1:8645` | Host endpoint address (written to `config.toml`) |
| `SELFHOST_OMLX_ENDPOINT` | `http://127.0.0.1:8000/v1` | oMLX backend to register / probe |
| `SELFHOST_SMOKE_PORT` | `8646` | Throwaway port for the isolated smoke boot |
| `SELFHOST_KEEP` | `5` | Stamped binaries to keep (plus current/lkg) |
