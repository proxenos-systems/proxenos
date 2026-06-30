# Proxenos

In Ancient Greece, a *proxenos* (πρόξενος) was a citizen of one city who hosted and
vouched for travelers from another — a trusted broker who belonged to neither side. The
role was, in many cities, hereditary; [Creanza's 2024 study in the *Journal of Economic
History*](https://doi.org/10.1017/S0022050723000505) argues it materially expanded
inter-polis trade by lowering the cost of trust.

**Proxenos is that broker for AI coding agents** — a local daemon that sandboxes every
agent and stands between it and everything it reaches: your credentials, your models
(local and hosted), the network. The agent gets no ambient access; it works only with
what the daemon deliberately grants, mediates, and records. A proxenos is trusted by both
parties and belongs to neither; the platform's first commitment is that the daemon is
structurally that.

## What it is

Point a coding harness — Claude Code today; any OpenAI-compatible client by design — at
Proxenos, and the daemon stands between it and everything it needs:

- **It runs the harness inside an OS-enforced sandbox** (an OCI container on Linux via
  `libcontainer`/youki; an Apple Virtualization Framework VM on macOS — Apple Silicon
  only). A single per-sandbox daemon channel — a bind-mounted Unix socket on Linux, a
  vsock listener on macOS — is the harness's only outbound surface: no ambient network,
  filesystem, keychain, or environment access.
- **It brokers credentials.** API keys are enrolled into the OS keychain and attached
  daemon-side at dispatch — never present in the guest. Provider *subscriptions* can't be
  brokered that way (their terms restrict it), so the common alternative is to mount your
  own credential into the sandbox — a deliberate, interactive choice, not ambient access.
- **It exposes every backend through one OpenAI-compatible endpoint** and routes each
  request by policy across local pools (oMLX on Apple Silicon, LM Studio on any
  platform) and hosted providers (Anthropic, OpenRouter) — balancing capability,
  latency, and cost.
- **It records every consequential action** in a hash-chained, tamper-evident audit log.

On macOS and Linux, a desktop control-plane app makes a node turnkey: install it and the
daemon comes up as a per-user login item, with panes for onboarding, status, pools,
routing, credentials, recipes, and an attached terminal.

That is the whole of v1.0 — a single-machine **harness broker / control plane**. It is
deliberately *not* an agent framework, an inference engine, or a cloud service: it is the
trusted layer underneath whatever harness and whatever models you already use.

## Architecture at a glance

```mermaid
flowchart TB
    app["Control-plane app / CLI<br/>(ordinary IPC client, no authority)"]

    subgraph host["Your machine"]
        subgraph sandbox["Sandbox: untrusted harness (container on Linux, VM on macOS)"]
            harness["Coding harness<br/>(e.g. Claude Code)"]
        end

        subgraph daemon["proxd: the trusted broker"]
            endpoint["Inference endpoint<br/>(OpenAI-compatible)"]
            caps["Capability engine"]
            router["Routing engine"]
            broker["Credential broker"]
            egress["Egress proxy<br/>(HTTPS CONNECT)"]
            audit[("Hash-chained audit log")]
        end

        keychain[("OS keychain")]
    end

    local["Local models<br/>(oMLX / LM Studio)"]
    hosted["Hosted providers<br/>(Anthropic, OpenRouter)"]
    net["Allowed internet hosts"]

    app -->|"control IPC (capability-checked)"| caps
    harness -->|"inference, per-sandbox channel"| endpoint
    harness -->|"network: no other way out"| egress
    endpoint --> caps
    caps --> router
    caps -.->|"records what authorized each op"| audit
    router -->|"local"| local
    router -->|"hosted"| hosted
    broker <--> keychain
    broker -.->|"key attached at dispatch, never in the sandbox"| router
    egress -->|"checked per host"| net
```

The harness is the only untrusted component, and it can reach the outside world *only*
through `proxd` — inference over a per-sandbox channel, network only through the egress
proxy. Brokered secrets stay in the OS keychain, attached to backend calls at dispatch and
never inside the sandbox; provider subscriptions, which can't be brokered, are instead
mounted into the guest as your own credential. Every consequential action is
capability-checked and written to the audit log. The control-plane app is just another IPC client with no authority of its
own.

## What makes it different

These are structural commitments — properties enforced by the architecture, not
guidelines the code tries to honor.

1. **Credentials are brokered, not ambient.** Enrolled API keys live in the OS keychain —
   never baked into the sandbox image, OCI spec, or command line — and on the brokered
   inference path the key is attached daemon-side at the backend boundary, never entering
   the guest; custody is preventive, not a scan-for-leaks. The common other case is
   provider *subscriptions*: their terms restrict token brokering, so the supported
   pattern is mounting your own credential into the sandbox — a deliberate, interactive
   choice, not ambient access. (A provider-sanctioned flow that brokered subscriptions out
   of the guest too would be better; that needs the provider's blessing.)
2. **Sandboxed by default.** Harnesses are untrusted code and run contained from the
   first launch (`libcontainer` on Linux, AVF VMs on macOS) — containment is the
   defense, not a hardening toggle.
3. **Capability-based security is the keystone.** Every consequential operation is
   mediated by an unforgeable, attenuable capability (Principle 16). The check is
   impossible to forget: the proof-of-authorization token (`CapabilityCheckPass`) has no
   public constructor, enforced by a compile-time test. The audit log records not just
   what happened but what authorized it.
4. **The audit log is tamper-evident.** Each entry is a typed event hash-chained to the
   last; the record is exportable, not a walled garden.
5. **Harness-neutral, multi-backend, cost-aware.** No code path assumes a particular
   harness (Principle 17); new harnesses are configuration, not code. New inference
   backends are adapters behind one trait. Routing treats dollars and latency as
   first-class constraints, not afterthoughts.
6. **Local-first and private.** The control plane speaks only over Unix-domain sockets —
   there is no TCP control listener, which makes the whole class of
   browser-hijacks-your-localhost-daemon attacks structurally impossible. The inference
   endpoint adds at most a loopback-only, Origin/Host-guarded HTTP listener — off by
   default from source, on by default in the packaged app, where the Origin/Host guard
   (not its on/off state) is the protection and Settings exposes the switch. Secrets live
   in the OS keychain. It runs on your machine.

## Status

Proxenos is **v1.0 feature-complete** and proven end-to-end on both sandbox backends
(Linux containers, and macOS VMs on Apple Silicon), including a real harness running real
inference through the brokered endpoint. Per [SemVer](https://semver.org/) it is **pre-1.0 (`0.x`)** — the
IPC and on-disk surfaces are still allowed to change, which is exactly what `0.y.z`
signals — and it is hardening toward a tagged public release. See
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md) for the
remaining gate.

## Getting started

**On macOS and Linux**, the control-plane app is the turnkey experience — but there's no
published build yet (no tagged release, Homebrew Cask, or AppImage download; those land at
the public-release gate). Until then, build it from source — the
[DMG](scripts/build-app-dmg-macos.sh) on macOS, the
[AppImage](scripts/build-app-appimage-linux.sh) on Linux (in a toolbox/distrobox on an
immutable host) — then complete the short onboarding (optionally enroll a hosted-provider
key and/or point it at a local engine — LM Studio on Linux, oMLX/LM Studio on macOS) and
launch a harness. See [`docs/architecture/app.md`](docs/architecture/app.md),
[`docs/architecture/linux-packaging.md`](docs/architecture/linux-packaging.md), and
[`app/README.md`](app/README.md).

**From source**, build the workspace (see below) and run `proxd`. For a source build the
operator surface is the `proxenos-test-client` CLI (`recipe launch …`): the seeded Claude
Code recipe needs no routing setup (its alias resolves to your best available pool), though
launching it end-to-end is a few steps. See
[`docs/architecture/harness-recipes.md`](docs/architecture/harness-recipes.md) for the
enroll / register / launch commands, and the other deep-dives under
[`docs/architecture/`](docs/architecture/) for credentials, backends, and routing.

## Building from source

`cargo build --workspace` works once three build-time system packages are present:

- **`protoc`** — protobuf compiler, for the `proxenos-proto` build script.
- **`libz3`** — the Z3 solver, linked by `proxenos-prover` (the bundled-solver feature is
  deliberately off).
- **`libdbus-1` + `pkg-config`** — for the `proxenos-credentials` keyring backend on
  Linux. (Not needed on macOS; the keyring uses the `Security` framework directly.)

| Distro | Install command |
| --- | --- |
| Debian / Ubuntu | `sudo apt install protobuf-compiler libz3-dev libdbus-1-dev pkg-config` |
| Fedora | `sudo dnf install protobuf-compiler z3-devel dbus-devel pkgconf-pkg-config` |
| Arch / Manjaro | `sudo pacman -S protobuf z3 dbus pkgconf` |
| openSUSE | `sudo zypper install protobuf-devel libz3-devel dbus-1-devel pkg-config` |
| Alpine | `sudo apk add protoc z3-dev dbus-dev pkgconf` |
| macOS | `brew install protobuf z3` |

### rpm-ostree (Aurora, Bluefin, Bazzite, Silverblue, Kinoite)

Atomic Fedora variants don't expose `dnf` on the host filesystem. Use Homebrew and point
`pkg-config` at the brew prefix:

```sh
brew install protobuf z3 dbus
export PKG_CONFIG_PATH=/home/linuxbrew/.linuxbrew/opt/dbus/lib/pkgconfig
cargo build --workspace
```

The `rpm-ostree install dbus-devel pkgconf-pkg-config z3-devel` route also works but
overlays packages onto the base image and requires a reboot — overkill for build deps.
See [`docs/architecture/credentials.md`](docs/architecture/credentials.md) "Verified on
Linux" for the broader Aurora/KDE Plasma setup notes.

### The acceptance gate

Every commit must leave the gate green — `fmt`, `clippy`, the `cargo-nextest` test run,
doctests, and a clean `cargo doc`. Run it with [`scripts/gate.sh`](scripts/gate.sh)
(`scripts/gate.sh fast` for the inner loop).

## The control-plane app

v1.0 ships a desktop **control-plane app** ([`app/`](app/) — the `proxenos-app` Tauri
core + a Svelte 5 frontend) on **macOS and Linux** (the Tauri half is behind an
OFF-by-default `desktop` cargo feature; v1.0/phase-10 brought up Linux). It is an ordinary
daemon IPC client carrying no authority of its own. The daemon (`proxd`) ships inside the
app artifact and the app manages it as a per-user login item — a launchd LaunchAgent on
macOS, a `systemctl --user` service on Linux — so installing the app brings up the node.
Distribution is, by design, a signed + notarized **DMG** (macOS) and a self-contained
**AppImage** (Linux — the sole Linux vehicle; Flatpak is a structural non-goal because its
bubblewrap sandbox can't host `proxd`'s rootless youki containers), both with in-app
updates (`tauri-plugin-updater`) over one signed endpoint — wired up in `release.yml` but
not yet published; until the public-release gate, build locally with the scripts below.

- Dev loop + frontend conventions: [`app/README.md`](app/README.md).
- Architecture: [`docs/architecture/app.md`](docs/architecture/app.md); Linux packaging:
  [`docs/architecture/linux-packaging.md`](docs/architecture/linux-packaging.md).
- Build a DMG (macOS): [`scripts/build-app-dmg-macos.sh`](scripts/build-app-dmg-macos.sh)
  (ad-hoc by default; `SIGN_IDENTITY=… NOTARIZE=1` for a release build). See
  [`docs/build/updater.md`](docs/build/updater.md) and
  [`docs/build/clean-machine-acceptance.md`](docs/build/clean-machine-acceptance.md).
- Build an AppImage (Linux): [`scripts/build-app-appimage-linux.sh`](scripts/build-app-appimage-linux.sh)
  — on an immutable host, build it in a toolbox/distrobox (or CI) on the Ubuntu-22.04
  glibc floor; the resulting AppImage runs self-contained on same-or-newer-glibc distros.

## Roadmap

The v1.0 core is done; the near-term work broadens reach without changing the shape:

- **More local inference backends** — LM Studio shipped as the second local engine
  (v1.0/phase-9, the first to run on Linux); Lemonade/vLLM/Ollama next, so any
  machine's accelerator is a first-class pool.
- **The desktop app on Linux** — shipped (v1.0/phase-10): a self-contained AppImage with
  a systemd-user-service daemon lifecycle and the signed updater retained.
- **Thinking-model controls** — first-class handling of reasoning/non-reasoning modes
  through the endpoint and routing.
- **A networked mesh (v2)** — route inference across a fleet of your own machines, with
  the identity, capability, and audit story preserved across the wire.

## Project layout

A Rust workspace — the `proxd` daemon plus in-guest, CLI, and diagnostic binaries over
the subsystem library crates.

```
proxenos/
├── crates/
│   ├── proxenos-daemon/            # binary: the daemon process (proxd)
│   ├── proxenos-kernel/            # core: wires all subsystems together
│   │
│   ├── proxenos-identity/          # users, sessions, auth             (foundation)
│   ├── proxenos-capabilities/      # capability engine + policies      (foundation)
│   ├── proxenos-credentials/       # credential broker + resolver      (foundation)
│   ├── proxenos-sandbox/           # containers, VMs, egress, channels (foundation)
│   │
│   ├── proxenos-pools/             # pool registry                     (v1.0)
│   ├── proxenos-backends/          # backend adapters: oMLX + LM Studio + hosted (v1.0)
│   ├── proxenos-recipes/           # harness recipes                   (v1.0)
│   ├── proxenos-routing/           # routing engine + aliases          (v1.0)
│   ├── proxenos-endpoint/          # brokered inference endpoint       (v1.0)
│   │
│   ├── proxenos-store/             # sqlx pool, migrations (shared)
│   ├── proxenos-ipc/               # UDS/vsock IPC (shared)
│   ├── proxenos-proto/             # protobuf definitions (shared)
│   ├── proxenos-audit/             # hash-chained audit log (shared)
│   ├── proxenos-types/             # cross-phase identifiers (shared)
│   ├── proxenos-prover/            # z3-backed policy prover
│   │
│   ├── proxenos-agent-entrypoint/  # binary: in-sandbox PID-1
│   ├── proxenos-doctor/            # environment diagnostics
│   └── proxenos-test-client/       # CLI client: daemon test + operator surface
└── app/                            # control-plane app (macOS in v1.0)
    ├── src-tauri/                  # workspace member: proxenos-app (Tauri core)
    └── src/                        # Svelte 5 + TS frontend (Bun + Vite)
```

`proxenos-kernel` is the only crate that depends on all the subsystem crates; library
crates depend only on the shared crates and earlier-layer crates. No circular
dependencies.

## How it's built

- **Rust 2024**, MSRV `1.85`; async on `tokio`; SQLite via `sqlx` (runtime API, no
  compile-time query macros); `time` (never `chrono`).
- **Sandboxing:** `libcontainer` from youki (pinned `=0.6.0`) on Linux; Apple
  Virtualization Framework via the vendored `arcbox-vz` crate on macOS.
- **`unsafe` is disallowed** except in four crates that genuinely need it —
  `proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`, and `proxenos-hcs`
  (the Windows-only HCS / HvSocket FFI binding, `cfg(target_os="windows")`) — and every
  block there carries a `// SAFETY:` comment naming the invariant it upholds.

Contributor conventions, the normative invariants, and the full design rationale live in
[`CLAUDE.md`](CLAUDE.md), [`CONTRIBUTING.md`](CONTRIBUTING.md), and
[`docs/`](docs/). WebAssembly tool/component hosting is designed but deferred to a later
release (see [`docs/future/0017-wasm-component-host.md`](docs/future/0017-wasm-component-host.md)).

## Where to look

- [`docs/architecture/principles.md`](docs/architecture/principles.md) +
  [`amendments/`](docs/architecture/amendments/) — the canonical design principles and
  their refinements.
- [`docs/architecture/invariants.md`](docs/architecture/invariants.md) — the consolidated
  "do-not-break" normative rules.
- Per-subsystem deep-dives under [`docs/architecture/`](docs/architecture/) —
  identity, capabilities, credentials, sandboxing, network policy, pool registry,
  backends, harness recipes, routing, endpoint, app.
- [`docs/decisions/`](docs/decisions/) — Architectural Decision Records (ADR-0001…0010).
- [`docs/prds/v1.0/README.md`](docs/prds/v1.0/README.md) — the v1.0 product phase plan.
- [`docs/naming.md`](docs/naming.md) — the Proxenos naming story and spelling rules.
- [`docs/history/founding-readme.md`](docs/history/founding-readme.md) — the original
  founding sketch, preserved for provenance.

## License

Proxenos (this repository — the **core**) is licensed under the
[GNU Affero General Public License v3.0 only](./LICENSE) (`AGPL-3.0-only`). You may use,
modify, and self-host it freely, including commercially; AGPL's network-use clause means
that if you run a modified version as a network service, you must offer that service's
users the corresponding source of your version.

**Open core.** This repository is the open core. The mesh / root-of-trust control
plane lives here too, split at the zero-knowledge boundary: its base coordinator
(cert distribution, discovery, relay) is AGPL like the rest of the core, while its
multi-user / enterprise layer is a source-available, commercially-licensed `ee/`
tier (built in a later mesh phase) — see
[ADR 0010](./docs/decisions/0010-coordinator-open-closed.md).

**Commercial license.** Organizations that cannot meet AGPL's terms (e.g. embedding the
core in a proprietary product, or running a closed modified service) can obtain a
commercial license — see [`COMMERCIAL-LICENSE.md`](./COMMERCIAL-LICENSE.md).

**Contributing** requires signing the project CLA — see
[`CONTRIBUTING.md`](./CONTRIBUTING.md). Third-party components retain their own licenses —
see [`NOTICE`](./NOTICE).
