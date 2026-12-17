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

Point a coding harness at Proxenos — Claude Code, Pi, and OpenCode ship as seeded
recipes, and any Anthropic-native or OpenAI-compatible client works by design — and the
daemon stands between it and everything it needs:

- **It runs the harness inside an OS-enforced sandbox.** On Linux that is an OCI
  container (`libcontainer`/youki) or a Firecracker micro-VM — the seeded recipes
  request the virtualized (micro-VM) floor by default; on macOS an Apple
  Virtualization Framework VM (Apple Silicon only); on Windows a Hyper-V Linux micro-VM
  via the Host Compute Service. Per-sandbox daemon channels (control, network egress,
  inference) are the harness's only outbound surface: no ambient network, filesystem,
  keychain, or environment access.
- **It brokers credentials.** API keys are enrolled into the OS credential store (macOS
  Keychain, Linux Secret Service, Windows Credential Manager); on the brokered
  inference path the key is attached daemon-side at dispatch — never entering the
  guest. Provider *subscriptions* can't be brokered
  that way (their terms restrict it), so the common alternative is to mount your own
  credential into the sandbox — a deliberate, interactive choice, not ambient access.
- **It exposes every backend through one unified endpoint** speaking both API flavors —
  native Anthropic (`/v1/messages`) and OpenAI-compatible (`/v1/chat/completions`) — and
  routes each request by policy across local engines (oMLX on Apple Silicon, LM Studio
  on any platform, vLLM on CUDA-class GPU boxes) and hosted providers (Anthropic,
  OpenRouter) — balancing capability, latency, and cost. Hosted providers sit behind a
  fail-closed gate: no request reaches one without an explicit opt-in.
