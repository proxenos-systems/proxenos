# Byzantion — mesh phase plan (the second product generation)

> **Status:** Active — phase-1 CLOSED (2026-07-04, `0.13.0`); phase-2 CLOSED
> (2026-07-06, `0.14.0`); phase-3 CLOSED (2026-07-07, `0.15.0`); phase-4
> CLOSED (2026-07-09, `0.16.0`); phase-5 CLOSED (2026-07-10, `0.17.0`);
> phase-6 CLOSED (2026-07-12, `0.18.0`); phase-7 CLOSED (2026-07-16,
> `0.19.0`); phase-8 CLOSED (2026-07-17, `0.20.0`); phase-9 CLOSED
> (2026-07-22, `0.21.0` — writable workspace across the board; **billing
> shifted again, 9 → 10, the fourth such shift**; the lineage: the
> discovery phase was inserted as phase-5 at the phase-4 kickoff, shifting
> fleet UI and billing to 6 and 7; the Windows seat took 7 at its kickoff,
> shifting billing to 8; the Firecracker tier took 8, shifting billing
> to 9); **phase-10 CLOSED** (2026-08-07, `0.22.0` — entitlement enforcement
> LIVE on fsn1 2026-08-06; `results/M10.6.jsonl` PASS on all 27, zero
> deferrals).
> **Related:** [decisions/0005-defer-mesh-to-v2.md](../../decisions/0005-defer-mesh-to-v2.md),
> [decisions/0010-coordinator-open-closed.md](../../decisions/0010-coordinator-open-closed.md),
> [decisions/0011-device-cert-format-and-trust-chain.md](../../decisions/0011-device-cert-format-and-trust-chain.md),
> [decisions/0012-zero-knowledge-boundary.md](../../decisions/0012-zero-knowledge-boundary.md),
> [decisions/0014-trust-posture-and-recovery-reservation.md](../../decisions/0014-trust-posture-and-recovery-reservation.md),
> [decisions/0015-mesh-transport-iroh.md](../../decisions/0015-mesh-transport-iroh.md),
> [architecture/amendments/03-fleet-product-v1.md](../../architecture/amendments/03-fleet-product-v1.md)
>
> **Note (2026-11-26):** the fleet operations this phase built on
> `proxenos/a2a/1` (and its `a2a` service string and `mesh.a2a_*` audit kinds)
> moved to `proxenos/stoa/1`, `stoa` and `mesh.stoa_*` at release-readiness
> t13/104. This record is left as written.

**Byzantion** (Βυζάντιον — generation Β; poleis codenames per
[`docs/naming.md`](../../naming.md); the generation earlier docs label "v2.0") adds
multi-machine inference distribution over a direct mesh, with paid tiers tied to mesh
infrastructure costs (ADR 0005). The transport decision the v1.0 README's sketch left
open ("WireGuard vs Noise") is **resolved: QUIC/TLS 1.3 via iroh,
dial-by-`EndpointId`** (ADR 0015, Accepted 2026-07-01, with the substrate already
graduated into `crates/`).

Roadmap↔SemVer: Byzantion ships as `2.0.0`, after `1.0.0`/`1.1.0`/`1.2.0` in SemVer
order — but the *work* proceeds pre-1.0 deliberately (mesh groundwork parallelizes the
v1.x extension phases; the phase-11 precedent). Pre-1.0, a phase close bumps the next
`0.x` minor — a monotonic marker, not a phase index
([`docs/versioning.md`](../../versioning.md)).

## Phase plan

Phase-1 is the serialized trunk (the transport one-way doors); phases 2–5 build on it
in order; 6 rides the product layer; 7 completes the seat-platform matrix (Windows);
8 completes the sandbox-isolation matrix (the Linux separate-kernel tier — platform
work in the phase-7/vLLM lineage, not mesh work); 9 completes the writable-mount
matrix on top of it (host-visible workspaces on all four backends — the same
platform-work lineage); 10 (billing) rides the product layer. Detailed PRDs land
per-phase as each opens.

### byzantion/phase-1 — Mesh transport — **CLOSED 2026-07-04, `0.13.0`** ([PRD](phase-1-mesh-transport.md))

The iroh substrate made a proven transport layer: the self-hosted Custom-relay
round-trip (the promoted **ENTRY gate** — no relay traversal was demonstrated in the
spike), cert-format-freeze completion (cert-hash revocation decision, snapshot-scoped
epoch, symmetric admission enforced), the daemon-side connection supervisor
(revoked-live-connection teardown + presence/keepalive — the H8/H9 halves the seam
doesn't own), then the hardware-gated evidence (fleet H2/H4-measured/H3b-NAT; iOS H6
Secure-Enclave root) as discrete end-of-phase milestones.

