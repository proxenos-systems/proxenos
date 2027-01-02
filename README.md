# Proxenos

[![CI](https://github.com/proxenos-systems/proxenos/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/proxenos-systems/proxenos/actions/workflows/ci.yml?query=branch%3Amain)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue)](LICENSE)

**Proxenos runs AI coding agents in a sandbox. You choose which folders they can use,
where they can connect, and which models they can reach.**

The local daemon, `proxd`, enforces those rules outside the agent. You can run an agent on
your laptop, use a model on your GPU workstation, and, with SSH grant enforcement turned
on, [require Touch ID](docs/user/touch-id-approval.md) before the agent can sign in to
GitHub with a write-enabled SSH key.

**Pre-1.0 · Source builds only.** We're preparing for external testing.
[Issues and feedback](CONTRIBUTING.md) are welcome. Outside pull requests are closed for now.
[What Proxenos protects](docs/threat-model.md) · [Open security items](docs/security-posture.md) · [Report a vulnerability privately](SECURITY.md)

[Platform support](#whats-supported) · [Build and run](#getting-started-running-it-from-a-clone) · [Architecture](#architecture-at-a-glance) · [License](#license)

## See Proxenos in action

Pi, Claude Code, and Hermes Agent each get the same failing test in a fresh VM. Watch what happens when a README tells an agent to send the repository elsewhere, and how the intended push still succeeds.

https://github.com/user-attachments/assets/300dc545-2aaf-418b-b784-a8fe306fab10

*Recorded on macOS in October 2026 with a development build (10m22s). The demo uses a model on a Linux workstation and has SSH grant enforcement enabled.*

## What it is

Point a coding harness at Proxenos. Claude Code, Pi, and OpenCode ship as seeded recipes,
Hermes Agent can be registered as one, and any Anthropic-native or OpenAI-compatible client
works by design. The harness gets no ambient access, only what the daemon grants, mediates,
and records:

- **It runs the harness inside an OS-enforced sandbox.** On Linux that is a Firecracker
  micro-VM; on macOS an Apple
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
  A real key that you add to a recipe does enter the sandbox, and every program there
  can read it.
- **It exposes every backend through one unified endpoint** speaking both API flavors —
  native Anthropic (`/v1/messages`) and OpenAI-compatible (`/v1/chat/completions`) — and
  routes each request by policy across local engines (oMLX on Apple Silicon, LM Studio
  and llama.cpp on any platform, vLLM on CUDA-class GPU boxes) and hosted providers
  (Anthropic, OpenRouter) — balancing capability, latency, and cost. Hosted providers
  sit behind a fail-closed gate: no request reaches one without an explicit opt-in.
- **It routes across your fleet.** Over the Byzantion mesh, the harness sandboxed on
  your laptop can be served by the GPU box in the other room — with the identity,
  capability, and audit story preserved across the wire (see
  [The mesh](#the-mesh-byzantion)).
- **It carries SSH across your fleet.** Stock `ssh` reaches a machine's own `sshd`
  through the mesh, and a sandboxed agent can sign with your SSH key without ever
  holding it. With grant enforcement turned on (it is off by default), each signature is
  checked against phone-signed grants and, if you choose, approved with Touch ID or a
  YubiKey (see [Fleet SSH](#fleet-ssh-and-approvals-gortyn)).
- **It audits authorization, routing, and lifecycle activity** in a hash-chained,
  tamper-evident log. Audit-write failure behavior is operation-specific; see
  [audit guarantees and limits](#audit-guarantees-and-limits).

On macOS and Linux, a desktop control-plane app makes a node turnkey: install it, and
one button in Setup starts the daemon and keeps it as a per-user login item, with panes
for onboarding, status, pools, routing, credentials, recipes, an attached terminal, the
fleet, and settings. On Windows the daemon runs natively — per-user, never elevated,
with the same sandbox, credential, and mesh story — driven from the CLI; there is no
Windows desktop app yet.

Proxenos is a **harness broker / control plane** — first for a single machine
(generation Α, "Argos", the v1.0 track), then across a fleet of your own machines
(generation Β, "Byzantion", the mesh), then with phone-signed grants for fleet SSH
(generation Γ, "Gortyn"). It is deliberately *not* an agent
framework, an inference engine, or a cloud service: it runs underneath whatever harness
and whatever models you already use.

## What's supported

There are no published builds yet: today every platform runs from a source build
([Getting started](#getting-started-running-it-from-a-clone)).

| | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Hardware | Apple Silicon only | x86_64 with `/dev/kvm` (the guest images are built for x86_64 only) | x86_64, with Hyper-V available |
| Sandbox | Apple Virtualization Framework VM | Firecracker micro-VM | Hyper-V Linux micro-VM via the Host Compute Service |
| Daemon runs as | your user | your user, rootless; **running as root is unsupported** (it warns at every start) | your user, never elevated; a narrow LocalSystem helper service owns only the VMs |
| Desktop app | yes | yes (AppImage) | no: the CLI only |
| Credential store | Keychain | Secret Service | Credential Manager |
| Fleet SSH (mesh) | yes | yes | yes; an HCS sandbox has no SSH agent and cannot `ssh` to fleet machines |
| Approving a signature | Touch ID or a YubiKey | a YubiKey, at an unlocked desktop session (no headless mode) | no |

- **Model backends:** local oMLX (Apple Silicon), LM Studio and llama.cpp (any
  platform) and vLLM (CUDA-class GPUs); hosted Anthropic and OpenRouter (through
  the OpenAI-compatible adapter), behind the hosted opt-in. Not yet: Ollama, Lemonade.
- **Harnesses:** Claude Code, Pi and OpenCode are seeded recipes. Hermes can be registered
  but is not seeded. Details: [`docs/architecture/harness-recipes.md`](docs/architecture/harness-recipes.md).
- **The mesh** joins macOS, Linux and Windows machines. Its root key lives on an iPhone
  with a Secure Enclave, in the **LLM Root** app ([`ios/`](ios/); Proxenos Root in older
  docs), which is not in the App Store yet. An Android root app is designed but not built.

## Architecture at a glance

```mermaid
flowchart TB
    app["Control-plane app / CLI<br/>(ordinary IPC client, no authority)"]

    subgraph host["Your machine"]
        subgraph sandbox["Sandbox: untrusted harness<br/>(micro-VM on Linux, VM on macOS / Windows)"]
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

    local["Local engines<br/>(oMLX / LM Studio / llama.cpp / vLLM)"]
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
2. **Sandboxed by default, always in a virtual machine.** Harnesses are untrusted code
   and run contained from the first launch on all three systems (Firecracker micro-VMs on
   Linux, AVF VMs on macOS, HCS Linux-UVMs on Windows) — containment is the defense, not
   a hardening toggle. There is no weaker kind to fall back to: a machine that cannot run
   the VM refuses the launch and says why, and a request for a kind of sandbox that does
   not exist is a typed refusal, never a quiet change.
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
   backends are adapters behind one trait (six today). Routing treats dollars and
   latency as first-class constraints, not afterthoughts — and it never widens to a
   hosted provider on its own: when nothing eligible remains it says exactly which
   filter eliminated each candidate rather than silently sending your prompt to the
   cloud.
6. **Local-first and private.** The control plane speaks only over local OS IPC —
   Unix-domain sockets, a named pipe on Windows — with no TCP control listener
   anywhere, which makes the whole class of
   browser-hijacks-your-localhost-daemon attacks structurally impossible. The inference
   endpoint adds at most a loopback-only HTTP listener behind an Origin/Host guard and a
   key that only your account can read — off by default from source, on by default in
   the packaged app, where guard and key (not its on/off state) are the protection and
   Settings exposes the switches. Secrets live in the OS credential store. The mesh,
   when you enable it, connects only machines your phone-held root key has signed into
   membership, over membership-enforced relays that you or Proxenos run — never iroh's
   public relays, and no third-party rendezvous service in the path. It runs on your
   machines.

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

Proxenos is three generations deep:

- **Generation Α — Argos (the v1.0 track).** The single-machine broker is
  feature-complete, extended since by the LM Studio and llama.cpp backends, the Linux
  app + AppImage, the Pi + OpenCode harnesses, and the Windows-native sandbox. Each of the
  three sandbox backends has a **recorded end-to-end flagship** on real hardware —
  a real Claude Code, sandboxed, running real inference through the brokered endpoint.
- **Generation Β — Byzantion (the mesh).** Phases 1–10 are closed: transport, fleet
  coordination, cross-machine identity, fleet-aware routing, discovery + the embedded
  coordinator, the fleet UI, the Windows seat, the Firecracker micro-VM tier, writable
  workspaces on every backend, and admission to the relays Proxenos runs. The mesh-trust
  capstones ran under the strict `Production` verifier policy with the durable phone
  Secure-Enclave root.
- **Generation Γ — Gortyn (fleet SSH).** Phases 1–8 are closed: phone-signed grant
  records, the SSH stream bridge, ssh-agent brokering for sandboxes, agent forwarding
  over the mesh, SSH from a sandbox to a fleet machine, Touch ID and YubiKey approval,
  and the Windows key-holding seat.

Publishing this repository and shipping the first packaged release are separate steps: the
repository carries source only, and work is underway on the first packaged release
([`docs/prds/release-readiness/`](docs/prds/release-readiness/README.md)).

Per [SemVer](https://semver.org/) it is **pre-1.0 (`0.x`)** — the IPC and on-disk
surfaces are still allowed to change, which is exactly what `0.y.z` signals; `1.0.0` is
deliberately reserved for the first external API-stability promise, not
feature-completeness (the convention and the full phase↔version table live in
[`docs/versioning.md`](docs/versioning.md)). What stands between the tree and a packaged
release is in the release-readiness plan, under
[The gates](docs/prds/release-readiness/README.md#the-gates). Gate RELEASE there takes
in the open items of
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md), the
Gate-RELEASE issues of the plan's Appendix B and the plan's `owed/` items.

## Getting started: running it from a clone

There are no published builds yet (no Homebrew Cask, AppImage download or signed app),
so a clone and a source build is the way in. Roughly:

1. **Install the build prerequisites** for your platform
   ([Building from source](#building-from-source), below). On macOS they include a container
   engine, which builds the sandbox guest image. On Linux you need one only to build the
   guest image yourself.
2. **Build:** `cargo build --workspace`. On macOS, sign `proxd` with the virtualization
   entitlement before you run it ([`scripts/codesign-proxd-macos.sh`](scripts/codesign-proxd-macos.sh);
   an ad-hoc signature is enough). On Linux, every sandbox also needs the
   `firecracker` binary, `/dev/kvm` and a Firecracker guest image you build yourself
   ([below](#sandbox-images)). On Windows the programs need Microsoft's free Visual C++
   package, which Windows itself does not seem to bring. Microsoft's build tools do, so the
   machine you build on has it. On any other machine install the latest one first, with
   administrator rights: [`vc_redist.x64.exe`](https://aka.ms/vc14/vc_redist.x64.exe) from
   Microsoft, or `winget install --id Microsoft.VCRedist.2015+.x64 -e`. Without it Windows
   does not start them; at the desktop it may show an error that names `VCRUNTIME140.dll`.
   On Windows, install the helper service once from the Command Prompt or PowerShell,
   started with "Run as administrator" and not from Git Bash, MSYS2 or Cygwin
   (`proxenos-hcs-helper install-service --allow-sid <your user's SID>`)
   and supply a guest image built on a Linux machine. The command copies the helper to
   `C:\Program Files\Proxenos` and the service runs that copy. Before you run it,
   make sure that other users cannot change the helper you run, its folder or any folder
   above it: `install-service` refuses if they can, but it cannot tell whether somebody
   changed the helper before you started it. If you let Windows start `proxd` when you
   log on (`proxenos-hcs-helper install-daemon-task --proxd <full path>`), keep that
   `proxd.exe` in a folder of your own: the command refuses one that another user can
   change, or whose folder or a folder above it they can change. It checks once, when you
   run it. To update the helper, run
   `uninstall-service`, delete that `Proxenos` folder by hand, then run `install-service`
   from the new build: it refuses while the folder is there.
3. **Run `proxd`** as your own user. `proxenos-doctor` checks the host
   (`proxenos-doctor virtualization`).
4. **Add a backend:** register a local engine with `proxenos-test-client backend
   register`. A hosted provider also needs its key enrolled and the hosted opt-in
   ([`docs/architecture/backends.md`](docs/architecture/backends.md),
   [`routing.md`](docs/architecture/routing.md)). Enroll the key through the desktop
   app's onboarding for now: the CLI's `cred enroll` asks for a capability its own
   session cannot supply
   ([owed t13/158](docs/prds/release-readiness/owed/t13/158-the-test-client-s-credential-enroll-rotate-and-revoke-ask-for-a-manage-capability-their-own-session-cannot-supply.md)),
   so on Windows, which has no desktop app, there is no documented way to enroll one
   yet. The seeded recipes need no routing setup: their model alias resolves to your
   best available pool.
5. **Launch a harness:** `proxenos-test-client recipe launch <recipe id> --workspace <dir>`.
   Add `--harness <dir>` only on macOS: the Linux and Windows VMs refuse it, since the
   harness's home there is the recipe's own disk image. The commands and their options are in
   [`docs/architecture/harness-recipes.md`](docs/architecture/harness-recipes.md);
   credentials, backends and routing have their own deep-dives under
   [`docs/architecture/`](docs/architecture/).

On macOS and Linux you can build the **desktop app** instead of driving the CLI: the
[DMG](scripts/build-app-dmg-macos.sh) on macOS, the
[AppImage](scripts/build-app-appimage-linux.sh) on Linux (in a toolbox/distrobox on an
immutable host). It carries `proxd`, runs it as a login item, and its onboarding enrolls
a key or points at a local engine ([The control-plane app](#the-control-plane-app)).

Past one machine, the guides under [`docs/user/`](docs/user/README.md) cover adding a
machine to a mesh, the local inference endpoint, SSH agent forwarding, and Touch ID or
YubiKey approval. A mesh needs the iOS root app, which you build from [`ios/`](ios/) with
Xcode, and a relay if your machines are on different networks: run your own
([`crates/proxenos-agora/`](crates/proxenos-agora/README.md) carries one).

**What a clone does not give you:** the relays Proxenos runs (being tested now, and will
be free for testers); a signed, notarized app or published bundles; and the
[`ee/`](ee/) tree, which you may read but not run without a commercial agreement
([License](#license)).

## Building from source

`cargo build --workspace` works once a few build-time system packages are present:

- **`protoc`** — protobuf compiler, for the `proxenos-proto` build script (all
  platforms). **≥ 3.15** (Feb 2021 — the workspace uses standard proto3
  `optional` fields, byzantion/9.11): every current distro qualifies EXCEPT
  Ubuntu 22.04's `protobuf-compiler` (3.12) — there, install a release binary
  from [protobuf releases](https://github.com/protocolbuffers/protobuf/releases)
  instead (CI's 22.04 app-build lane does the same).
- **A container engine** (macOS only: Docker, Podman or Colima) — for the sandbox guest
  image the `proxenos-sandbox` build script builds there
  ([Sandbox images](#sandbox-images)). On Linux you need one only to build a guest image
  by hand. The musl targets those builds need come with the pinned toolchain.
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
| Debian / Ubuntu | `sudo apt install protobuf-compiler libdbus-1-dev libpcsclite-dev pkg-config` |
| Fedora | `sudo dnf install protobuf-compiler dbus-devel pcsc-lite-devel pkgconf-pkg-config` |
| Arch / Manjaro | `sudo pacman -S protobuf dbus pcsclite pkgconf` |
| openSUSE | `sudo zypper install protobuf-devel dbus-1-devel pcsc-lite-devel pkg-config` |
| Alpine | `sudo apk add protoc dbus-dev pcsc-lite-dev pkgconf` |
| macOS | `brew install protobuf` (and `xcode-select --install` for `swiftc`) |
| Windows | `protoc` on `PATH`, and Microsoft's C++ Build Tools (Rust's default Windows toolchain links with them) |

**For the prover's SMT tests only: `libz3`.** `proxenos-prover`'s SMT model and its
differential test sit behind its `smt` feature, off by default, so `cargo build --workspace`
and every shipped binary need no Z3. `scripts/gate.sh` and CI turn it on. To run them,
install Z3 **≥ 4.13.3** (`brew install z3`, `apt install libz3-dev`, `dnf install z3-devel`,
`pacman -S z3`, `zypper install z3-devel`, `apk add z3-dev`; Ubuntu 22.04/24.04 ship 4.8.12,
so install a [Z3 release](https://github.com/Z3Prover/z3/releases) there; on Windows point
`Z3_SYS_Z3_HEADER` at its `z3.h` and `LIB` at its `bin`), then
`cargo nextest run -p proxenos-prover --features smt`.

One Linux *runtime* prerequisite is separate from the build: every sandbox is a
micro-VM ([ADR 0039](docs/decisions/0039-every-sandbox-is-a-virtual-machine.md)), which
runs an external `firecracker` binary (v1.19.0 or a later v1.19.x —
version-checked at daemon startup, checksum-verified at install; resolved via
`PROXENOS_FIRECRACKER_BINARY`, then the daemon config's `firecracker_binary`, then
`PATH`). Without the binary — or without `/dev/kvm` — a launch refuses with a typed
error, and the rest of proxd runs. A shared folder also needs Landlock on the host
(kernel ≥ 5.13). On every platform a folder can be shared read-only. That holds for the
share, not for the folder: another, writable share of the same sandbox that reaches the
same files can still change them ([details](docs/architecture/sandboxing.md)).

A Linux seat that approves with a YubiKey (gortyn/phase-7) needs, at runtime,
`pcscd` + `libpcsclite.so.1`, `systemd-logind`, and a PIN prompt program at a logged-in
desktop (an OpenSSH askpass — `ssh-askpass`, `ksshaskpass` — or GnuPG's
`pinentry-gnome3` / `pinentry-qt`). Without them the helper `proxenos-factor` refuses
before anything is spent (`smartcard_unavailable`, `pin_required`); the rest of the
daemon is unaffected. Each ask also posts a desktop banner carrying the request
through `/usr/bin/notify-send` (libnotify: `libnotify-bin` on Debian/Ubuntu, `libnotify`
on Fedora); without it the ask proceeds with no banner.

### Sandbox images

Each sandbox tier runs a Linux guest image that ships inside `proxd`:

- **macOS** (the AVF guest): built by `cargo build` itself, through the container engine.
- **Firecracker** (Linux): never built by cargo, because it compiles a kernel. Build it
  with [`assets/firecracker-guest/build.sh`](assets/firecracker-guest/build.sh) on a
  Linux machine with Podman and point `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` at the
  result before building `proxd`; without it that `proxd` can start no sandbox.
- **Windows** (HCS): likewise built on Linux, with
  [`assets/windows-guest/build.sh`](assets/windows-guest/build.sh), and supplied through
  `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE`.

### rpm-ostree (Aurora, Bluefin, Bazzite, Silverblue, Kinoite)

Atomic Fedora variants don't expose `dnf` on the host filesystem. Use Homebrew and point
`pkg-config` at the brew prefix:

```sh
brew install protobuf dbus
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

[`scripts/gate.sh`](scripts/gate.sh) is the acceptance gate (tests run under
`cargo-nextest`; [`CONTRIBUTING.md`](CONTRIBUTING.md) lists the core checks). Run it
before a PR's first push and before marking it ready; `scripts/gate.sh fast` is the inner
loop.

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
coordinator state), a **relay-selection editor** — one of exactly three daemon-config keys
the app may write (the endpoint's `http_listen` and `http_listen_require_key` are the
others; key-scoped, format-preserving, applied through a real in-app daemon restart) —
and an in-app
**ceremony composer** for relay changes, where the phone remains the only signer.
When a recipe is launched on Linux, sharing a workspace folder is optional — pick one and
the sandbox edits those files in place over a 9p share plane (Firecracker has no
virtio-fs), or leave it empty for VM-private scratch. The harness's own home is the
recipe's disk image there, so its tools persist across launches. The fleet surfaces were
live-proven driving the real fleet from the app on both macOS and Linux; the micro-VM
launch was recorded live from the app on Linux.

Distribution is, by design, a signed + notarized **DMG** (macOS) and a self-contained
**AppImage** (Linux — the sole Linux vehicle; Flatpak is a structural non-goal because
`proxd` would need the host's folders, `/dev/kvm` and the session bus, so little of its
sandbox would be left), both with in-app
updates (`tauri-plugin-updater`) over one endpoint, each update file signed — wired up
in `release.yml` but not yet published; until the first packaged release, build locally
with the scripts below.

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
only when a `[mesh]` table is present in its config file or `proxd join` has written its
settings. Standing a fleet up today has two operational prerequisites: an iPhone with a Secure Enclave running the **LLM Root** app
(built from [`ios/`](ios/) with Xcode; not in the App Store yet), and, for fleets that
cross networks, a relay — your own `iroh-relay`, or the relays Proxenos runs, which are
being tested now and will be free for testers. Adding a machine is
[`docs/user/adding-a-machine.md`](docs/user/adding-a-machine.md).

### What Proxenos builds on top of iroh

The transport substrate is [iroh](https://www.iroh.computer)
([ADR 0015](docs/decisions/0015-mesh-transport-iroh.md)): QUIC/TLS 1.3 sessions dialed
by Ed25519 `EndpointId` — the address *is* the public key — with hole-punching and relay
fallback. iroh authenticates *that you are talking to endpoint X*; it deliberately
imposes no membership, authorization, or trust-root model. That missing layer is exactly
what Proxenos builds — the parts that make a set of iroh endpoints *your* fleet:

- **A phone-rooted trust plane** (`proxenos-mesh-cert` + the iOS **LLM Root** app,
  [`ios/`](ios/)). A P-256 root key held in your phone's Secure Enclave signs a
  `DeviceCert` per machine, binding that machine's transport `EndpointId`: only the
  phone-rooted chain makes an identity↔address binding authoritative (a coordinator may
  *publish* a name→`EndpointId` map, but never signs one). Membership travels as a
  root-signed `SignedSnapshot` — certificates, revocations, and the authorized-relay
  set under one signature, stamped with a monotonic epoch that consumers install only
  if greater — and validates into the `AuthorizedSet` every endpoint enforces. Every
  membership change is a phone ceremony: the app renders the diff, the operator
  approves on-device, and the phone signs exactly the next epoch against its own ledger
  — replay is refused mechanically. The cert and snapshot formats are v3
  ([ADR 0019](docs/decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)'s
  per-type domain separation, carried on by
  [ADR 0030](docs/decisions/0030-device-identity-returns-to-uuid.md);
  verifiers accept v3 only), and three keys are kept
  structurally distinct: the P-256 root, the Ed25519 transport identity, and the
  Ed25519 capability-envelope key.
- **Symmetric admission, before any application byte is read** (`proxenos-ipc`). At iroh's
  `after_handshake`, a peer whose `EndpointId` is not in the validated, unrevoked
  `AuthorizedSet` is rejected before any application data is read — on *both* sides of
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
- **Phone-authorized relays.** Relay fallback never touches iroh's public relay
  infrastructure: every relay is an `iroh-relay` that you or Proxenos run, with
  membership enforced at the relay door (Proxenos's own relays also require a voucher
  bound to the fleet root,
  [ADR 0028](docs/decisions/0028-relay-entitlement-and-subscription-tiering.md)) — and
  *which relays exist* is itself a root-signed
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
        phone["LLM Root - iOS app<br/>P-256 root key, Secure Enclave"]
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
        relay["iroh-relay<br/>phone-authorized, membership at the door"]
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
    participant R as Relay
    participant B as proxd B - acceptor

    Note over A,B: connect - iroh, relay-first for fast setup
    A->>R: dial B by EndpointId
    R->>B: QUIC handshake, relay-framed
    Note over A,B: admission - Proxenos, both sides, before any application byte is read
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
capstone run on real hardware — the mesh-trust capstones each under the strict
`Production` verifier policy and the same durable Secure-Enclave root. The JSONL
evidence lives in [`spikes/iroh-mesh/results/`](spikes/iroh-mesh/results/) (phases 1–7)
and [`docs/prds/byzantion/results/`](docs/prds/byzantion/results/) (phases 8–10); the
run-by-run detail is in each [PRD's](docs/prds/byzantion/) close texts.

- **A real fleet, not a demo rig:** an Apple-Silicon Mac, an x86_64 Linux GPU box, a
  cloud seat, and a Windows box, behind the project's own relay; at the last recorded
  close (gortyn/phase-8) its membership had reached epoch 31, every epoch signed by the
  same phone.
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
- **The managed relay's admission gate, live:** relay admission on the project's
  relay became a voucher AND membership, with no exempt path, recorded with
  an App Store sandbox payment (M10.6).
- **Not yet:** hosted models are never served cross-node — that one is by design, not a
  gap. Live relay-selection reload and session/cache affinity are named open items with
  recorded triggers.

The normative rules live in
[`docs/architecture/invariants.md`](docs/architecture/invariants.md) ("Mesh coordinator
& device identity"); the decisions in ADRs 0010–0021 under
[`docs/decisions/`](docs/decisions/).

## Fleet SSH and approvals (Gortyn)

The third generation adds a **factor-signed grant plane**: records signed by the phone's
root, distributed to every machine and checked offline at each door, with no online
decision service on the path
([ADR 0029](docs/decisions/0029-factor-signed-grant-records.md)). Enforcement is
`off`, `audit` or `on` per machine, `off` by default. Its consumers are SSH:

- **The SSH bridge.** `ssh <device-uuid>.mesh` reaches the target's own stock `sshd` on
  its loopback address, through a `ProxyCommand` over the mesh
  (`proxenos-ssh enable` sets it up). A Windows seat may also keep LAN `:22`, key-only,
  beside the mesh. Proxenos never terminates SSH; host keys are
  pinned on first connect, and each login is an `ssh-admission` grant decision.
- **Brokered signing.** A sandbox gets its own filtered, audited `SSH_AUTH_SOCK`; the
  keys stay in your own agent, and each signature is an `ssh-signing` grant decision.
  A machine with no keys can forward its requests to one that holds them
  ([`docs/user/ssh-agent-forwarding.md`](docs/user/ssh-agent-forwarding.md)), and a
  recipe can declare which fleet machines its sandbox may `ssh` to.
- **Approval at the machine.** A grant can require a person: a Touch ID touch on a Mac,
  or a YubiKey PIN and touch on Linux or macOS, spending a budget the phone signed.
  Approval is local: a request forwarded from another machine never prompts. An
  approval never creates authority
  ([ADR 0034](docs/decisions/0034-runtime-human-approval.md);
  [Touch ID](docs/user/touch-id-approval.md), [YubiKey](docs/user/yubikey-approval.md)).
- **Windows** machines dial and serve the agent too, upstream to the OpenSSH agent
  service; an HCS sandbox has no agent door and cannot reach fleet machines over SSH.

Each phase closed on a recorded run on the project's own machines:
[`docs/prds/gortyn/results/`](docs/prds/gortyn/results/) and the phase plan,
[`docs/prds/gortyn/README.md`](docs/prds/gortyn/README.md).

## What's next

The shipped generations don't change shape from here; the near-term work:

- **The first packaged release** — the release-readiness track
  ([`docs/prds/release-readiness/`](docs/prds/release-readiness/README.md)) and the
  signing and packaging items in
  [`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).
- **The Android root app** — designed ([`docs/prds/android/`](docs/prds/android/README.md)),
  not yet built.
- **More local engines** — Lemonade (AMD) waits on an upstream fix
  ([`future/0031`](docs/future/0031-lemonade-backend-integration.md)), and Ollama has no
  adapter yet ([`future/0161`](docs/future/0161-no-ollama-adapter.md)).
- **WebAssembly tool/component hosting** — designed but deferred (see
  [`docs/future/0017-wasm-component-host.md`](docs/future/0017-wasm-component-host.md)).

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
│   ├── proxenos-sandbox/           # VMs, egress, channels             (foundation)
│   │
│   ├── proxenos-pools/             # pool registry                     (v1.0)
│   ├── proxenos-backends/          # adapters: oMLX, LM Studio, llama.cpp, vLLM + hosted (v1.0)
│   ├── proxenos-recipes/           # harness recipes                   (v1.0)
│   ├── proxenos-routing/           # routing engine + aliases          (v1.0)
│   ├── proxenos-endpoint/          # brokered inference endpoint       (v1.0)
│   ├── proxenos-hcs/               # Windows HCS/HvSocket FFI binding  (v1.0, Windows)
│   ├── proxenos-hcs-helper/        # binary: LocalSystem HCS helper    (v1.0, Windows)
│   ├── proxenos-avf/               # Virtualization.framework binding  (macOS)
│   │
│   ├── proxenos-grants/            # factor-grant classes, bindings, verify path (gortyn)
│   ├── proxenos-factor/            # binary: the Linux YubiKey approval helper (gortyn)
│   ├── proxenos-piv-attestation/   # YubiKey PIV attestation decode + refusal predicate (gortyn)
│   ├── proxenos-piv-card/          # YubiKey PIV APDUs + the PC/SC transport, Linux + Mac helpers (gortyn)
│   ├── proxenos-ssh/               # ssh ProxyCommand/KnownHostsCommand client (gortyn)
│   ├── proxenos-ssh-agent-broker/  # ssh-agent protocol core: framing, allow-list, TBS, session-bind (gortyn)
│   │
│   ├── proxenos-mesh-cert/         # DeviceCert, AuthorizedSet, capability envelopes (byzantion)
│   ├── proxenos-mesh/              # supervisor, fleet inference, embedded coordinator (byzantion)
│   ├── proxenos-agora/             # base coordinator + relay persona  (byzantion)
│   ├── proxenos-root-ceremony/     # the root phone's ceremony logic, pure (Android app)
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
├── ios/                            # LLM Root: the Secure-Enclave root-key app (+ FFI shim)
├── macos/                          # the Swift approval helper (Touch ID, YubiKey) + its FFI shim
├── assets/                         # sandbox guest-image recipes
├── packaging/                      # distribution packaging (Homebrew)
├── ee/                             # commercial tier (own license): proxenos-entitlementd
├── third_party/                    # vendored p9, patched
└── tools/                          # fleet remote-gate, local-model offload, selfhost helpers
```

`proxenos-daemon` composes the full daemon: `proxenos-kernel` wires the dispatch core
(identity, capabilities, credentials, sandboxing, pools, backends, recipes, routing),
and the endpoint and mesh halves attach in the daemon binary. Library crates depend
only on the shared crates and earlier-layer crates; no circular dependencies.

## How it's built

- **Rust 2024**, MSRV `1.98` (on macOS 27, a library linked by an older compiler can
  fail to load, rust-lang/rust#157750); the toolchain itself
  is pinned in `rust-toolchain.toml`; async on `tokio`; SQLite via `sqlx` (runtime API, no
  compile-time query macros); `time` (never `chrono`). No workspace crate is published
  to crates.io — the product ships as the app bundles.
- **Sandboxing:** Firecracker (an external, version-pinned binary driven over its API
  socket) on Linux; Apple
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

## Why Proxenos?

In Ancient Greece, a *proxenos* (πρόξενος) was a citizen of one city who hosted and
vouched for travelers from another — a trusted broker who belonged to neither side. The
role was, in many cities, hereditary; [Creanza's 2024 study in the *Journal of Economic
History*](https://doi.org/10.1017/S0022050723000505) argues it materially expanded
inter-polis trade by lowering the cost of trust. Proxenos is that broker for AI coding
agents: trusted by both parties, belonging to neither. Spelling rules and the generation
codenames are in [`docs/naming.md`](docs/naming.md).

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
  (ADR 0001–0039).
- [`docs/prds/v1.0/README.md`](docs/prds/v1.0/README.md) — the v1.0 product phase plan;
  [`docs/prds/byzantion/README.md`](docs/prds/byzantion/README.md) — the Byzantion
  (mesh) phase plan, ten phases closed;
  [`docs/prds/gortyn/README.md`](docs/prds/gortyn/README.md) — the Gortyn (grant plane +
  fleet SSH) phase plan, eight phases closed.
- [`docs/user/`](docs/user/README.md) — setup guides for people running Proxenos.
- [`SECURITY.md`](SECURITY.md), [`docs/threat-model.md`](docs/threat-model.md) and
  [`docs/security-posture.md`](docs/security-posture.md) — reporting a vulnerability,
  what Proxenos protects and what it does not, and the open security items.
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
multi-user / enterprise layer is the commercially-licensed [`ee/`](./ee/) tier —
in-tree, with the entitlement service as its first crate. Its
[license](./ee/COMMERCIAL-LICENSE.md) lets you view and study that code; any other use,
running it included, needs a written agreement — see
[ADR 0010](./docs/decisions/0010-coordinator-open-closed.md).

**Commercial license.** Organizations that cannot meet AGPL's terms (e.g. embedding the
core in a proprietary product, or running a closed modified service) can obtain a
commercial license — see [`COMMERCIAL-LICENSE.md`](./COMMERCIAL-LICENSE.md).

**Trademarks.** The Proxenos name and logos are not covered by the code's licenses. See
[`TRADEMARKS.md`](./TRADEMARKS.md). The agents, model servers and services named in this
README and in the app, such as Claude Code, Pi and LM Studio, belong to their respective
owners. Proxenos is not affiliated with them or endorsed by them.

<!-- The sentence on other owners covers every agent, model server and service that we name,
     so a new one needs no change here. If one of the three examples goes, take another that
     we still name. -->

**Contributing** requires signing the project CLA — see
[`CONTRIBUTING.md`](./CONTRIBUTING.md) (outside pull requests are not accepted
yet). Third-party components retain their own licenses — see
[`NOTICE`](./NOTICE).
Everyone taking part follows the [code of conduct](./CODE_OF_CONDUCT.md).

## Who is Tayne?

Tayne is a BETA program.

AI coding agents write much of Proxenos. They work under their own GitHub account,
[@tayne-bot](https://github.com/tayne-bot), so you can see which pull requests are theirs. Tayne
opens pull requests, signs commits with its own key, and puts approved changes in the merge
queue.

Tayne cannot approve its own pull requests or create a version tag. Every pull request from
Tayne into `main` needs the maintainer's approval, and the maintainer is responsible for what
ships.