- **It routes across your fleet.** Over the Byzantion mesh, the harness sandboxed on
  your laptop can be served by the GPU box in the other room — with the identity,
  capability, and audit story preserved across the wire (see
  [The mesh](#the-mesh-byzantion)).
- **It audits authorization, routing, and lifecycle activity** in a hash-chained,
  tamper-evident log. Audit-write failure behavior is operation-specific; see
  [audit guarantees and limits](#audit-guarantees-and-limits).

On macOS and Linux, a desktop control-plane app makes a node turnkey: install it and the
daemon comes up as a per-user login item, with panes for onboarding, status, pools,
routing, credentials, recipes, an attached terminal, the fleet, and settings. On Windows
the daemon runs natively — per-user, never elevated, with the same sandbox, credential,
and mesh story — driven from the CLI; there is no Windows desktop app yet.

Proxenos is a **harness broker / control plane** — first for a single machine
(generation Α, "Argos", the v1.0 track), now extended across a fleet of your own
machines (generation Β, "Byzantion", the mesh). It is deliberately *not* an agent
framework, an inference engine, or a cloud service: it is the trusted layer underneath
whatever harness and whatever models you already use.

## Architecture at a glance

```mermaid
flowchart TB
    app["Control-plane app / CLI<br/>(ordinary IPC client, no authority)"]

    subgraph host["Your machine"]
        subgraph sandbox["Sandbox: untrusted harness<br/>(container or micro-VM on Linux, VM on macOS / Windows)"]
            harness["Coding harness<br/>(e.g. Claude Code)"]
        end

        subgraph daemon["proxd: the trusted broker"]
            endpoint["Inference endpoint<br/>(Anthropic + OpenAI flavors)"]
            caps["Capability engine"]
            router["Routing engine"]
            broker["Credential broker"]
            egress["Egress proxy<br/>(HTTPS CONNECT)"]
            audit[("Hash-chained audit log")]
        end

        keychain[("OS credential store")]
    end

    local["Local engines<br/>(oMLX / LM Studio / vLLM)"]
    hosted["Hosted providers<br/>(Anthropic, OpenRouter)"]
    fleet["Fleet peers<br/>(your other machines,<br/>over the Byzantion mesh)"]
    net["Allowed internet hosts"]

    app -->|"control IPC (capability-checked)"| caps
    harness -->|"inference, per-sandbox channel"| endpoint
    harness -->|"network: no other way out"| egress
    endpoint --> router
    caps -.->|"grants pre-issued at recipe launch"| sandbox
    caps -.->|"records what authorized each op"| audit
    router -->|"local"| local
    router -->|"hosted: fail-closed opt-in"| hosted
    router -->|"mesh: signed capability envelope"| fleet
    broker <--> keychain
    broker -.->|"key attached at dispatch, never in the sandbox"| router
    egress -->|"checked per host"| net
```

The harness is the only untrusted component, and it can reach the outside world *only*
through `proxd` — inference over a per-sandbox channel, network only through the egress
proxy. Enrolled secrets stay in the OS credential store; on the brokered inference path
the key is attached to the backend call at dispatch and never enters the sandbox;
provider subscriptions, which can't be brokered, are instead mounted into the guest as
your own credential. When a request is served by a
fleet peer, the peer attaches its *own* backend credential — no secret ever crosses the
wire. Consequential operations are capability-checked; audit coverage and persistence
limits are described [below](#audit-guarantees-and-limits). The control-plane app is
just another IPC client with no authority of its own.

## What makes it different

These are structural commitments — properties enforced by the architecture, not
guidelines the code tries to honor.

1. **Credentials are brokered, not ambient.** Enrolled API keys live in the OS
   credential store — never baked into the sandbox image, OCI spec, or command line —
   and on the brokered inference path the key is attached daemon-side at the backend
   boundary, never entering the guest; custody is preventive, not a scan-for-leaks. The
   common other case is provider *subscriptions*: their terms restrict token brokering
   (the broker structurally refuses to enroll subscription OAuth tokens), so the
   supported pattern is mounting your own credential into the sandbox — a deliberate,
   interactive choice, not ambient access. (A provider-sanctioned flow that brokered
   subscriptions out of the guest too would be better; that needs the provider's
   blessing.)
2. **Sandboxed by default — and the isolation tier is policy.** Harnesses are untrusted
   code and run contained from the first launch on all four backends (containers and
   Firecracker micro-VMs on Linux, AVF VMs on macOS, HCS Linux-UVMs on Windows) —
   containment is the defense, not a hardening toggle. On Linux the seeded recipes
   request the virtualized (micro-VM) floor; the tier itself is capability-mediated
   (a grant can make the VM floor mandatory for its holder), and a tier never moves
   silently in either direction — an unsupported request is a typed refusal, never a
   quiet downgrade.
3. **Capability-based security is the keystone.** Every consequential operation is
   mediated by an unforgeable, attenuable capability (Principle 16). The check is
   impossible to forget: the proof-of-authorization token (`CapabilityCheckPass`) has no
   public constructor, enforced by a compile-time test. Successful capability checks
   must be appended to the audit log before a proof token is returned. The same model
   crosses machines: per-principal authority reaches another seat only as a signed
   capability envelope, verified against phone-rooted membership and attributed on the
   serving seat's audit chain.
4. **The audit log is tamper-evident.** Each entry is a typed event hash-chained to the
   last; the record is exportable, not a walled garden. Chain validity does not prove
   that every operation or outcome was recorded; see the limits below.
5. **Harness-neutral, multi-backend, cost-aware.** No code path assumes a particular
   harness (Principle 17); new harnesses are configuration, not code — demonstrated when
   the Pi and OpenCode recipes landed with zero new mechanism: no schema, wire,
   capability, or migration changes, with a short setup script absorbing each harness's
   config quirk. New inference
   backends are adapters behind one trait (five today). Routing treats dollars and
   latency as first-class constraints, not afterthoughts — and it never widens to a
   hosted provider on its own: when nothing eligible remains it says exactly which
   filter eliminated each candidate rather than silently sending your prompt to the
   cloud.
6. **Local-first and private.** The control plane speaks only over local OS IPC —
   Unix-domain sockets, a named pipe on Windows — with no TCP control listener
   anywhere, which makes the whole class of
   browser-hijacks-your-localhost-daemon attacks structurally impossible. The inference
   endpoint adds at most a loopback-only, Origin/Host-guarded HTTP listener — off by
   default from source, on by default in the packaged app, where the Origin/Host guard
   (not its on/off state) is the protection and Settings exposes the switch. Secrets
   live in the OS credential store. The mesh, when you enable it, connects only machines
   your phone-held root key has signed into membership, over self-hosted,
   membership-enforced relays — no third-party rendezvous service in the path. It runs
   on your machines.

### Audit guarantees and limits

Audit failure behavior depends on the operation. A successful capability check requires
its audit append to succeed before returning a proof token; brokered credential
plaintext release likewise refuses on audit-append failure. Other emission paths,
including routing decisions and egress connection events, log append failures and
continue their existing allow/deny decision. A failed egress-specific event append does
not undo a successful audited capability check or prevent an otherwise allowed
connection; a denial remains a denial even if recording it fails.

The hash chain checks the integrity and linkage of persisted entries, not whether every
event was recorded. An event lost before persistence need not leave a sequence gap, and
an ERROR in operational logs is not a durable audit-loss marker. See the
[audit API](crates/proxenos-audit/src/lib.rs) for the two append paths.
[Reserved audit sequences](docs/future/0004-audit-sequence-reservation.md) and
[off-box attestation](docs/decisions/0033-off-box-audit-attestation.md) remain design
work, not a shipped guarantee of a complete compliance record.

## Status

Proxenos is two shipped generations deep:

- **Generation Α — Argos (the v1.0 track).** The single-machine broker is
  feature-complete, extended post-completion by the LM Studio backend, the Linux app +
  AppImage, the Pi + OpenCode harnesses, and the Windows-native sandbox. Every one of
  the four sandbox backends has a **recorded end-to-end flagship** on real hardware — a
  real Claude Code, sandboxed, running real inference through the brokered endpoint.
- **Generation Β — Byzantion (the mesh).** Phases 1–8 are closed: transport, fleet
  coordination, cross-machine identity, fleet-aware routing, discovery + the embedded
  coordinator, the fleet UI, the Windows seat, and the Firecracker micro-VM tier. Every
  phase closed on a recorded capstone run on real hardware — the mesh-trust capstones
  under the strict `Production` verifier policy with the durable phone Secure-Enclave
  root (phase 1's closing run minted that root as the first `Production` evidence;
  phase 8's capstone is the recorded Firecracker sandbox flagship). Billing
  (byzantion/phase-9) is a sketch.

Per [SemVer](https://semver.org/) it is **pre-1.0 (`0.x`)** — the IPC and on-disk
surfaces are still allowed to change, which is exactly what `0.y.z` signals; `1.0.0` is
deliberately reserved for the first external API-stability promise, not
feature-completeness (the convention and the full phase↔version table live in
[`docs/versioning.md`](docs/versioning.md)). The remaining gate to a tagged public
release — CI signing secrets, the go-public licensing items — is
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).

## Getting started

**On macOS and Linux**, the control-plane app is the turnkey experience — but there's no
published build yet (no tagged release, Homebrew Cask, or AppImage download; those land
at the public-release gate). Until then, build it from source — the
[DMG](scripts/build-app-dmg-macos.sh) on macOS, the
[AppImage](scripts/build-app-appimage-linux.sh) on Linux (in a toolbox/distrobox on an
immutable host, with the build dependencies below, `libpcsclite-dev` among them) — then
complete the short onboarding (optionally enroll a hosted-provider key and/or point it
at a local engine — LM Studio or vLLM on Linux,
oMLX/LM Studio on macOS) and launch a harness. See
[`docs/architecture/app.md`](docs/architecture/app.md),
[`docs/architecture/linux-packaging.md`](docs/architecture/linux-packaging.md), and
[`app/README.md`](app/README.md).

**From source**, build the workspace (see below) and run `proxd`. For a source build the
operator surface is the `proxenos-test-client` CLI (`recipe launch …`) and, for
fleet SSH, the `proxenos-ssh` ProxyCommand client (`proxenos-ssh enable`): the seeded
recipes (Claude Code, Pi, OpenCode) need no routing setup (their alias resolves to your
best available pool), though launching one end-to-end is a few steps. (Claude Code's
brokered flagship is recorded on all four sandbox backends; Pi and OpenCode are
live-validated on macOS, their Linux twin a named follow-up.) See
[`docs/architecture/harness-recipes.md`](docs/architecture/harness-recipes.md) for the
enroll / register / launch commands, and the other deep-dives under
[`docs/architecture/`](docs/architecture/) for credentials, backends, and routing.

**On Windows**, there is no desktop app: build the workspace, run `proxd` per-user — the
daemon never runs elevated; a narrow LocalSystem helper service owns only the sandbox VM
lifecycle — and drive it with the same CLI. The sandbox tier is gated on Hyper-V
*capability*, not a Windows edition (`proxenos-doctor virtualization` is the preflight);
LM Studio is the proven local engine there.

## Building from source

`cargo build --workspace` works once a few build-time system packages are present:

- **`protoc`** — protobuf compiler, for the `proxenos-proto` build script (all
  platforms). **≥ 3.15** (Feb 2021 — the workspace uses standard proto3
  `optional` fields, byzantion/9.11): every current distro qualifies EXCEPT
  Ubuntu 22.04's `protobuf-compiler` (3.12) — there, install a release binary
  from [protobuf releases](https://github.com/protocolbuffers/protobuf/releases)
  instead (CI's 22.04 app-build lane does the same).
- **`libz3`** — the Z3 solver, linked by `proxenos-prover` (the bundled-solver feature
  is deliberately off). **≥ 4.13.3**, the floor `z3-sys` 0.13 supports (Ubuntu 26.04's
  Z3): Ubuntu 22.04/24.04's `libz3-dev` (4.8.12) is older, and `z3-sys` only warns
  before building against it — install a [Z3 release](https://github.com/Z3Prover/z3/releases)
  there instead. On Windows, unpack the release zip and point `Z3_SYS_Z3_HEADER` at
  its `z3.h` and `LIB` at its `bin` (what CI's Windows lane does), or skip the prover
  (`--exclude proxenos-prover`).
- **`libseccomp`** headers — linked by the Linux container backend via `libcontainer`
  (Linux only; `libseccomp.so.2` is also required at daemon runtime).
- **`libdbus-1` + `pkg-config`** — for the `proxenos-credentials` keyring backend
  (Linux only; macOS uses the `Security` framework and Windows the Credential Manager
  directly).
- **`pcsc-lite`** development files — for `proxenos-factor`, the Linux YubiKey PIV
  approval helper, and `proxenos-piv-card`, its PIV card crate, whose `pcsc-sys` finds
  `libpcsclite` through `pkg-config` (Linux only; on macOS it links the system's
  `PCSC.framework`, nothing to install). A host carrying only the runtime `libpcsclite.so.1` (an atomic image without
  its `-devel` package) can build against it directly instead:
  `PCSC_LIB_DIR=/usr/lib64 PCSC_LIB_NAME='dylib:+verbatim=libpcsclite.so.1'` in the
  build's environment — a build-time setting of `pcsc-sys`, nothing Proxenos reads.
- **`swiftc`** — macOS only, for `proxenos-approval`, the approval helper that
  ships beside `proxd` for both Mac factor kinds, Touch ID and YubiKey
  (`scripts/build-approval-helper-macos.sh`, which also builds the YubiKey mode's
  Rust shim `macos/proxenos-factor-ffi`; the Command Line Tools suffice:
  `xcode-select --install`). A plain `cargo build` does not need it; the bundle,
  DMG and selfhost builds do.
- **`mingw-w64` + the `x86_64-pc-windows-gnu` target** — only for `scripts/gate.sh win`,
  the local cross-check of the Windows CI lane's clippy and rustdoc (`rustup
  target add x86_64-pc-windows-gnu`; `brew install mingw-w64` / `apt install
  mingw-w64` / `dnf install mingw64-gcc`); the pre-push hook runs it on any
  Rust change.

| Platform | Install command |
| --- | --- |
| Debian / Ubuntu | `sudo apt install protobuf-compiler libz3-dev libseccomp-dev libdbus-1-dev libpcsclite-dev pkg-config` |
| Fedora | `sudo dnf install protobuf-compiler z3-devel libseccomp-devel dbus-devel pcsc-lite-devel pkgconf-pkg-config` |
| Arch / Manjaro | `sudo pacman -S protobuf z3 libseccomp dbus pcsclite pkgconf` |
| openSUSE | `sudo zypper install protobuf-devel z3-devel libseccomp-devel dbus-1-devel pcsc-lite-devel pkg-config` |
| Alpine | `sudo apk add protoc z3-dev libseccomp-dev dbus-dev pcsc-lite-dev pkgconf` |
| macOS | `brew install protobuf z3` (and `xcode-select --install` for `swiftc`) |
| Windows | `protoc` on `PATH`; system Z3 only if building `proxenos-prover` |

One Linux *runtime* prerequisite is separate from the build: the virtualized
(micro-VM) tier runs an external `firecracker` binary (v1.16.2 or a later v1.16.x —
version-checked at daemon startup, checksum-verified at install; resolved via
`PROXENOS_FIRECRACKER_BINARY`, then the daemon config's `firecracker_binary`, then
`PATH`). Recipes and the CLI request this virtualized tier by default; without the
binary — or without `/dev/kvm` — a micro-VM launch refuses with a typed error. The
container tier (the host's shared kernel) is opt-in: set `allow_container = true`
under `[sandbox]` in `<state_dir>/config.toml`, restart proxd, and request
`--tier container` ([ADR 0038](docs/decisions/0038-linux-container-tier-is-opt-in.md)).
It expects a cgroups-v2 host; full rootless isolation parity needs Landlock
(kernel ≥ 6.2).

A Linux seat that approves with a YubiKey (gortyn/phase-7) needs, at runtime,
`pcscd` + `libpcsclite.so.1`, `systemd-logind`, and a PIN prompt program at a logged-in
desktop (an OpenSSH askpass — `ssh-askpass`, `ksshaskpass` — or GnuPG's
`pinentry-gnome3` / `pinentry-qt`). Without them the helper `proxenos-factor` refuses
before anything is spent (`smartcard_unavailable`, `pin_required`); the rest of the
daemon is unaffected. Each ask also posts a desktop banner carrying the request
through `/usr/bin/notify-send` (libnotify: `libnotify-bin` on Debian/Ubuntu, `libnotify`
on Fedora); without it the ask proceeds with no banner.

### rpm-ostree (Aurora, Bluefin, Bazzite, Silverblue, Kinoite)

Atomic Fedora variants don't expose `dnf` on the host filesystem. Use Homebrew and point
`pkg-config` at the brew prefix:

```sh
brew install protobuf z3 libseccomp dbus
export PKG_CONFIG_PATH=/home/linuxbrew/.linuxbrew/lib/pkgconfig:/home/linuxbrew/.linuxbrew/share/pkgconfig:/home/linuxbrew/.linuxbrew/opt/dbus/lib/pkgconfig
# proxenos-factor links the image's own libpcsclite.so.1 — the one its pcscd
# speaks — never a brew copy:
export PCSC_LIB_DIR=/usr/lib64 PCSC_LIB_NAME='dylib:+verbatim=libpcsclite.so.1'
cargo build --workspace
```

The `rpm-ostree install` route also works but overlays packages onto the base image and
requires a reboot — overkill for build deps. See
[`docs/architecture/credentials.md`](docs/architecture/credentials.md) "Verified on
Linux" for the broader Aurora/KDE Plasma setup notes.

### The acceptance gate

[`scripts/gate.sh`](scripts/gate.sh) is the acceptance gate: the lockfile check, `fmt`,
`clippy`, the spike check, the `cargo-nextest` test run, doctests, a clean `cargo doc`, and
the app's desktop lane. Run it before a PR's first push and before marking it ready;
`scripts/gate.sh fast` (the same without doctests, `cargo doc` and the app lane) is the
inner loop.

## The control-plane app

The v1.0 track ships a desktop **control-plane app** ([`app/`](app/) — the
`proxenos-app` Tauri core + a Svelte 5 frontend) on **macOS and Linux** (the Tauri half
is behind an OFF-by-default `desktop` cargo feature; there is deliberately no Windows
app yet). It is an ordinary daemon IPC client carrying no authority of its own. The
daemon (`proxd`) ships inside the app artifact and the app manages it as a per-user
login item — a launchd LaunchAgent on macOS, a `systemctl --user` service on Linux — so
installing the app brings up the node.

Since Byzantion the app is also the fleet's operator surface: a read-only **Fleet pane**
(peers and presence, direct-vs-relay path attribution, membership epoch, relays,
coordinator state), a **relay-selection editor** — one of exactly two daemon-config keys
the app may write (the endpoint's `http_listen` is the other; key-scoped,
format-preserving, applied through a real in-app daemon restart) — and an in-app
**ceremony composer** for relay changes, where the phone remains the only signer.
Recipe launch is isolation-tier-aware: container vs micro-VM labels, and on the Linux
micro-VM tier sharing a workspace folder is optional — pick one and the sandbox edits
those files in place over a 9p share plane (Firecracker has no virtio-fs), or leave it
empty for VM-private scratch. The harness's own home stays VM-private on that tier, so
its tools are reinstalled per launch. The fleet surfaces were
live-proven driving the real fleet from the app on both macOS and Linux; the tier-aware
micro-VM launch was recorded live from the app on Linux, where the tier exists.

Distribution is, by design, a signed + notarized **DMG** (macOS) and a self-contained
**AppImage** (Linux — the sole Linux vehicle; Flatpak is a structural non-goal because
its bubblewrap sandbox can't host `proxd`'s rootless youki containers), both with in-app
updates (`tauri-plugin-updater`) over one signed endpoint — wired up in `release.yml`
but not yet published; until the public-release gate, build locally with the scripts
below.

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

## The mesh (Byzantion)

v1.0 is deliberately single-machine. The second generation — **Byzantion**, the mesh —
connects the machines you already own into one fleet: every daemon can reach every other
daemon over an encrypted transport, and inference routes from the harness on your laptop
to the GPU box in the other room with the same identity, capability, and audit story
intact. That generation is now built and recorded live — a sandboxed harness on one seat
served by another seat's local engine, in both directions, Windows included.

The `mesh` cargo feature is **ON by default** (since 2026-08-07 — the ADR 0015
addendum; `cargo build -p proxenos-daemon --no-default-features` builds an iroh-free
proxd for those who want the opt-out), and a mesh-capable daemon starts its mesh half
only when a `[mesh]` table is present in its config file. Standing a fleet up today has two
operational prerequisites: an iOS device with a Secure Enclave running the **Proxenos
Root** app (built from [`ios/`](ios/) with Xcode — it isn't distributed yet), and, for
fleets that cross networks, a self-hosted `iroh-relay`.

### What Proxenos builds on top of iroh

The transport substrate is [iroh](https://www.iroh.computer)
([ADR 0015](docs/decisions/0015-mesh-transport-iroh.md)): QUIC/TLS 1.3 sessions dialed
by Ed25519 `EndpointId` — the address *is* the public key — with hole-punching and relay
fallback. iroh authenticates *that you are talking to endpoint X*; it deliberately
imposes no membership, authorization, or trust-root model. That missing layer is exactly
what Proxenos builds — the parts that make a set of iroh endpoints *your* fleet:

- **A phone-rooted trust plane** (`proxenos-mesh-cert` + the iOS **Proxenos Root** app,
  [`ios/`](ios/)). A P-256 root key held in your phone's Secure Enclave signs a
  `DeviceCert` per machine, binding that machine's transport `EndpointId`: only the
  phone-rooted chain makes an identity↔address binding authoritative (a coordinator may
  *publish* a name→`EndpointId` map, but never signs one). Membership travels as a
  root-signed `SignedSnapshot` — certificates, revocations, and the authorized-relay
  set under one signature, stamped with a monotonic epoch that consumers install only
  if greater — and validates into the `AuthorizedSet` every endpoint enforces. Every
  membership change is a phone ceremony: the app renders the diff, the operator
  approves on-device, and the phone signs exactly the next epoch against its own ledger
  — replay is refused mechanically. The signature format is v2
  ([ADR 0019](docs/decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
  — per-type domain separation, append-only, frozen), and three keys are kept
  structurally distinct: the P-256 root, the Ed25519 transport identity, and the
  Ed25519 capability-envelope key.
- **Symmetric admission, before any application byte** (`proxenos-ipc`). At iroh's
  `after_handshake`, a peer whose `EndpointId` is not in the validated, unrevoked
  `AuthorizedSet` is rejected before any application data flows — on *both* sides of
  every connection, dial-side included. The enforcement is structural: the seam's
  constructors require the admission hook, so a hookless mesh endpoint cannot be built.
- **Per-principal authority across machines.** Cross-node operations carry a signed,
  domain-separated **capability envelope** wrapping the same grant the local capability
  gate demands; the serving seat verifies it against its own installed membership and
  attributes the operation as a fleet peer on its own audit chain. No session is ever
  minted for a remote peer, and the seat boundary is the mesh ingress — the local host
  listener never gains seat logic.
- **Fleet inference without shared secrets**
  ([ADR 0017](docs/decisions/0017-fleet-inference-data-plane.md) /
  [0018](docs/decisions/0018-cross-node-model-namespace.md)). A seat that opts in
  serves its local pools to the fleet over a dedicated, envelope-gated channel: the
  requester forwards the request verbatim, the one model rewrite happens on the serving
  seat, and the serving seat attaches only its *own* backend credential — nothing
  credential-shaped crosses the wire, hosted providers are never offered cross-node,
  and a backend's URL never leaves its node. Model names merge verbatim across the
  fleet; the operator's alias table is the cross-engine equivalence layer.
- **A coordinator that distributes but never decides** (`proxenos-agora`,
  [ADR 0010](docs/decisions/0010-coordinator-open-closed.md) /
  [0020](docs/decisions/0020-embedded-coordinator-serving-in-proxd.md)). Membership
  snapshots and an advisory directory are served either by the standalone agora (which
  also embeds the relay) or by any seat itself (`serve_coordinator`, off by default) —
  one state, one gate, zero-knowledge posture: served traffic is never audited or
  persisted, and the coordinator can vanish without taking the fleet's trust with it.
  It distributes; it enforces nothing and signs nothing.
- **Self-hosted, phone-authorized relays.** Relay fallback never touches public relay
  infrastructure: production relays are self-hosted `iroh-relay` with membership
  enforced at the relay door — and *which relays exist* is itself a root-signed
  authorization carried in the membership snapshot. Seats enforce a ceiling (authorized
  ∩ local selection, never wider), and a relay region can be authorized or
  de-authorized by a phone ceremony alone, with zero seat config edits. The relay is
  content-blind — traffic is QUIC/TLS 1.3 end-to-end between endpoints and the relay
  holds no session key — though, stated plainly, its operator does see connection
  metadata.
- **A daemon supervisor** (`proxenos-mesh`). Admission gates *new* connections; the
  `proxd` supervisor kills *existing* ones — on a membership-epoch advance, live
  connections whose peer left the set are torn down in both directions, an in-flight
  inference stream included. It also owns presence, because iroh does no liveness
  detection: an application-level keepalive drives an observation-based
  Up/Degraded/Gone presence machine that feeds routing as an advisory input —
  candidacy with a named near-miss, never authorization (the keepalive's smoothed RTT
  separately feeds the advisory network-distance scoring factor).
- **A reversible seam.** The daemon reaches iroh only through the `MeshTransport`
  trait; its existing framed IPC rides any implementation of it. The trait is ADR
  0015's explicit hedge — it keeps the *code* reversible, and the trust plane's
  matching hook is the certificate's type-tagged transport-key slot: a new substrate
  means a new key kind and re-minted certs, which old verifiers reject rather than
  misinterpret.

```mermaid
flowchart TB
    subgraph prox["Proxenos - the trust plane and the daemon"]
        phone["Proxenos Root - iOS app<br/>P-256 root key, Secure Enclave"]
        cert["DeviceCert<br/>binds a transport EndpointId"]
        snap["SignedSnapshot: epoch N<br/>certs + revocations + authorized relays,<br/>one root signature"]
        aset["AuthorizedSet"]
        coord["Coordinator: agora, or any seat<br/>distributes only - never signs"]
        hook["AdmissionHook<br/>symmetric: dialer AND acceptor"]
        env["Capability envelopes<br/>per-principal authority across nodes"]
        sup["Mesh supervisor<br/>revocation teardown + keepalive/presence"]
        seam["MeshTransport seam<br/>transport-reversibility hedge"]
    end

    subgraph ir["iroh - the connectivity substrate"]
        ep["Endpoint<br/>Ed25519 EndpointId, QUIC/TLS 1.3, hole-punch"]
        relay["Self-hosted iroh-relay<br/>phone-authorized, membership at the door"]
    end

    phone -->|"signs (phone-approved ceremony)"| cert
    cert -->|"gathered into"| snap
    snap -->|"distributed by"| coord
    snap -->|"install only if the epoch is greater"| aset
    aset -->|"admits new connections"| hook
    aset -->|"epoch advance sweeps existing ones"| sup
    aset -->|"verifies each cross-node op"| env
    aset -->|"authorized-relay ceiling"| relay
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
    A->>B: keepalive ping/pong each interval
    Note over A,B: path upgrade - iroh hole-punches in the background
    A-->>B: the QUIC connection migrates relay to direct UDP
    Note over A,B: application - every cross-node op is envelope-gated
    A->>B: e.g. inference: signed capability envelope + verbatim request
    B->>B: verify against own AuthorizedSet, attribute as fleet peer
    B-->>A: stream - model rewritten on B, B's own credential attached
    Note over A,R: revocation - epoch N+1 omits B
    A-xB: supervisor tears down the live connection, in-flight streams included
    R--xB: relay proactively disconnects B
```

### Proven — on the record

Per the repo's honest-close discipline, every Byzantion phase closed only on a recorded
capstone run on real hardware — the seven mesh-trust capstones each under the strict
`Production` verifier policy and the same durable Secure-Enclave root; phase 8's
capstone is the recorded Firecracker sandbox flagship. The JSONL evidence lives in
[`spikes/iroh-mesh/results/`](spikes/iroh-mesh/results/) (phases 1–7) and
[`docs/prds/byzantion/results/`](docs/prds/byzantion/results/) (phase 8); the run-by-run
detail is in each [PRD's](docs/prds/byzantion/) close texts.

- **The standing fleet is real, not a demo rig:** an Apple-Silicon Mac, an x86_64
  Linux GPU box, a Hetzner cloud seat, and a Windows box, behind the standing self-hosted
  relay (`fsn1.relay.proxenos.systems`) — with membership epochs advanced into the
  mid-teens, every one signed by the same phone.
- **Cross-node inference, recorded:** a sandboxed Claude Code on the Mac served by a
  Linux seat's local engine over the envelope-gated inference channel (M4.4), then both
  directions on the Windows seat — consumed *from* a Windows HCS sandbox and served *by*
  the Windows machine's LM Studio to a Mac sandbox (M7.4). In the same M4.4 run, a
  revoked peer's in-flight generation was killed by the epoch sweep — and the
  coordinator learned nothing.
- **Relay authority by phone alone:** a second relay region was authorized and then
  de-authorized purely by phone-signed ceremony — zero seat config edits, zero restarts
  — and the embedded coordinator distributed an epoch with the standalone coordinator
  stopped (M5.5).
- **The fleet driven from the app:** presence, direct-vs-relay path attribution, and
  relay-selection round-trips through a real in-app daemon restart — on macOS and
  Linux both — plus in-app-composed epoch ceremonies (M6.5).
- **Transport findings, kept honest** (from the phase-1 four-seat runs): the relay tax
  measured — 5 ms round-trip direct vs 290 ms through the geographically distant relay
  — and a CGNAT↔public pair hole-punching in 10 s, while both measured CGNAT↔home-NAT
  pairs stayed relay-bound (recorded rather than hidden; the relay then served no QUIC
  address discovery, so those runs do not separate NAT behaviour from the missing
  discovery); hole-punching between two *independent* home NATs remains unmeasured.
- **Not yet:** billing (byzantion/phase-9) is a sketch. Hosted models are never served
  cross-node — that one is by design, not a gap. Live relay-selection reload and
  session/cache affinity are named open items with recorded triggers.

The normative rules live in
[`docs/architecture/invariants.md`](docs/architecture/invariants.md) ("Mesh coordinator
& device identity"); the decisions in ADRs 0010–0021 under
[`docs/decisions/`](docs/decisions/).

## What's next

The shipped generations don't change shape from here; the near-term work:

- **Billing (byzantion/phase-9, a sketch)** — paid tiers tied to real
  relay-infrastructure costs: relay entitlement with zero customer identity (a store
  receipt exchanged for a signed voucher bound to the fleet root, validated offline at
  the relay).
- **More local engines** — oMLX, LM Studio, and vLLM shipped; Lemonade (AMD) is the
  recorded next candidate (its adapter waits on an upstream fix), with Ollama the
  obvious one after — so any machine's accelerator can be a first-class pool.
- **WebAssembly tool/component hosting** — designed but deferred (see
  [`docs/future/0017-wasm-component-host.md`](docs/future/0017-wasm-component-host.md)).
- **The public-release gate** — CI signing secrets, the go-public / licensing items,
  and the packaging revisits tracked in
  [`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).

## Project layout

A Rust workspace — the `proxd` daemon plus in-guest, CLI, and diagnostic binaries over
the subsystem library crates — with the desktop app, the iOS root app, and the
commercial-tier scaffolding beside it.

```
proxenos/
├── crates/
│   ├── proxenos-daemon/            # binary: the daemon process (proxd)
│   ├── proxenos-kernel/            # core: dispatch — wires the subsystem crates
│   │
│   ├── proxenos-identity/          # users, sessions, auth             (foundation)
│   ├── proxenos-capabilities/      # capability engine + policies      (foundation)
│   ├── proxenos-credentials/       # credential broker + resolver      (foundation)
│   ├── proxenos-sandbox/           # containers, VMs, egress, channels (foundation)
│   │
│   ├── proxenos-pools/             # pool registry                     (v1.0)
│   ├── proxenos-backends/          # adapters: oMLX, LM Studio, vLLM + hosted (v1.0)
│   ├── proxenos-recipes/           # harness recipes                   (v1.0)
│   ├── proxenos-routing/           # routing engine + aliases          (v1.0)
│   ├── proxenos-endpoint/          # brokered inference endpoint       (v1.0)
│   ├── proxenos-hcs/               # Windows HCS/HvSocket FFI binding  (v1.0, Windows)
│   ├── proxenos-hcs-helper/        # binary: LocalSystem HCS helper    (v1.0, Windows)
│   ├── proxenos-avf/               # Virtualization.framework binding  (macOS)
│   │
│   ├── proxenos-grants/            # factor-grant classes, bindings, verify path (gortyn)
│   ├── proxenos-piv-attestation/   # YubiKey PIV attestation decode + refusal predicate (gortyn)
│   ├── proxenos-piv-card/          # YubiKey PIV APDUs + the PC/SC transport, Linux + Mac helpers (gortyn)
│   ├── proxenos-ssh/               # ssh ProxyCommand/KnownHostsCommand client (gortyn)
│   ├── proxenos-ssh-agent-broker/  # ssh-agent protocol core: framing, allow-list, TBS, session-bind (gortyn)
│   │
│   ├── proxenos-mesh-cert/         # DeviceCert, AuthorizedSet, capability envelopes (byzantion)
│   ├── proxenos-mesh/              # supervisor, fleet inference, embedded coordinator (byzantion)
│   ├── proxenos-agora/             # base coordinator + relay persona  (byzantion)
│   │
│   ├── proxenos-store/             # sqlx pool, migrations (shared)
│   ├── proxenos-ipc/               # UDS/vsock IPC + mesh transport seam (shared)
│   ├── proxenos-proto/             # protobuf definitions (shared)
│   ├── proxenos-audit/             # hash-chained audit log (shared)
│   ├── proxenos-types/             # cross-phase identifiers (shared)
│   ├── proxenos-prover/            # z3-backed policy prover
│   │
│   ├── proxenos-agent-entrypoint/  # binary: in-sandbox PID-1
│   ├── proxenos-doctor/            # environment diagnostics
│   └── proxenos-test-client/       # CLI client: daemon test + operator surface
├── app/                            # control-plane app (macOS + Linux)
│   ├── src-tauri/                  # workspace member: proxenos-app (Tauri core)
│   └── src/                        # Svelte 5 + TS frontend (Bun + Vite)
├── ios/                            # Proxenos Root: the Secure-Enclave root-key app (+ FFI shim)
├── ee/                             # commercial tier (own license): proxenos-entitlementd
├── third_party/                    # vendored p9, patched
└── tools/                          # fleet remote-gate, local-model offload, selfhost helpers
```

`proxenos-daemon` composes the full daemon: `proxenos-kernel` wires the dispatch core
(identity, capabilities, credentials, sandboxing, pools, backends, recipes, routing),
and the endpoint and mesh halves attach in the daemon binary. Library crates depend
only on the shared crates and earlier-layer crates; no circular dependencies.

## How it's built

- **Rust 2024**, MSRV `1.91` (raised from the edition-2024 floor of 1.85:
  `time` ≥0.3.47 / RUSTSEC-2026-0009 needs 1.88, and the mesh feature's
  `iroh 1.0.1` already required 1.91); async on `tokio`; SQLite via `sqlx`
  (runtime API, no
  compile-time query macros); `time` (never `chrono`). No workspace crate is published
  to crates.io — the product ships as the app bundles.
- **Sandboxing:** `libcontainer` from youki (pinned `=0.6.0`) and Firecracker (an
  external, version-pinned binary driven over its API socket) on Linux; Apple
  Virtualization Framework via `proxenos-avf` (over the registry crate
  `objc2-virtualization`, pinned `=0.3.2`) on macOS; the Host
  Compute Service via `proxenos-hcs` + the narrow `proxenos-hcs-helper` LocalSystem
  service on Windows.
- **Mesh transport:** iroh — QUIC/TLS 1.3, dial-by-`EndpointId` — behind a `mesh`
  cargo feature, ON by default since 2026-08-07 (opt out with
  `--no-default-features` for an iroh-free build). The
  trust plane itself (P-256 + Ed25519 — off-the-shelf primitives only, no home-rolled
  crypto; see
  [`docs/architecture/mesh-cert-crypto-review.md`](docs/architecture/mesh-cert-crypto-review.md))
  is always built and iroh-free.
- **`unsafe` is disallowed** except in five crates that genuinely need it —
  `proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`, `proxenos-hcs`
  (the Windows-only HCS / HvSocket FFI binding, `cfg(target_os="windows")`) and
  `proxenos-avf` (the macOS Virtualization.framework binding, empty off macOS) — and every
  block there carries a `// SAFETY:` comment naming the invariant it upholds. Outside the
  main workspace, the two C-interface shims that link into a signed app,
  `ios/mesh-cert-ffi` and `macos/proxenos-factor-ffi`, carry `unsafe` under the same rule.

Contributor conventions, the normative invariants, and the full design rationale live in
[`CLAUDE.md`](CLAUDE.md), [`CONTRIBUTING.md`](CONTRIBUTING.md), and
[`docs/`](docs/).

## Where to look

- [`docs/architecture/principles.md`](docs/architecture/principles.md) +
  [`amendments/`](docs/architecture/amendments/) — the canonical design principles and
  their refinements.
- [`docs/architecture/invariants.md`](docs/architecture/invariants.md) — the consolidated
  "do-not-break" normative rules.
- Per-subsystem deep-dives under [`docs/architecture/`](docs/architecture/) —
  identity, capabilities, credentials, sandboxing, network policy, pool registry,
  backends, harness recipes, routing, endpoint, app, Linux packaging.
- [`docs/decisions/`](docs/decisions/) — Architectural Decision Records
  (ADR-0001…0024).
- [`docs/prds/v1.0/README.md`](docs/prds/v1.0/README.md) — the v1.0 product phase plan;
  [`docs/prds/byzantion/README.md`](docs/prds/byzantion/README.md) — the Byzantion
  (mesh) phase plan, all eight built phases closed with recorded capstones.
- [`docs/versioning.md`](docs/versioning.md) — the SemVer convention and the full
  phase↔version history table.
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
multi-user / enterprise layer is a source-available, commercially-licensed
[`ee/`](./ee/) tier — in-tree, with the entitlement service as its first crate — see
[ADR 0010](./docs/decisions/0010-coordinator-open-closed.md).

**Commercial license.** Organizations that cannot meet AGPL's terms (e.g. embedding the
core in a proprietary product, or running a closed modified service) can obtain a
commercial license — see [`COMMERCIAL-LICENSE.md`](./COMMERCIAL-LICENSE.md).

**Trademarks.** The Proxenos name and logos are not covered by the code's licenses. See
[`TRADEMARKS.md`](./TRADEMARKS.md).

**Contributing** requires signing the project CLA — see
[`CONTRIBUTING.md`](./CONTRIBUTING.md) (outside pull requests are not accepted
yet). Third-party components retain their own licenses — see
[`NOTICE`](./NOTICE).
