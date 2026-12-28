# Sandboxing architecture

How Proxenos runs untrusted agentic harnesses, and — the focus of this
document — how a sandbox reaches the daemon without being able to escalate
to the daemon's own authority. The threat model and the daemon-access
containment model below were established by
[ADR 0007](../decisions/0007-sandbox-session-authority-hardening.md); the
backend internals (seccomp, landlock, cgroups, AVF) are summarized here and
expanded as the phase-4 documentation pass lands.

## Backends

A sandbox is a unit of isolated execution with a host-OS-native implementation,
composed behind the [`SandboxRegistry`](capabilities.md) trait
([`registry_impl.rs`](../../crates/proxenos-sandbox/src/registry_impl.rs)):

- **Linux** — a Firecracker micro-VM, reached over hybrid
  vsock ([ADR 0023](../decisions/0023-linux-microvm-firecracker-backend.md)).
  It is Linux's only tier
  ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)).
- **macOS** — an Apple Virtualization Framework VM (`proxenos-avf`), reached over
  a per-VM virtio-vsock listener.
- **Windows** — a Linux virtual machine of the Host Compute Service, reached
  over HvSocket.
- **WASM** — a Wasmtime instance (deferred to milestone 4.6).

The native backends are `cfg`-mutually-exclusive; the registry holds the
host-OS backend behind a per-target type alias, and on Linux the micro-VM
backend beside it.

**proxd starts no container.** The code of the former Linux container tier
(youki, `backend/native_linux.rs`) is still in the tree, uncalled, until a later
change removes it. What this document says below about the container tier
describes that code, not a sandbox that anyone can start.

### Filesystem mounts

The spec's `Mount` kinds (`Bind{readonly}`, `Tmpfs`, `DaemonSocket`,
`InferenceSocket` — v1.0/phase-7 — and `AgentSocket{capability_id}` —
gortyn/3.2) are realized per-backend, a four-backend
matrix as of byzantion/phase-9 (ADR 0026 — writable host `Bind`s on every
tier; a backend that cannot realize a mount refuses TYPED at create, never a
silent drop; a writable `Bind` is capability-gated, byzantion/9.11):

- **Linux (youki)** — `libcontainer` applies them as OCI mounts (a bind, RO via
  the `ro` option; a tmpfs; or the daemon-socket directory bind). A `Bind` whose
  source is not a folder or a regular file, or that proxd cannot check, is
  refused `bad_request` at create. `AgentSocket`
  rides that same control-directory bind: the per-sandbox `agent.sock` appears
  at `/run/proxenos/agent.sock` and the backend sets `SSH_AUTH_SOCK` to it (a
  recipe env entry naming `SSH_AUTH_SOCK` conflicts and refuses `bad_request`).
  The backend also emits `PROXENOS_LANDLOCK_{RO,RW}_PATHS` so the entrypoint's
  landlock pass confines the container to the declared writable paths,
  beneath its read-only rootfs mount (`docs/future/0277`).
- **macOS (AVF)** — each `Bind` becomes a virtio-fs share
  (`VZVirtioFileSystemDeviceConfiguration` through `proxenos-avf`, tag `proxenos_mount_<i>`; the host
  directory attached `read_only` for RO binds) and each `Tmpfs` a guest tmpfs.
  The per-sandbox mount plan rides the kernel cmdline
  (`proxenos.mount.<i>=<tag>:<guest>:<ro|rw>`, `proxenos.tmpfs.<i>=<guest>:<size>`)
  and the guest entrypoint (`mount_shares_from_cmdline`) mounts each at boot, as
  PID 1, before any exec. `DaemonSocket` is **skipped** — the guest reaches the
  daemon over vsock, and the shared host socket is never bind-mounted into a
  sandbox (the structural-closure rule below). `AgentSocket` (gortyn/3.3) is
  the fourth per-VM vsock listener, 52007, installed from the create plan iff
  the directive is resolved and the agent sink available: the guest's
  `/run/proxenos/agent.sock` is the entrypoint's relay arm over it, on the
  per-sandbox `/run/proxenos` tmpfs the backend synthesizes
  (`proxenos.tmpfs.<i>=/run/proxenos:<bytes>`) for every AVF sandbox — the
  mountpoint is the `/sbin/proxenos-init` trampoline's `mkdir` (the initramfs
  tmpfs shadows a baked directory). Mount destinations must be
  pre-provisioned mount points in the guest image (`/workspace`, `/scratch`): the
  rootdisk is read-only, so the entrypoint cannot create mount points at boot, but
  `mount` overlays an existing empty dir even on a RO rootfs. Arbitrary guest
  paths would need a writable-root overlay (which would relax the RO-rootfs
  posture) — deferred.