### byzantion/phase-2 — Fleet coordination — **CLOSED 2026-07-06, `0.14.0`** ([PRD](phase-2-fleet-coordination.md))

The base coordinator **agora** (`proxenos-agora` — ADR 0010's one component:
cert distribution + discovery + relay, the spike relay graduated into the
workspace), membership distribution over the frozen snapshot format via
`proxenos/coord/1` (push-on-change + poll backstop + bidirectional epoch
reconciliation), the advisory NodeAddr directory (per-service capability flags —
the phase-1 forward requirement; no member IPs), a RAM-only Zero-Data-Retention
posture, the first mesh audit kinds (43 → 46), `ee/` scaffolding, and the
Proxenos Root epoch>1 ceremony — closing with the capstone: the M1.5 SE root
signing new epochs distributed by agora and fsn1 graduating to SE + `Production`
permanently. Four milestones; close version `0.14.0`. All seven planning forks
operator-ratified 2026-07-04 (the PRD's resolved-decisions ledger).

### byzantion/phase-3 — Cross-machine identity and audit — **CLOSED 2026-07-07, `0.15.0`** ([PRD](phase-3-cross-machine-identity.md))

`Requestor::FleetPeer` made real: the signed cross-host capability envelope
(`future/0022` — a new domain-separated signed artifact under the DeviceCert's
third distinct key slot, golden-vectored from birth), the typed `Requestor`
(`future/0040`'s named trigger fires), and the mesh ingress into dispatch —
`proxenos/a2a/1` bound with the first cross-node operation, an envelope-gated
cross-node audit read wrapping the SAME grant the local gate demands (the
v1.0/8r seat-boundary rule discharged from paper: per-principal auth is the
mesh ingress, never the host listener). The fleet re-keys at epoch 4 (ceremony
request v2 — capability keys required per member); the m34 capstone records the
cross-node call under `Production` + the SE root with FleetPeer attribution on
the serving seat's chain. Audit kinds 46 → 49 at the 3.2 code commit. Four
milestones; close version `0.15.0`. All six planning forks operator-ratified
2026-07-05 (the PRD's resolved-decisions ledger).

> **Later (2026-11-16, #859):** LLM Root now accepts a ceremony member that
> holds no capability key. It mints that member's certificate with an empty
> capability slot, and it refuses a request that drops the recorded key of a
> member that stays in the mesh. A request can still drop a key by removing
> the member and adding its endpoint back as a new member: the approval
> screen warns when both are in one request, and shows no warning when the
> re-add comes in a later request (owed t9/51). A seat-side rule that a
> keyless member may only coordinate is planned, not built. The text above
> is left as it stood at this close. Recorded in the rulings ledger as
> rr-keyless-approval-1 and rr-keyless-c-1.
>
> **Later (2026-12-27, #1120):** LLM Root now also warns when the re-add
> comes in a later request, and names the last holder of every new or
> changed endpoint and capability key. It can't name one that a member
> gave up before the phone's key history starts; where it names nobody,
> the review says from which epoch on it holds earlier keys, or that it
> has no member list. Recorded in the rulings ledger as
> rr-operator-readd-later-3.

### byzantion/phase-4 — Fleet-aware routing — **CLOSED 2026-07-09, `0.16.0`** ([PRD](phase-4-fleet-aware-routing.md))

The routing engine generalizes off `host = local`: cross-node pool visibility
P2P over a2a (`CrossNodeBackendView` finally constructed — `endpoint_url` never
crosses a node boundary; the fleet view RAM-only, `device_uuid`-keyed), mesh
presence + path RTT as ADVISORY routing inputs (the locality factor splits into
sovereignty + network-distance under a byte-identical neutrality property for
no-mesh candidate sets), and **`proxenos/inference/1` consumed** — the
envelope-gated fleet inference data plane
([ADR 0017](../../decisions/0017-fleet-inference-data-plane.md)) under the new
`MeshInference` grant kind, with the cross-node model namespace frozen
deliberately ([ADR 0018](../../decisions/0018-cross-node-model-namespace.md),
`future/0041` Track A discharged). Four milestones; the m44 capstone close is
the phase close at `0.16.0`. Deferred with recorded triggers: session/cache
affinity (`future/0033` §4), hosted-cross-node, `PoolObserve`, envelope
renewal.

### byzantion/phase-5 — Fleet discovery & the embedded coordinator — **CLOSED 2026-07-10, `0.17.0`** ([PRD](phase-5-fleet-discovery-and-embedded-coordinator.md))

`future/0043` §1–§4 + §7 executed (re-placed here by the phase-4 kickoff —
the phase-4 PRD's ledger entry 1): the membership snapshot grows the
phone-signed **authorized-relay-set ceiling** — mesh-cert format v2, the ONE
format bump, with `future/0042`'s signature domain separation riding the
same bump for all three root-signed types
([ADR 0019](../../decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md));
ceremony request v3 (relays REQUIRED, may be empty — LAN-only explicit);
the ceiling enforced seat-side with mutable `relay_selection` beneath it,
static relay/coordinator config demoted to bootstrap + override
(within-posture changes apply live, zero restarts); and the coordinator
SERVING half embedded in proxd behind `serve_coordinator` — the phase-2
`register()` tripwire retired deliberately, the
ZDR-inside-a-persistent-daemon guard designed FIRST and passed
([ADR 0020](../../decisions/0020-embedded-coordinator-serving-in-proxd.md);
the relay half NEVER enters proxd). Five milestones; the m55 capstone
(`results/M5.5.jsonl` PASS on all 12 — three real SE ceremonies 9/10/11 under
`Production` + the durable M1.5 root, a real second relay region (hel1)
authorized then de-authorized by phone alone with zero seat config edits/
restarts, the embedded coordinator distributing epoch 10 with fsn1's agora
stopped) is the phase close at `0.17.0`; audit kinds STAY 51. Deferred with
recorded triggers: multi-region agora identity (§3 — a real second agora
region), relay entitlement (§5 → phase-7), the selection UX (→ phase-6),
agora OCI packaging.

### byzantion/phase-6 — Fleet UI — **CLOSED 2026-07-12, `0.18.0`** ([PRD](phase-6-fleet-ui-and-relay-selection.md))

The fleet comes into the control-plane app: the mesh-status read
(`query_mesh_status`, IPC tag 98 — the phase's ONE wire addition,
`PoolManage`-gated, RAM-only advisory; deliberately NO served-traffic
observability, the ADR 0020 posture), the always-visible Fleet pane
(peers with live presence/health/paths on a fast poll — the operator's
"fairly live offline" requirement; relays; coordinator), the
relay-selection editor discharging `future/0043` §2 the reversible way
(a key-scoped `config.toml` write + restart offer — the daemon gains no
write surface; the live-reload upgrade recorded as `future/0045`,
[ADR 0021](../../decisions/0021-fleet-ui-daemon-contract.md)), and
ceiling-only ceremony compose (the m55 by-hand workflow surfaced;
member churn stays CLI). Five milestones; the m65 capstone
(`results/M6.5.jsonl` PASS on all 10 gating criteria, ZERO deferrals —
macOS AND Linux both ran) closed the phase at `0.18.0`; audit kinds
STAYED 51. All seven planning forks operator-ratified 2026-07-10 (the
PRD's resolved-decisions ledger); the close text is in the PRD 6.5
section.

### byzantion/phase-7 — The Windows seat — **CLOSED 2026-07-16, `0.19.0`** ([PRD](phase-7-windows-seat.md))

Windows parity: the fleet's third seat platform. Discharges the standing
`future/0036` deferral in BOTH halves (keyring `windows-native` credential
custody + the mesh-keyfile owner-scoped-ACL arm), pays the `future/0047`
control-channel-host extraction as milestone 1 (the backend twins
de-duplicated in the phase that validates on all three platforms anyway),
brings `--features mesh` to Windows for the first time (compile debt + a
hosted check/clippy CI lane), and closed with the m74 capstone
(`results/M7.4.jsonl` PASS on all eight arms, zero deferrals): Mjolnir a
PERMANENT fleet member by phone-signed ceremony (`Production` + the SE
root, epoch 14) with mesh inference over `proxenos/inference/1` recorded
BOTH directions — Windows consuming AND Windows serving. Scope ratified
2026-07-13 (billing shifted 7 → 8, the second such shift); four
milestones; closed at `0.19.0`; audit kinds stayed 51. Close texts in the
PRD milestone sections.

### Patch items (between phase closes)

- **vLLM backend** (`0.19.1`, closed 2026-07-16; PRD
  [`vllm-backend.md`](vllm-backend.md) + design notes): the third local
  engine and the first CUDA-class GPU server backend — the long-reserved
  `BackendKind::Vllm` activated (`VllmAdapter`, dual-flavor, `Pinned`
  always-`Resident`), the `flavor_admits_kind` silent-unroutability trap
  closed, and the flagship recorded live on Odin (in-sandbox Claude Code →
  daemon → vLLM `/v1/messages` on gpt-oss-120b). Cited `vllm/M1`–`M4`;
  kinds stay 51; zero wire change.

### byzantion/phase-8 — The Firecracker micro-VM tier — **CLOSED** (2026-07-17, `0.20.0`) ([PRD](phase-8-firecracker-microvm.md))

Linux separate-kernel parity: the third VM twin. A `FirecrackerBackend`
behind the frozen `SandboxRegistry` (one micro-VM per sandbox; the
hybrid-vsock muxes carrying the unchanged 52000/52001/52002 split, control
riding the byzantion/7.1 `control_host.rs`), the production virtio-delta
guest kernel + RO ext4 rootdisk on the existing image pipeline,
capability-scoped isolation tiers (`SandboxKindRequest::NativeVm` floor
semantics — the ONE wire change, an append-only enum value; the
`SandboxLifecycle` allowed-tier bound), the seeded harness recipes flipping
to the VM tier (no global default flip — youki stays first-class for
KVM-less hosts and Bind-mount recipes), and the m85 capstone: the recorded
brokered flagship inside a Firecracker sandbox on Odin. Spike-validated
2026-07-16 (GO 5/5, unprivileged, 0.68 s boot —
[ADR 0023](../../decisions/0023-linux-microvm-firecracker-backend.md) +
[`0023-evidence/`](../../decisions/0023-evidence/)); six milestones; close
version `0.20.0`; audit kinds stay 51.

### byzantion/phase-9 — Writable workspace across the board — **CLOSED** (2026-07-22, `0.21.0`) ([PRD](phase-9-writable-workspace.md))

Host-visible writable role mounts on every backend, closing the two recorded
gaps on the shipped happy path: the Firecracker tier gained 9p-over-vsock host
shares (a daemon-served 9P2000.L per sandbox on the new mux range
52003–52006 — Firecracker itself unmodified; Cloud Hypervisor recast as the
measured perf revisit), and the Windows tier executed `future/0037` in full,
shares-first (HCS Plan9 shares — host-served, port 564, scoped SDDL — then
the RO ext4-in-VHDX rootdisk retiring the fat initramfs, removed at 9.10).
One shared guest branch (`proxenos.mount9p.<i>` tokens) serves both; the
mount facts became audit records on `sandbox.created`/`recipe.launched`
(kinds stay 51); the byzantion/8.3 realization seam went per-launch (9.5)
preserving the zero-config VM scratch launch; 9.11 added the
`allow_writable_binds` capability axis (the phase's one wire addition —
`optional bool` on the tag-26 grant, absent ⇒ maximal). The merge gate held:
recorded flagships with real writable workspaces on Odin
(`results/M9.6.jsonl` + the 9p benchmark) AND Mjolnir
(`results/M9.10.jsonl`, the VHDX guest at 1 GiB), plus the 9.2 youki/AVF rw
twins. ADR
[0026](../../decisions/0026-writable-host-mounts-across-vm-tiers.md)
(Accepted; ratified at 9.0, 2026-07-20) + ADR
[0027](../../decisions/0027-9p-symlink-creation-containment.md) (9p symlink
creation under target containment); close texts in the PRD milestone
sections.

### byzantion/phase-10 — Billing & subscription — **CLOSED** (2026-08-07, `0.22.0`) ([PRD](phase-10-billing-and-subscription.md))

Relay entitlement with zero customer identity, **subscription-or-nothing**
([ADR 0028](../../decisions/0028-relay-entitlement-and-subscription-tiering.md)):
$2.99/mo · $29.99/yr per mesh (14-day introductory trial) for
Proxenos-managed relays; else BYO relay; else LAN-only — NO free/throttled
Proxenos-relay tier (`future/0046` §2–§4 descoped to a binary admission
check, preserved there as the recorded fallback; ADR 0005's pricing
precondition held against phase-1's H3c numbers). The voucher (P-256,
domain-separated, golden-vectored from birth; carries the full SEC1 root
key) is minted by the first `ee/` crate — `proxenos-entitlementd`, the
StoreKit-in-Root rail under a bounded-egress exception, Apple holding ALL
customer identity, the rail-agnostic store (Stripe later) — and validated
offline in the AGPL agora gate: `root_pub_hash → MeshSlot` multi-tenancy,
admission = voucher AND membership with NO exempt path (the config pair
recast to membership bootstrap; the operator's own mesh rides the `comp`
rail — operator-granted, time-limited $0 subscriptions, the
friends/family/beta path), the {7 d validity / daily refresh / 24 h
slack} expiry triple. Zero new wire
surface — audit kinds stay 51; the tag-98 four-field append is the one UI
signal. Capstone: the recorded fsn1 traversal under `Production` + the SE
root with a sandbox payment leg (`results/M10.6.jsonl`); App Store go-live
rides the ADR-0009 go-public gate. Closed at `0.22.0` (2026-08-07; the
capstone record is `results/M10.6.jsonl`, the flip 2026-08-06T05:25:34Z).
