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
- **A networked mesh** — route inference across a fleet of your own machines, with the
  identity, capability, and audit story preserved across the wire. In progress as the
  second product generation, **Byzantion** — the next section.

## The mesh (Byzantion — in progress)

v1.0 is deliberately single-machine. The second generation — **Byzantion**, the mesh —
connects the machines you already own into one fleet: every daemon can reach every other
daemon over an encrypted transport, so that later phases can route inference from the
harness on your laptop to the GPU box in the other room with the same identity,
capability, and audit story intact.

The first phase of that track — the transport layer (`byzantion/phase-1`,
[PRD](docs/prds/byzantion/phase-1-mesh-transport.md)) — is merged and live-proven
through milestone 1.4; one milestone (the iOS Secure-Enclave root) remains before the
phase closes. Later phases add the coordinator (membership distribution and discovery),
cross-node attribution, and routing over the mesh. Everything sits behind an
**OFF-by-default `mesh` cargo feature**: the default build takes no iroh dependency, and
a mesh-enabled daemon starts its mesh half only when a `[mesh]` table is present in its
config file.

### What Proxenos builds on top of iroh

The transport substrate is [iroh](https://www.iroh.computer)
([ADR 0015](docs/decisions/0015-mesh-transport-iroh.md)): QUIC/TLS 1.3 sessions dialed
by Ed25519 `EndpointId` — the address *is* the public key — with hole-punching and relay
fallback. iroh authenticates *that you are talking to endpoint X*; it deliberately
imposes no membership, authorization, or trust-root model. That missing layer is exactly
what Proxenos builds — the parts that make a set of iroh endpoints *your* fleet:

- **A phone-rooted trust plane** (`proxenos-mesh-cert`). A P-256 root key — held in
  your phone's secure element in production — signs a `DeviceCert` per machine, binding
  that machine's transport `EndpointId`: only the phone-rooted chain makes an
  identity↔address binding authoritative (a future coordinator may *publish* a
  name→`EndpointId` map, but never signs one). Membership travels as a root-signed
  `SignedSnapshot` — certificates plus revocations under one signature, stamped with a
  monotonic epoch that consumers install only if greater — and validates into the
  `AuthorizedSet` every endpoint enforces. The certificate format is frozen
  (byzantion/1.2), and three keys are kept structurally distinct: the P-256 root, the
  Ed25519 transport identity, and a reserved capability-envelope key.
- **Symmetric admission, before any application byte** (`proxenos-ipc`). At iroh's
  `after_handshake`, a peer whose `EndpointId` is not in the validated, unrevoked
  `AuthorizedSet` is rejected before any application data flows — on *both* sides of
  every connection, dial-side included. The enforcement is structural: the seam's
  constructors require the admission hook, so a hookless mesh endpoint cannot be built.
- **Self-hosted, access-controlled relays.** Relay fallback never touches public relay
  infrastructure: production relays are self-hosted `iroh-relay` with the same
  membership enforced at the relay door, and a revoked peer's relay connection is
  proactively disconnected. The relay is content-blind — traffic is QUIC/TLS 1.3
  end-to-end between endpoints and the relay holds no session key — though, stated
  plainly, its operator does see connection metadata.
- **A daemon supervisor** (`proxenos-mesh`). Admission gates *new* connections; the
  `proxd` supervisor kills *existing* ones — on a membership-epoch advance, live
  connections whose peer left the set are torn down, in both directions. It also owns
  presence, because iroh does no liveness detection: an application-level keepalive
  drives an observation-based Up/Degraded/Gone presence machine, plus advisory path
  telemetry (`path_report`) on an append-only observability contract.
- **A reversible seam.** All of the above reaches iroh only through the `MeshTransport`
  trait; the daemon's existing framed IPC rides any implementation of it. The trait is
  ADR 0015's explicit hedge — if the transport bet fails, another substrate slots in
  behind the seam without touching the trust plane.

```mermaid
flowchart TB
    subgraph prox["Proxenos - the trust plane and the daemon"]
        phone["Phone root key<br/>P-256, secure element"]
        cert["DeviceCert<br/>binds a transport EndpointId"]
        snap["SignedSnapshot: epoch N<br/>certs + revocations, one root signature"]
        aset["AuthorizedSet"]
        hook["AdmissionHook<br/>symmetric: dialer AND acceptor"]
        sup["Mesh supervisor<br/>revocation teardown + keepalive/presence"]
        seam["MeshTransport seam<br/>transport-reversibility hedge"]
    end

    subgraph ir["iroh - the connectivity substrate"]
        ep["Endpoint<br/>Ed25519 EndpointId, QUIC/TLS 1.3, hole-punch"]
        relay["Self-hosted iroh-relay<br/>access-controlled fallback"]
    end

    phone -->|"signs"| cert
    cert -->|"gathered into"| snap
    snap -->|"install only if the epoch is greater"| aset
    aset -->|"admits new connections"| hook
    aset -->|"epoch advance sweeps existing ones"| sup
    aset -->|"membership at the relay door"| relay
    hook -->|"gates after_handshake"| seam
    sup --> seam
    seam --> ep
    ep <-->|"fallback when hole-punch fails"| relay
```

A connection's life, end to end — who does what:

```mermaid
sequenceDiagram
    participant A as proxd A - dialer
    participant R as Relay - self-hosted
    participant B as proxd B - acceptor

    Note over A,B: connect - iroh, relay-first for fast setup
    A->>R: dial B by EndpointId
    R->>B: QUIC handshake, relay-framed
    Note over A,B: admission - Proxenos, both sides, before any application byte
    B->>B: AdmissionHook: is A in the AuthorizedSet?
    A->>A: AdmissionHook: is B in the AuthorizedSet?
    Note over A,B: supervision - Proxenos owns presence, iroh does no liveness
    A->>B: keepalive ping/pong + path_report each interval
    Note over A,B: path upgrade - iroh hole-punches in the background
    A-->>B: the QUIC connection migrates relay to direct UDP
    Note over A,R: revocation - Proxenos: epoch N+1 omits B
    A-xB: supervisor tears down the live connection
    R--xB: relay proactively disconnects B
```

### Proven so far — and not

Per the repo's honest-close discipline, what is proven says on which hardware
(recorded 2026-07-04; the run-by-run detail is in the
[phase-1 PRD](docs/prds/byzantion/phase-1-mesh-transport.md) close texts):

- **Live-proven on a four-seat fleet:** an Apple-Silicon Mac on cellular CGNAT, two
  x86_64 Linux machines on one home LAN, and a Hetzner cloud seat with a public
  dual-stack address, all through the standing self-hosted relay
  (`fsn1.relay.proxenos.systems`). Dialing is relay-first with a hole-punch upgrade;
  the LAN and LAN↔cloud pairs then ran fully direct. A forced dual-stack UDP cut on
  the cloud seat pushed its live connections onto the relay in under 30 s with no
  connectivity loss, and they returned to direct after the cut lifted. The
  CGNAT↔public pair hole-punched in 10 s and stayed direct.
- **The relay tax, measured:** on the LAN pair, 5 ms round-trip direct vs 290 ms
  through the (geographically distant) relay — why hole-punching is the default path
  and the relay is the fallback.
- **Findings, recorded rather than hidden:** the CGNAT↔NAT pairs never achieved a
  direct path on the measured carrier pairing (the relay carried them correctly), and
  the fleet contained a single home NAT — hole-punching between two independent home
  NATs remains unmeasured.
- **Not yet proven:** no Windows fleet seat (mesh transport-key custody is not yet
  enforced there), and no run under the strict `Production` verifier policy — the
  remaining milestone's Secure-Enclave root is the first hardware-rooted evidence.

The normative rules live in
[`docs/architecture/invariants.md`](docs/architecture/invariants.md) ("Mesh coordinator
& device identity"); the decisions in ADRs 0010–0012 and 0014–0016 under
[`docs/decisions/`](docs/decisions/).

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
│   ├── proxenos-hcs/               # Windows HCS/HvSocket FFI binding  (v1.0, Windows)
│   ├── proxenos-hcs-helper/        # binary: LocalSystem HCS helper    (v1.0, Windows)
│   │
│   ├── proxenos-mesh-cert/         # phone-rooted DeviceCert + AuthorizedSet (byzantion)
│   ├── proxenos-mesh/              # mesh supervisor: presence + teardown    (byzantion)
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
└── app/                            # control-plane app (macOS + Linux)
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
- **Mesh transport (in progress):** iroh — QUIC/TLS 1.3, dial-by-`EndpointId` — behind
  an OFF-by-default `mesh` cargo feature; the default build takes no iroh dependency.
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
- [`docs/decisions/`](docs/decisions/) — Architectural Decision Records (ADR-0001…0016).
- [`docs/prds/v1.0/README.md`](docs/prds/v1.0/README.md) — the v1.0 product phase plan;
  [`docs/prds/byzantion/README.md`](docs/prds/byzantion/README.md) — the Byzantion
  (mesh) phase plan.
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