- **Linux (Firecracker)** — each `Bind` is served in-daemon as
  9P2000.L (the vendored `p9` crate, `backend/fc_shares.rs`) over one
  per-share hybrid-vsock mux listener (`52003`–`52006`, `MAX_P9_SHARES = 4`);
  for a read-only `Bind` the server refuses every change (`EROFS`) and the
  thread's landlock rule allows reading alone. Each serving
  connection runs on a dedicated landlocked `std::thread`, which confines every
  open, create, remove, rename and link; fail-closed on landlock-less kernels.
  One connection per share for the VM's life. A listing leaves out a name that
  is not valid UTF-8 (one WARN per share) and a file that vanishes meanwhile.
  The guest mounts via the `proxenos.mount9p.<i>` cmdline branch (`trans=fd`,
  `cache=mmap`); symlink CREATION is admitted under the ADR 0027
  target-containment policy.
  `AgentSocket` (gortyn/3.3) is the `v.sock_52007` mux, bound before
  `InstanceStart` iff the directive (an unrequested channel has no listener)
  and served by the container tier's own accept loop; `/run/proxenos` is a
  backend-synthesized tmpfs over the rootdisk's baked directory and in the
  guest's landlock RW set unconditionally.
- **Windows (HCS)** — each `Bind` becomes a vp9fs Plan9 share that the
  helper adds to the started VM with the user's own token, without admin
  rights: the PLATFORM serves, with that user's rights, and the daemon runs
  no file server. A folder that the user may not open fails the create. ALL
  of a UVM's shares mux on HvSocket port 564,
  distinguished by `AccessName` (the 9p `aname`); flags
  `LinuxMetadata | CaseSensitive | UseShareRootIdentity (| ReadOnly)` —
  rw→28, ro→29 (RO admitted,
  enforced host-side by vp9fs). Same guest `proxenos.mount9p.<i>` branch as
  Firecracker (dial CID 2:564 over hv_sock). `AgentSocket` is **refused
  typed** at two doors with one text (`WINDOWS_AGENT_SOCKET_REFUSAL`: the
  registry's Windows-only platform door and the codec translator) — PRD
  decision 8.

**Read-only holds for the share, not for the folder.** The shares of a sandbox are
served apart, and none knows of the others. Where a writable one reaches files that a
read-only one shares too, for example `/project` writable and `/project/.git` read-only,
the sandbox can change them through the writable one. If the read-only one is mounted
inside the writable one, it covers them. On Linux the guest's own protection has to be
broken before that cover comes off; on macOS and Windows root in the guest can probably
take it off (read in the sources, not tried). Nothing warns of such a pair.

Reading leaves its own traces, on Linux as anywhere: it can move a file's access time, it
takes the bytes out of a named pipe in the folder, and on a device node it does whatever
the device does.

AVF and Firecracker reserve the declared `/run/proxenos` guest path for this
platform tmpfs. Before starting a VM, either backend refuses `Bind` (read-only
or writable) and `Tmpfs` destinations equal to, above, or below that path as
`bad_request` through `InvalidSpec`. Comparison is
component-wise after folding `.`/`..` and the shipped `/var/run` → `/run` alias
while walking the path: `/var/run/..` is `/`, so it is also refused. A neighbor
such as `/run/proxenos-data` is outside this reservation. The declared-path
check does not resolve arbitrary symlinks in guest shares or consult the host filesystem.

On the read-only-root VM tiers (FC + HCS) the recipe ROLE mounts split per
`launch_realization` (byzantion/9.5/9.10; the harness image since
2026-10-20): harness → the recipe's harness image, kept for later launches, or
guest tmpfs when the launch's lifecycle does not admit `allow_writable_binds`;
workspace → share iff a host path is supplied, guest tmpfs otherwise.

**AVF enforces read-only at the mount/device layer, not in-guest.** A write to
the RO rootdisk or a RO virtio-fs share is denied with `EROFS`, where the Linux
backend's landlock denies with `EACCES`. The AVF guest deliberately applies
**neither landlock nor seccomp**: landlock would be redundant (every write-denial
surface is already RO at a lower layer, and the RO path list keeps `/` readable,
so it adds no read confinement) and there is no libcontainer to apply a seccomp
profile. On AVF the hardware VM boundary + the RO rootdisk + RO virtio-fs shares
are the isolation; in-guest seccomp/landlock as defense-in-depth on top of the VM
remain a separate, deferred decision
([future/0011](../future/0011-macos-security-probe-parity.md)).

## The daemon socket is the harness's only outbound surface

Per [Amendment 06](amendments/06-platform-with-sandboxed-harnesses.md), a
sandboxed harness has no ambient network, filesystem, keychain, or host-process
access. Everything it obtains from the platform arrives over the daemon channels
of its own sandbox (control, network egress, inference): vsock on macOS and in
the Linux micro-VM, and HvSocket on Windows:

- **Credentials** arrive as environment variables, resolved by the daemon via
  `Broker::use_handle_from_sandbox` and pushed over the control channel as a
  `CredentialEnv` frame (`sandbox_control.proto` tag 12). The harness never
  calls a credential RPC and never sees a handle.
- **Inference** (v1.0 phases 6–7) is a daemon-served, origin-attributed
  OpenAI-compatible HTTP proxy — not a capability-gated session.
- **Audit** of a harness's operations is emitted by the daemon, attributed to
  the sandbox.

A v1.0 sandboxed harness therefore needs **no** capability-gated daemon session
of its own.

## The sandbox SSH-agent socket (gortyn/3.2)

A recipe launch gets one more channel iff the recipe declares
`agent_brokering`: `recipe_launch` pre-issues the presence grant
(`CapabilityGrant::AgentBrokering`, tag 28 — presence plus, since
gortyn/phase-6, the approval axis `deny | prompt` at exactly the recipe's
`agent_approval` rung, `deny` when absent; the signature scope is the
factor-signed `ssh-signing` grant's), `resolve_launch` appends a
`Mount::AgentSocket { capability_id }` directive, and the Linux backend binds
a private per-sandbox `agent.sock` (0600) in the control directory, exposed
as `SSH_AUTH_SOCK=/run/proxenos/agent.sock`. The daemon IS the agent the
sandbox talks to, and is itself a client of the operator's upstream agent
(`ssh_agent_socket` in `config.toml`; unset ⇒ an opted-in launch answers
`unavailable`). `recipe_launch` is the only automatic issuer of tag 28;
the grant is never template-seeded. An authorized holder of `CapabilityIssue`
can also explicitly mint the grant and pass it to raw `SandboxCreate`, which
checks the same presence authority and cannot claim recipe provenance.
Private keys never enter the daemon or the sandbox; the sandbox sees
identities and signatures only. Per PRD decisions 2–6
(`docs/prds/gortyn/phase-3-ssh-agent-brokering.md`):

- **Message allow-list.** `REQUEST_IDENTITIES`, `SIGN_REQUEST`, and the
  `session-bind@openssh.com` / `query` extensions; everything else — add,
  remove, smartcard, lock — answers `SSH_AGENT_FAILURE` with an
  `agent.request` row. Every to-be-signed blob is parsed (classic userauth,
  hostbound userauth, SSHSIG) and refused if malformed; the daemon never
  signs opaque bytes.
- **The identities filter.** The answer to `REQUEST_IDENTITIES` is (the keys
  the seat's `ssh-signing` grants cover) ∩ (what the upstream lists) under
  the `on` posture; under `off` and `audit` it is the upstream's full list.
  Every key's comment is rewritten to its `SHA256:` fingerprint — no
  operator metadata (file paths, token labels) crosses. Since gortyn/phase-6
  the LOCAL door, at `on` only, also lists the keys a human-in-loop
  allowance covers, in three tiers (standing only, then keys both kinds
  cover, then allowance only; upstream order within a tier), and a key an
  allowance covers carries a fixed pointer after its fingerprint: `proxenos:
  some uses may need human approval; why: /run/proxenos/agent-refusal` for a
  sandbox that may ask, `proxenos: some uses may not be available to this
  sandbox; why: …` for one that may not. Since `future/0214` every other key
  the LOCAL door lists, and every key at `off` and `audit` (upstream order),
  carries the second pointer: protocol restrictions refuse at every posture,
  and OpenSSH prints the comment in its signing-failure line when no
  `IdentityFile` names the key. The `proxenos/ssh-agent/1` tenant and the
  forwarding door keep plain fingerprints. An empty answer is a state, not an error.
  The filter is a courtesy to the client, never the authorization: a
  `SIGN_REQUEST` naming an unlisted key is refused exactly as any uncovered
  request is.
- **The forwarding taint.** A `session-bind` with `is_forwarding` set is
  refused (`SSH_AGENT_EXTENSION_FAILURE`) AND taints the connection: every
  later request on it fails. OpenSSH sends that bind first on every
  forwarded-agent channel and forwards anyway when it fails, so the taint,
  not the refusal, is the control — a sandboxed `ssh -A` re-exports nothing,
  by design.
- **Destination binding.** A signature's destination is the host KEY carried
  by the hostbound blob or by a verified `session-bind`; the shared signing
  verifier checks it against the grant's fingerprints. The network rows
  (host:port, at the egress listener) and the agent rows (host key)
  correlate by sandbox and time, not cryptographically.
- **The `IdentityAgent` qualifier.** OpenSSH reads the user config before
  the system config and keeps the first value it obtains, and a global
  `IdentityAgent` silently overrides `$SSH_AUTH_SOCK`. An operator bind
  mounting a `.ssh` directory whose config carries `IdentityAgent` into an
  agent-brokered sandbox therefore shadows the brokered socket — the G1
  gate's qualifier. Create WARNs (advisory, the N12 shape) on a `.ssh` bind
  into an agent-brokered sandbox, read-only binds included (ADR 0037; a
  writable one names both hazards) — pinned by
  `agent_brokered_sandboxes_warn_on_ssh_binds_read_only_included`. With or
  without the broker, a read-only one also WARNs that the sandbox can read the
  private keys there.
- **Attribution by listener, never by peer credential.** The per-sandbox
  `agent.sock` attributes every request to the sandbox whose control
  directory holds it; nothing reads `SO_PEERCRED`. A process at the daemon's
  own uid that opens the socket from the host is therefore recorded as that
  sandbox — an attribution boundary against OTHER sandboxes (only a
  sandbox's own control directory is mounted; the `sandbox-sockets/` parent
  never is by the platform, and an operator `Bind` that hands it over —
  any bind overlapping the daemon's state directory, read-only included —
  WARNs at create as the N12 net's third hook, `state_dir`; read-only mounts
  still permit socket connections), not against the
  operator's own uid, which already holds the
  operator's unfiltered upstream agent, of which the brokered door is a
  strict subset (allow-listed message types, parsed TBS, destination check,
  forwarding taint, identities filter): no authority is gained, only a
  name laundered into the fleet-readable audit. Peer-pid gating would break
  the door (`ssh` is a grandchild of the sandbox init; `Attribution` maps
  one init pid per sandbox) and is theatre at this trust level; the
  inference listener ratified the same rule; the G1 rig drives revocation
  from a host-side client on the socket for exactly this reason.
- **The client plumbing (ADR 0037; the Linux backend writes at gortyn/3.2,
  the VM backends deliver by the `SshClientFiles` control frame at 3.3).**
  For every `DnsAllowList`
  sandbox with a control directory the daemon writes two world-readable
  files into that directory beside the sockets — the directory bind is
  already `ro` from the guest, so they need no mount and no landlock entry
  of their own, and being config rather than workspace they are never
  recorded in `mount_records` — and the image's
  `/etc/ssh/ssh_config.d/proxenos.conf` `Include`s the first:
  `/run/proxenos/ssh_config` (`Host *` → `ProxyCommand
  /usr/local/bin/proxenos-agent-entrypoint --egress-connect %h %p`, a
  stdio↔CONNECT pump to the in-guest relay; `GlobalKnownHostsFile
  /run/proxenos/known_hosts`; `UserKnownHostsFile /dev/null`;
  `StrictHostKeyChecking yes`; `IdentityAgent /run/proxenos/agent.sock` iff
  the socket is present) and `/run/proxenos/known_hosts`, DERIVED from the
  daemon user's `~/.ssh/known_hosts` + `/etc/ssh/ssh_known_hosts` filtered
  to the recipe's declared `(host, effective port)`s — plain and
  `[host]:port` forms by OpenSSH lookup matching, including the single
  terminal-dot alias accepted by policy. Negation is per lookup token,
  and overlapping wildcard lines retain their applicable revocations.
  Hashed `|1|` lines match exact names by HMAC-SHA1. An opaque hashed
  `@revoked` line suppresses all wildcard provisioning; exact destinations
  remain provisioned as exact tokens so a retained `*` cannot restore that
  wildcard trust. Exhausting the bounded wildcard matcher empties the whole
  derivation rather than risking an unchecked revocation. Both gaps WARN at
  create. `@cert-authority` / `@revoked` markers and constraining negations
  stay with retained lines; unmatched positive aliases are trimmed.
  **A declared fleet seat is not derived from the operator's store**
  (gortyn/5.2 P5-3b). The daemon's pin store is its ONLY positive source:
  `SeatPinLookup` queries it once per declared seat at create, on the youki,
  AVF and Firecracker tiers, and the seat's guest line is the pin line as
  written. The operator's store contributes only `@revoked` lines for a
  seat. In a policy declaring a seat, a kept operator positive
  (`@cert-authority` included) that would match `<uuid>.mesh` or
  `<uuid>.mesh.` crosses with `!<uuid>.mesh,!<uuid>.mesh.` appended for EVERY
  declared seat. That is a guard, never a removal, so the line's ordinary
  trust and blocking are unchanged. A seat-matching hashed positive is
  withheld. An unpinned seat gets no line and WARNs; a pin-store fault is its
  own WARN. The egress proxy refuses both again at the CONNECT
  (`mesh_seat_unpinned`, `internal`) and verifies the served keys against
  the pins at the dial.
  An empty derivation is a state: the unmodified
  client fails closed ("Host key verification failed") and the operator's
  remedy is on the host. For an ordinary destination, connect once or
  `ssh-keyscan` into their own store. For a fleet seat, run `ssh <uuid>.mesh`
  once from the host (the host door pins it), then relaunch the sandbox.
  Never `StrictHostKeyChecking no`, never a sandbox-side
  trust-on-first-use. The symmetry is the design: the agent socket supplies
  the operator's KEYS ∩ the grants; the known_hosts file supplies the
  operator's HOST TRUST ∩ the network policy. The stanza is convenience
  for the unmodified client and bounds nothing — the egress proxy and the
  signing broker's destination check are the controls. (As built, it is
  not even overridable from inside a container sandbox — nor, as gortyn/5.4
  observed live, an AVF one: OpenSSH resolves `~/.ssh/config` from the
  passwd entry of uid 0, `/root`, which is read-only on both tiers, not from
  the writable `HOME=/harness`. A guest-side `Host` alias therefore rides
  `ssh -F <file>`, where the file holds the alias FIRST and then `Include
  /etc/ssh/ssh_config`, which keeps the stanza; see `harness-recipes.md`
  §"Declaring a fleet seat".)
  On the VM tiers the SAME `plan_plumbing` output — the derivation is
  shared code, never forked — crosses as ONE `SshClientFiles` control frame
  (tag 17) at handshake step 5b, after `CredentialEnv` and before the
  channel is exposed to `exec_in`, bounded by the 16 MiB frame cap (an
  over-cap derivation refuses `unavailable` at create, naming both files
  and both sizes; the tmpfs is sized so the cap is the one limit); the
  entrypoint writes `known_hosts` FIRST, then `ssh_config`, each
  temp+rename at 0644 on the `/run/proxenos` tmpfs, stopping at the first
  failure so the initial install cannot publish a stanza without its trust
  store. The daemon sends the frame once; repeated frames would not make the
  two renames a transaction. An initial write failure leaves `ssh` with no
  ProxyCommand and no ambient network, fail-closed. Unlike the container's
  read-only control-directory bind, the VM tmpfs is writable by guest root,
  which can modify or replace both files. The AVF and Firecracker images carry
  the same `ssh_config.d` Include and a `/usr/local/bin/proxenos-agent-entrypoint` symlink
  to its `/sbin`
  install, so the stanza bytes are identical on every tier.
  Pinned by `derive_known_hosts_table` and the revocation, lookup-token,
  terminal-dot and matching-budget regressions (real `ssh-keygen -H`
  vectors), and
  `plan_plumbing_injection_table` (`DnsAllowList` → both files, every
  other mode → none; `IdentityAgent` iff the agent socket).
- **Why an egress connection was refused (`future/0214`).** A refused
  CONNECT answers `HTTP/1.1 403 Forbidden (proxenos: <reason>; why:
  /run/proxenos/egress-refusal)` with no body (`502 Bad Gateway` for
  `dns_resolution_failed`), where `<reason>` is a registered network denial
  reason, never a host. npm, go, pip and `curl -v` print that reason phrase;
  curl, git over HTTPS and cargo do not, so the same refusal also writes a
  line to `/run/proxenos/egress-refusal`: one line per (host group,
  reason), `proxenos-egress-refusal/1 at=<RFC 3339 Z> group=<group id or
  unlisted> reason=<registered> meaning="<gloss>"`, in a fixed order, the
  latest `at` per line. The group is the named egress group the destination
  belongs to on port 443, or `unlisted`; a host never appears, so a flood to
  unlisted hosts is one line. `at=` is the HOST clock floored to the whole
  second. On the container tier that is the sandbox's own clock; on a VM
  tier the guest's clock may differ from it by an unmeasured skew, so
  comparing `at=` with a guest-side attempt time is only as reliable as the
  guest's clock sync. It is never the SSH notice's file: a
  background egress refusal cannot replace `agent-refusal`, which keeps one
  line per (key, reason), the newest first (`invariants.md`). The container
  tier writes it into the read-only control directory before the refusal is
  answered; AVF and Firecracker get it as control frame tag 21, which may
  land just after the answer (as tag 18's SSH notice may). HCS gets no file yet: its guest has a read-only
  root and no `/run/proxenos` tmpfs, so there a refusal names its reason with
  no `why:` pointer (`owed/release-readiness/t13/52`). A refusal decided
  after `allowed` (a `.mesh` dial failure: `403 … mesh_target_refused` or `mesh_host_key_unverified`, `502 …
  mesh_dial_failed`; a revoke during the connect) names its reason in the
  status line only. On a VM tier any guest process can write `/run/proxenos`,
  so the files are unforgeable only from outside the guest
  (`owed/release-readiness/t13/49`).
- **Audit.** `agent.request` (one row per judged request: parsed context,
  posture, grant reference, `client_capability`, timing) and
  `agent.connection_closed`; the `ssh-signing` verdicts land as
  `grant.allowed` / `grant.denied`. A forward cancelled by teardown between
  the verdict's detached spend and the upstream reply leaves no
  `agent.request` row (the door's module doc records it).

The VM backends realize the directive since gortyn/3.3 — AVF as the per-VM
vsock 52007 listener, Firecracker as the `v.sock_52007` mux, ONE uniform
number so the guest ABI stays constants-only — each the one production
`AgentScope` constructor on its tier, listener-side, fixed at create; the
guest half is the entrypoint's relay arm (`PROXENOS_AGENT_LISTEN`, VM
transports only), which adds no authority and whose absence fails closed;
the create-time gate (a sink with an upstream, a resolved presence
capability, else `unavailable`) is the container tier's, hoisted. The broker
runs at most 32 connections and queues 32 more per sandbox; it drops refused
pushes. That limit does not bound guest relay threads or vsock dials before
admission, and the guest has no connection cap. The AVF transport's accept
callback is bounded in front of the broker at the broker's own queue depth
(`proxenos-avf` holds at most the depth its consumer passes per
port — each port's backlog is its daemon-side consumer's admission depth:
1 handshake on control, 256 egress tunnels, 16 inference, 32 agent — and
refuses beyond it) and each queued entry owns its duplicated descriptor —
the independent review found upstream's queue unbounded and its entries bare
integers, leaked at teardown; fixed then in the vendored patch and by construction
in `proxenos-avf` since #796 (invariants.md, the `objc2-virtualization` bullet).
When the daemon-to-client
copy ends at EOF or an I/O error, the agent relay shuts down both directions
of the guest socket, so an idle client cannot retain a worker waiting for
client input. The TCP egress and inference relays retain write-side
half-close. A Firecracker guest's relays send a client's end as data, in the
format of `pieces.rs`, because Firecracker passes a one-sided vsock shutdown on
to nobody. Bytes to the guest are plain, and there a destination that ends first
ends both directions, its client still open: what the client still sends is lost.
The tunnel closes at once when the guest's relay has read every byte by then
(measured: 2 ms after it opened). If not, the guest's kernel does not answer the
VMM's close, and the tunnel keeps its permit until the client leaves, or has sent
something more and the relay has read the rest, or until the sandbox opens another
connection more than 2 s later (seen once in CI, 8.2 s, and in 22 of 40 tunnels
opened at once on a devbox). On every
tier, if a client's bytes end while its request runs, the inference door takes the
client for gone and drops the request, unless the client had sent more bytes after
that request. An egress tunnel whose client has left can keep its permit for as
long as its destination stays open and sends nothing. G1 holds inside a booted VM
on both tiers, the per-request revocation on a connection held from INSIDE the
guest included (`results/M3.3.jsonl`).
Windows (HCS) refuses the directive typed at two doors — the guest half
would be free, the host half needs an HvSocket service GUID + SDDL in the
helper's creation document and the daemon's upstream client on a named
pipe (PRD decision 8).

## Threat model: why a sandbox cannot open a daemon session

The capability framework, seccomp, and landlock all assume the daemon does not
hand a sandboxed process the *daemon's own* authority. A latent path that broke
that assumption motivated ADR 0007:

1. **Session authority is UID-only.** The daemon resolves a connecting peer to a
   Proxenos user from its `SO_PEERCRED` UID and instantiates that user's
   role-bound capabilities. There is no sandbox-aware reduction.
2. **A Linux sandbox process presents the daemon's UID.** The user-namespace
   mapping (`oci_spec` `single_id_mapping(0, host_uid, 1)`) maps container-uid-0
   to the daemon's host UID, and `exec`'d children inherit it.
3. **The daemon trusts that UID.** The shared host listener admits any peer
   whose UID equals the daemon's.

Composed, any code inside a Linux sandbox that opened an `OpenSessionRequest`
over a bind-mounted *shared* daemon socket would resolve to the **owner** and
receive the full owner capability set — including `CapabilityIssue` and
`CredentialManage`. Combined with the (separately hardened — see below)
unconstrained issuance primitive, that is a complete escape of daemon-mediated
containment, in the stated threat model ("a compromised agent should not be able
to escalate privileges"). The path was latent (no shipped component opened an
in-sandbox session) but reachable, and Linux-specific (macOS vsock peers carry a
`uid = 0` placeholder that does not resolve to the owner).

### The structural closure: per-sandbox, control-channel-only listeners

The daemon never bind-mounts the **shared** host socket into a sandbox. Instead,
each sandbox gets its **own** daemon socket whose listener speaks **only** the
control-channel handshake protocol:

- **Linux container tier** — the backend binds a per-sandbox Unix socket at
  `${state_dir}/sandbox-sockets/<sandbox_id>.sock`, owns its accept loop, and
  bind-mounts *that* socket into the one sandbox at `/run/proxenos/daemon.sock`.
  The accept loop hands a first-frame `SandboxControlHello` to the supervisor
  handshake and **rejects every other first frame** (notably `OpenSession`).
- **macOS** — the per-VM virtio-vsock listener (`run_vsock_listener_loop`) is
  the same shape: control-channel-only, owned by the backend. macOS is the
  reference model the Linux listener mirrors.
- **Linux micro-VM and Windows** — the same shape again: one control listener
  per VM, over hybrid vsock and HvSocket.

So a sandbox's only daemon byte-path is a listener that *cannot* yield a session:
the property is structural (by construction the sandbox can never reach an
`OpenSession`-speaking listener), not a runtime check that must be remembered at
every entry point. The shared host listener stays host-client-only and rejects a
`SandboxControlHello`. The control handshake itself remains doubly
authenticated: an in-memory per-sandbox nonce plus a `SO_PEERCRED` peer-PID
attribution check.

## Issuance: `CapabilityIssue` is an owner-admin primitive (v1)

The IPC `IssueCapability` RPC is **intentionally not** delegation-bounded in v1
(ADR 0007 D2). `CapabilityIssue` is the deliberate mechanism for minting
*scoped, per-resource* capabilities the issuer does not itself hold — the
credential broker mints a `CredentialUse` per handle, and 4.8 mints a
`SandboxExec` per sandbox, this way. v1 safety rests on `CapabilityIssue` being
seeded owner-only and on D1's guarantee that sandboxes cannot open a session, so
the only holder is the host owner = trust root (for whom self-issuance is not an
escalation — unlike AWS IAM, where the principal is not root). Bounding
issue-authority for the non-root principals of v2/v3 (fleet peers, sub-agents)
needs a real delegation model and is deferred — see
[capabilities.md](capabilities.md) and
[docs/future/0006-issuance-authority-bounding.md](../future/0006-issuance-authority-bounding.md).

## Host-facing sandbox-management RPCs (4.8)

The `SandboxRegistry` is exposed over IPC to a **host** client (the owner's
CLI / harness manager) by six RPCs at `proto/ipc.proto` oneof tags **40–45**:
`SandboxCreate`, `SandboxDestroy`, `SandboxSignal`, `SandboxList`, `SandboxGet`,
`SandboxExec`. Tags 46–49 are reserved for the milestone 4.6 WASM RPCs. A
*sandboxed* process never reaches these — its only daemon byte-path is the
control-channel-only listener above, which cannot carry an `OpenSession`.

- **Capability gating.** `create` / `destroy` / `signal` require a
  `SandboxLifecycle` capability (supplied as `lifecycle_capability_id`); `exec`
  requires a `SandboxExec` capability whose name patterns cover the target
  (supplied as `exec_capability_id`). `SandboxLifecycle` is seeded to the owner
  role at workspace `0.0.3`; `SandboxExec` is **never** seeded — it is minted
  per-sandbox via `IssueCapability` (you name the patterns), the same scoped
  per-resource minting `CredentialUse` uses (see the issuance section above).
  `get` / `list` need no capability: they are owner-scoped, so a caller only
  ever enumerates their own sandboxes.
- **Ownership opacity.** Every per-sandbox op loads the row and checks
  `owner_user`; a sandbox owned by another user is reported `not_found`,
  indistinguishable from one that never existed. The registry itself does not
  enforce ownership — dispatch does, before delegating.
- **Authorize-before-reveal ordering.** `create` checks the capability *before*
  the backend-availability guard, so an unauthorized caller gets
  `permission_denied` on every host, never a leak of whether this host has a
  native backend.
- **Errors.** `map_sandbox_error_to_wire` folds every `SandboxError` onto the
  eight existing wire codes (no new codes): `NotFound`/`AlreadyTerminated` →
  `not_found`, `FeatureUnsupported`/`InvalidLimits`/`InvalidSpec`/`KindMismatch` →
  `bad_request`, `CapabilityDenied` → the capability mapper, everything internal
  → `internal`; a `None` registry → `unavailable`.
- **A limit on captured output.** An exec's report keeps the end of stdout and
  stderr, at most one IPC frame less 64 KiB together, and a launch's setup report
  at most 48 KiB; each says how many bytes were left out (invariants.md
  §Sandboxing).

The full `create → exec → destroy` lifecycle against a live container is **not**
part of 4.8: `create` needs cgroup access and `exec` needs a completed
control-channel handshake, neither available unprivileged. It landed in milestone
4.9 — the daemon-tier live e2e (`sandbox_live_e2e.rs` on Linux,
`sandbox_live_e2e_macos.rs` on macOS AVF) drives the whole lifecycle against a
real VM through a real `proxd`. 4.8's own e2e
(`crates/proxenos-daemon/tests/integration/sandbox_e2e.rs`) covers the dispatch →
capability → ownership → error layer hermetically, self-skipping the
registry-dependent assertions on a host with no native backend.

## Deferred

- **Attenuated sandbox sessions (v2).** v1 forbids sandbox-originated sessions
  outright; there is no v1 harness flow that needs one. A future
  inference-over-control-channel path, or hierarchical orchestration (a planner
  sandbox delegating an attenuated subset to an executor sandbox), would
  introduce *reduced-authority* sandbox sessions — designed deliberately when
  that need is real, not back-doored through the shared socket.
- **Issuance-bounding (v2/v3).** `CapabilityIssue` is unbounded in v1 (above);
  bounding issue-authority once non-root principals can hold it is deferred to
  the v2/v3 delegation model
  ([`docs/future/0006-issuance-authority-bounding.md`](../future/0006-issuance-authority-bounding.md)).
- **WASM (Wasmtime) backend + its docs (4.6).** The third sandbox backend is
  forward-declared (`SandboxKindRequest::Wasm` → `FeatureUnsupported`, IPC tags
  46–49 reserved) but deferred to v1.x — harnesses run in native containers/VMs,
  so it has no v1.0 consumer. Its architecture + tool-author guides
  (`docs/architecture/wasm.md`, `docs/user/wasm-tool-authors.md`, both named by
  the 4.10 PRD) land with the backend rather than documenting a runtime that does
  not exist yet.
- **In-guest seccomp/landlock on AVF (defense-in-depth).** The macOS VM boundary +
  RO mounts are the isolation today; whether to add an in-guest seccomp/landlock
  layer behind the VM is a separate, deferred call
  ([`docs/future/0011`](../future/0011-macos-security-probe-parity.md)).
