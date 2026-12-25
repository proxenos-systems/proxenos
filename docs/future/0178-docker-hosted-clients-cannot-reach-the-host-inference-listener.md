# future/0178 — Docker-hosted clients cannot reach the host inference listener

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. A client installed natively on the same machine
> works; `docs/user/local-endpoint.md` says so and names this item.
> **Trigger:** the first operator who needs a containerised client. Open
> WebUI's Docker image is the likely one.
> **Related:** `docs/future/0021` (why the listener's key names no caller),
> Amendment 04 (Open WebUI as the answer for chat), `docs/user/local-endpoint.md`,
> `host_loopback_guard` in `crates/proxenos-endpoint/src/lib.rs`.

## What was observed

On 2026-10-01, on mac-dev with Docker Desktop (engine 29.8.1):

```
$ docker run --rm curlimages/curl:8.11.1 -s http://host.docker.internal:8645/v1/models
the loopback inference endpoint refuses a non-loopback Host header
HTTP 403
```

The connection itself got through: Docker Desktop delivers it on loopback, so
the accept-time `LoopbackOnly` filter passed it. The `Host` check refused it,
because the client addressed the host as `host.docker.internal`.

## Why it matters

Amendment 04's answer for chat is "install Open WebUI and configure it to point
at Proxenos". Open WebUI's documented install is a Docker image, and on a Mac
that install can't connect.

## Options (none chosen)

1. **Accept extra, operator-named `Host` values** (for example
   `host.docker.internal`). The `Origin` refusal still keeps browsers out, and
   the name isn't one an attacker's DNS controls. It costs a new `config.toml`
   key (the config surface is enumerated, so this is an invariant change), and
   the guard stops being one fixed rule.
2. **Run the client as a Proxenos sandbox.** A recipe that targets
   `proxenos://broker` gets the per-sandbox channel, with `sandbox:<id>`
   attribution and no listener change. It costs a recipe, plus a way to reach
   the client's web UI from the host browser; sandboxes take no inbound
   connections today.
3. **Leave it.** The native install works, and the guide documents it.
