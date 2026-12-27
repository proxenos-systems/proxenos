# PRD: gortyn/phase-2 — SSH stream bridge over mesh

> **Status: CLOSED (2026-09-01 — gortyn/2.4, the real-fleet gates; workspace
> `0.25.0`).** Scope authored 2026-07-29, vetted against the tree and landed
> 2026-08-08; re-vetted and amended 2026-08-23 (planning session: phase-1
> as-built corrections, resolved open decisions, threat-model-review debts
> N5/N10/N12, ADR 0031 forward alignment), 2026-08-25 (PR #288 review:
> decision 3's match-pass annotation, the OpenSSH version floor) and
> 2026-08-26 (gortyn/2.3: the first baselines, re-collected after two review
> rounds — the G4 bracket split + the G3/G5/G6 annotations under §Increments
> and gates). Built as gortyn/2.1 (the stream bridge, PR #286), 2.2 (the
> dial door + the `proxenos-ssh` client, PR #288), 2.3 (gate instrumentation
> + local baselines, PR #289) and 2.4 (the real-fleet evaluation: the fleet
> tooling PR #291, the settle fix PR #292, then the close PR); phase-closed
> at `0.25.0` on the real fleet — sixteen criteria evaluated, thirteen met,
> three proposed brackets retained unmet as findings — verdict FINDINGS
> (`results/M2.4.jsonl`, `results/M2.4-real-fleet.md`,
> `results/transcripts/M2.4-*`). Per-gate rulings: the dated "Close
> annotations (gortyn/2.4)" list under §Increments and gates; per-item close
> texts P2-15 … P2-18a: `results/M2.4-real-fleet.md` §Close texts. Deferred,
> named (honest-close): the Windows TARGET (mjolnir, baldur — until OV
> signing) and the Windows CLIENT (untested live); baldur's enrollment (moot:
> baldur retired 2026-09-16, `docs/build/self-hosted-ci-runner-windows.md`);
> counted budgets on ssh-admission and the tag-99 spent-count read (carried
> from phase 1); coordinator carriage of grant sets (`future/0102` — takes the
> courier out of G4's delivery phase; the poll interval is the other lever);
> the `ssh` directory-service string
> (answered: none needed); VS Code Remote-SSH on the directions not run
> (frigg as target); the joint demo (Increment 2 — phase 3's); `dial_us` off
> the audit row (tracing-only, recorded); the self-run sshd TCC limitation on
> the macOS seats; `future/0076`; proxd's coloured log sinks (the collectors
> strip; the daemon-side fix is a follow-up). Owner: DD. Peer deliverable to
> [gortyn/phase-3](phase-3-ssh-agent-brokering.md) (the credential half);
> consumes the `ssh-admission` grant class from
> [gortyn/phase-1](phase-1-capability-grant-model.md).
> *Re-partition note (2026-09-04): the joint demo / Increment 2 this text
> calls phase 3's is now gortyn/phase-4's
> ([PRD](phase-4-mesh-agent-forwarding.md)); the body's phase-3 references
> are left as written.*
> *Landed at gortyn/4.6 (2026-09-23): the joint demo was recorded on the
> real fleet — [`results/M4.6-real-fleet.md`](results/M4.6-real-fleet.md)
> §The joint demo, `results/transcripts/M4.6-demo.cast`.*
> **Framing:** SSH needs a byte stream to the target and a key to
> authenticate with. The agent phase is the credential half; this is the
> transport half; fleet SSH is the composition, and the joint demo is the
> shared capstone artifact. Client-capture principle: a `ProxyCommand` bridge
> captures every SSH client — ssh, scp, sftp, rsync-over-ssh, Ansible, VS
> Code Remote-SSH — unmodified. Dial-and-splice is dumbpipe's whole job and
> people already use dumbpipe as an SSH transport; this phase is that pattern
> with admission, policy, pinning, and audit.

## Locked decisions

1. **proxd never terminates SSH.** The SSH session's own end-to-end crypto is
   preserved inside the QUIC tunnel; the double-encryption cost is accepted
   knowingly (AES-NI/ChaCha make it cheap). Structural incapacity extends to
   the SSH plane: no component of Proxenos can see session plaintext, at any
   tier, for any customer. This is the load-bearing differentiator against
   Tailscale SSH (which terminates) and the reason the audit story is
   metadata-only by construction.
2. **ProxyCommand architecture.** The ProxyCommand invokes a thin client
   binary that speaks to the local daemon over its control socket; the daemon
   resolves the target `device_uuid` → `EndpointId`, opens a fresh bidi
   stream on the **`proxenos/ssh/1`** ALPN over a per-peer cached ssh
   connection (dialed on first use — ALPN is per-connection in QUIC, so ssh
   streams ride a dedicated cached connection, never the presence
   connection; "warm" means a stream opened on a live cached connection),
   and splices stdio. Target-side proxd splices the stream to a stock sshd bound
   `ListenAddress 127.0.0.1` (default port 22 on loopback; a dedicated
   loopback instance is an operator option). Stock sshd, stock ssh, both
   ends.
   - *Naming note (deviation from the draft recorded):* `proxd` names the
     daemon binary specifically and carries no subcommands; per the naming
     conventions the client is a **`proxenos-*` binary** — RESOLVED
     (2026-08-23): **`proxenos-ssh`**, subcommands `dial` / `enable` /
     `known-hosts`. The draft's daemon-subcommand spelling is rejected.
   - *The dial door* is a new IPC RPC (tags 102+, append-only — 99 is spent on
     gortyn/1.1's installed-grants read, 100/101 are Error/Event) that follows
     the PTY-attach mode-switch pattern (tag 91): every refusal answers in
     RPC mode BEFORE the connection switches to splice framing — which, as
     planned, stays length-prefix framed on the IPC leg exactly like tag 91
     (the mesh stream goes raw after `SshAccepted`); recorded deviation from
     this decision's earlier "raw" wording, since no raw-mode precedent
     exists on the IPC surface and a terminal close frame buys clean
     teardown. It names an engine-plane capability grant (Principle 16) —
     RESOLVED (2026-08-23): **`SshDial`** at grant-variant tag 27,
     target-uuid-set-scoped, attenuable by set-subset, NOT template-seeded:
     minted per dial through the session's `CapabilityIssue` (the
     app-attach pattern), so every dial's authority is narrow by
     construction and leaves a `capability.issued` row naming the target.
3. **One-command client setup.** `proxenos-ssh enable` writes an OpenSSH
   `Include` file (`~/.ssh/config.d/proxenos`) containing a
   `Match final host` stanza for `*.mesh` (excluding shell-active host tokens)
   with `ProxyCommand` and `KnownHostsCommand`. The final pass makes a short
   alias acquire the hooks after its `HostName <uuid>.mesh` resolves. Zero
   per-host configuration thereafter.
   - *Match-pass note (amended 2026-08-25, PR #288 review):* the draft's
     single first-pass `Match host *.mesh` is SUPERSEDED by a first-pass
     block PLUS a `Match final host` block. Both are needed and neither
     alone is sufficient: the first-pass block keeps precedence for the
     direct `<uuid>.mesh` form against an operator's later `ProxyCommand`,
     while the final pass runs after `HostName` resolution and is what makes
     a short alias (`Host odin` + `HostName <uuid>.mesh`) acquire the hooks
     at all. The generated block's negative host patterns
     (``!*$*,!*`*,!*\"*``) exclude shell-active tokens for
     `ProxyCommand`'s sake ALONE — OpenSSH runs `ProxyCommand` through
     `$SHELL -c`, while `KnownHostsCommand` is exec'd directly.
   - *Suffix note:* `.mesh` is an OpenSSH `Match host` glob — ProxyCommand
     bypasses DNS entirely, so no resolver is involved. Two honesty caveats,
     recorded: `.mesh` is not an IANA-reserved TLD (a future public `.mesh`
     domain the operator also ssh'es to would be glob-shadowed by this
     stanza), and the glob claims the whole suffix on that client.
   - *Precedence note (measured 2026-08-09, session-bind survey):* a global
     `IdentityAgent` in `~/.ssh/config` — a 1Password/Bitwarden/Secretive setup
     is exactly this — **silently overrides `$SSH_AUTH_SOCK`**, with no error.
     The survey's first run recorded zero agent traffic for that reason. The
     enable flow must therefore write `IdentityAgent` explicitly in its stanza
     when phase-3's brokered socket is in play, and must not assume the
     environment variable reaches the client; `Include` ordering against a
     pre-existing `Host *` block needs checking at implementation.
4. **Host-key pinning via KnownHostsCommand.** proxd maintains a host-key pin
   store keyed by the target's **`device_uuid`** (the cert-bound identity —
   stable across transport-key rotation), populated by first-connect pin over
   the already-mutually-authenticated channel or provisioned at enrollment,
   and serves entries through OpenSSH's `KnownHostsCommand`. TOFU collapses
   to a one-time pin made under channel auth; a changed host key is a hard
   error surfaced with seat context, and the "REMOTE HOST IDENTIFICATION HAS
   CHANGED" ritual retires.
   - *The resolution chain, as resolved (2026-08-23):* the daemon resolves
     ONLY canonical `device_uuid`s — `<uuid>.mesh` → `EndpointId` through
     the verified snapshot (the advisory directory contributes relay hints
     only; nothing on the wire carries names, and the fleet-view
     `node_name` is documented decorative and is NOT a resolution source).
     Friendly names are OpenSSH alias stanzas in the operator's own config
     (`Host mac-dev` / `HostName <uuid>.mesh`) — an operator-side
     affordance, never wire truth (the future/0065 doctrine; that item now
     also names phone-signed name bindings as the graduation path serving
     both surfaces). A misresolved alias is contained by the admission
     grant (enforced by the target against the dialer's uuid) and by the
     pin — with the honest caveat that a first-connect misresolution pins
     the wrong host's key consistently; the alias file sits in the
     operator's own trust domain, like any ssh config.
5. **Admission dark by default; revocation is immediate.** Which seats may
   dial the ssh ALPN on a node is an **`ssh-admission` factor grant**
   (phase-1 as-built grammar, corrected 2026-08-23: a SET of dialer
   `device_uuid`s × a SET of `target_services` — closed vocabulary
   `["ssh"]`; the target seat is the record's own `seat_device_uuid`,
   never restated in the binding), enforced on the target behind
   membership admission — membership gates the connection at ALPN accept,
   the grant gates each STREAM at its open frame (stronger than the
   per-connection wording this decision previously used: per-session
   granularity). Grant removal
   (omission from the next grant-set) closes the underlying QUIC connection:
   live sessions drop within the revocation gate below, not at next dial.
   (Deliberate: a revoked operator keeping a warm shell defeats the point.
   Flagged for conscious acceptance — the alternative, drain-with-deadline,
   is recorded and rejected here.) Mechanism, not magic: ssh connections
   register in the supervisor registry on both ends (`ConnKind::Ssh` — the
   serving side records admitted services at the guarded write site; the
   dialing side registers its outbound connection with none, so the grant
   sweep clause is target-side by direction, and the dialer observes
   revocation as the target closing the connection with `grant-revoked`),
   grant-set install triggers the immediate sweep, and the poll tick
   (default 5 s, floor 1 s) is the backstop.

   > **Errata (2026-11-30, `docs/future/0120`).** Decision 5's close reason
   > holds while the target is a member. Since e02de1da a target that is
   > itself not a member at its own clock (its certificate lapsed, or the
   > installed set no longer binds it) labels the closes its grant clause
   > makes `revoked`, a membership loss, not `grant-revoked`. Left beside
   > the unedited decision because editing a closed phase's PRD body
   > rewrites the record of what that phase believed.

   > **Errata (2026-12-25, coordinator-roles part 1).** A target that is a
   > member but has lost its own capability key labels those closes `revoked`
   > too, and its log says `keyless(local)`. Under the `audit` posture its
   > grant clause still closes nothing.

6. **Authorization stays three-layer.** ALPN admission (may this seat reach
   sshd at all — `ssh-admission`) → agent signing policy (may this key sign
   for this host — `ssh-signing`, phase-3) → target `authorized_keys` (may
   this key log in as this user — native sshd). No collapsing. Materializing
   `authorized_keys` from mesh grants is the Tailscale-shaped feature — it
   drags in config management and reimplements sshd authorization;
   demand-triggered future/ item, entry gate: a design partner asks for
   centrally managed login mapping.
7. **Audit is metadata-only, structurally.** Dialer seat, target seat,
   timestamps, byte counts, duration, direct-vs-relay path — as registered
   append-only audit kinds with requestor attribution. Content is invisible
   by decision 1. Enterprise honesty line, verbatim for sales use: if session
   *content* recording is a hard requirement, Proxenos is structurally the
   wrong product and Teleport is the right one; what we offer instead is
   content-blind flow audit today, and per-signature auth audit with hostname
   context when the agent plane lands (gortyn/phase-3).
8. **No plain-TCP fallback.** This path is mesh or nothing; there is no
   downgrade to expose. (Non-collision note: `Protocol::Ssh` in the
   NetworkPolicy type lattice stays type-modeled and unwired — the CONNECT
   egress proxy is not on this path and is never modified; the bridge is mesh
   plumbing.)
   *Pointer (2026-09-28, gortyn/phase-5), superseding this note rather than
   editing it:* gortyn/3.2 has since wired `Protocol::Ssh` (ADR 0037), and
   gortyn/phase-5 put the egress proxy on this path. A sandbox's CONNECT to a
   declared `<uuid>.mesh` seat now reaches this bridge through the proxy's
   `.mesh` branch. "Mesh or nothing" holds there too: the proxy claims the
   whole `.mesh` suffix and never resolves it. See
   `phase-5-sandbox-mesh-ssh.md` and ADR 0037's amendment.

## Increments and gates

**Increment 1 — Linux + macOS, client and target.** Gates: **G1** stock
ssh/scp/sftp/rsync/VS Code Remote-SSH work unmodified from a remote seat to a
CGNAT-bound seat (concrete seats picked at the build session). **G2**
fleet-wide external scan shows no listening 22 on any **Linux/macOS** seat;
loopback-only sshd verified per node. (Windows-target carve-out: the Windows
seats keep their existing SSH flows until the deferred Windows target lands —
see below.) **G3** mid-session network flip survives with stall ≤ 5 s via
QUIC migration — RATIFIED on mechanism A (an interface flip, 1.49 s);
RETAINED unmet on mechanism B (a forced direct→relay migration, 15.6 s —
path-failure detection, carried as a finding). **G4** revocation terminates
a live session — SPLIT at 2.3: install → teardown ≤ 250 ms p95 via the
install-triggered sweep, RATIFIED at 0.527 ms on the real fleet (N = 1);
delivery → teardown is poll-bound, RECORDED at one poll tick (3.42 s), not
gated. **G5** warm stream-open overhead ≤ 10 ms p95 and cold dial ≤ 300 ms
p95 on the DIRECT path — RATIFIED on thor (5.99 ms / 37.4 ms), RETAINED
unmet on odin (26.6 ms / 775 ms, single-outlier p95s, carried as findings);
the cold bracket is QUALIFIED to the direct path and the relay cold dial is
RECORDED (716 / 750 ms p95).
**G6** relay-path interactive RTT overhead measured and recorded (JSONL)
against direct — this gate exists to feed the relay cost model (its
measurements publish into the relay cost model directly), because the CGNAT
users who most need this feature are exactly the ones whose keystrokes
transit paid relay egress. Latency targets were proposed from the 2.3
baselines and ratified or retained at the 2.4 close (house rule) — the two
dated annotation blocks below.

- *Baseline annotations (2026-08-26, gortyn/2.3 C11 — re-collected on
  `2cd3dcc` after the second review round; evidence `results/M2.3.jsonl` +
  `results/M2.3-baselines.md`; thor and odin (loopback pair or in-process), N
  = 30, p95 nearest-rank; every bracket below is a PROPOSAL, ratified or moved
  at the 2.4 close):*
  - **G2** — the BEFORE picture is recorded
    (`results/transcripts/M2.3-g2-scan-before.*`): odin, frigg, fulla bind
    wildcard and answer from off the box; thor has no sshd; the Windows seats
    answer externally (the carve-out). The gate is the same scanner
    (`tools/fleet/scan-ssh-exposure.sh --expect-loopback`, failing closed on
    any inconclusive leg) after P2-16.
  - **G3** — bracket unchanged, stall ≤ [target 5] s; rig:
    `tools/gortyn-m23/rtt-probe.mjs` + `g3-flip.md` (the stall detector proved
    on both hosts; the flip mark is the flip command's EXIT, so the 2.4 flip
    commands block until their effect is observable); the run is 2.4's
    tethered pair.
  - **G4 — SPLIT.** The single `≤ [target 2] s` conflated two phases. (a)
    *install → teardown*, the install-triggered sweep's own cost (fixture
    signing outside the clock): measured p95 0.82 / 1.15 ms (thor / odin) via
    the wake, and p95 482 / 482 ms on a 500 ms tick for the no-wake backstop,
    sampled at stratified phases of the observed cadence — **[proposed ≤ 250
    ms p95 via the wake; backstop ≤ one tick + 250 ms]**. (b) *delivery →
    teardown*, the revoking set reaching the target (today the file poller,
    `snapshot_poll_secs` default 5 s): measured p95 0.96 / 0.96 s at a 1 s
    poll (the phase anchor a tag-99 observation late by ≤ 17.1 / 13.5 ms — a
    strict bound from the last negative query's START — disclosed per row) —
    **poll/push-bound: ≤ `snapshot_poll_secs` + 1 s, RECORDED not gated**; at
    the fleet default this phase alone exceeds 2 s, and only coordinator
    carriage (push) changes it.
  - **G5** — warm stream-open overhead (the door: tag 102 → `SshDialResponse`)
    p95 1.32 / 1.06 ms — **[proposed ≤ 10 ms p95 warm: the bracket
    confirmed]**; client-observed warm TTFB p95 12.0 / 9.17 ms (every session
    carrying its own byte signature, the cohort shape required). Cold dial
    DIRECT at loopback p95 14.8 / 9.33 ms is the FLOOR of the chain, not a
    fleet estimate — **[≤ 300 ms p95 direct stays bracketed until the 2.4
    real-pair number; relay: measure]**.
  - **G6** — the direct local twin is recorded (control `cold` / sampled
    `warm` by the audit rows, both structured): RTT median 1.65 / 2.05 ms, p95
    2.25 / 2.34 ms (raw samples retained); the SSH byte model is fixed +
    marginal — a zero-input control session of ≈ 7,636 / 7,444 B plus ≈ 43.8
    up + 43.6 down / 44.1 up + 43.6 down B per keystroke at the transport
    layer (the cost-model input; the earlier whole-session quotient is
    withdrawn); the relay column is 2.4's on the real pair.
- *Close annotations (2026-09-01, gortyn/2.4 — the real fleet: thor as
  `mac-dev`, odin as `odin-dev`, frigg, fulla, at epoch 21 / grant seq 3;
  evidence `results/M2.4.jsonl` + `results/M2.4-real-fleet.md`, re-derived
  from `results/transcripts/M2.4-*` by `tools/gortyn-m24/`; sixteen criteria
  evaluated, thirteen met, three proposed brackets retained unmet as
  findings — verdict FINDINGS. Brackets RETAINED, no number moved: operator
  ruling 2026-09-01):*
  - **E20 / E21** — RECORDED: the seq-2 ceremony (fulla's join, the validity
    refresh) 7.3 min compose → install; the seq-3 ceremony (the steady-state
    set) 40.6 min, 35 of them the stale-xcframework detour.
  - **G1** — RATIFIED three times: LAN mac-dev → odin-dev; CGNAT odin-dev →
    mac-dev (all eight sessions rode fsn1 — no hole punch through the
    carrier's CGNAT, recorded); frigg as target from both dialers. VS Code
    Remote-SSH proven on the first two directions.
  - **G2** — RATIFIED: the gate scan exit 0 twice; every non-Windows seat
    loopback-only and closed externally (BEFORE: three wildcard, five open);
    the Windows seats carved out.
  - **G3** — ≤ 5 s RATIFIED on mechanism A (1,485 ms); RETAINED unmet on B
    (15,632 ms; the target's served row reads `mixed` — the migration proof).
  - **G4** — (a) ≤ 250 ms RATIFIED at 0.527 ms (1.00 ms at the audit row's
    millisecond resolution), the held client exiting 255 on odin's own clock;
    (b) delivery → teardown RECORDED at 3.42 s, one poll tick.
  - **G5** — warm ≤ 10 ms and cold ≤ 300 ms direct: RATIFIED on thor
    (5.99 / 37.4 ms p95), RETAINED unmet on odin (26.6 / 775 ms p95); relay
    cold RECORDED 716 / 750 ms; the idle-close edge RECORDED — every post-gap
    dial is warm, `cold` follows a dialer restart and nothing else.
  - **G6** — RECORDED: direct RTT 4.04 / 5.61 ms (p50 / p95), relay 304 /
    552 ms through fsn1; fixed 6,304 B + 97.7 B per keystroke; under the
    declared profile (200 sessions, 400k keystrokes a month) 40.3 MB per
    seat per month, 0.0002 % of the fsn1 allowance.

**Increment 2 — joint demo with the agent phase.** From a remote seat:
`ssh <target>.mesh`, the signature approved per phase-3 policy, session
survives a network flip. Shared capstone artifact for both phases; also the
shipped feature the public write-up stands next to. (The FaceID-tap variant
of this demo belongs to phase-3 increment 3 and gates on the live factor
channel.)
*Landed at gortyn/4.6 (2026-09-23):* recorded on the real fleet by
`tools/gortyn-m46/demo.sh` — R = mac-dev roaming Wi-Fi → tether under a live
`ssh <frigg>.mesh` session signed at odin-dev through `proxenos/agent/1`
([`results/M4.6-real-fleet.md`](results/M4.6-real-fleet.md) §The joint demo).

**Rollout staging (operational):** each seat keeps its existing LAN sshd
reachable until the bridge is proven on that seat; the loopback-only flip is
per-seat and reversible, and the out-of-band recovery path (KVM where it
exists) is confirmed before flipping a remote seat. Windows: target deferred
with the source-only posture (no service packaging until OV); the Windows
*client* works anywhere a recent-enough OpenSSH does — the floor is
**OpenSSH 8.5** (`KnownHostsCommand` landed in 8.5, `Match final` in 8.0),
not ProxyCommand's own much older one — note the asymmetry in docs.

## Threat model

Pre-auth sshd surface (the regreSSHion class, CVE-2024-6387) is reachable
only after membership admission AND an `ssh-admission` grant — an sshd
zero-day requires mesh membership and a standing grant before it requires
anything else. A compromised *granted* peer still faces userauth: agent
signing policy plus `authorized_keys`. A compromised target-side proxd is
equivalent to a local attacker at loopback — no worse than baseline. MITM is
foreclosed by mutual transport auth; host-key substitution by the pin store;
downgrade paths don't exist (decision 8). The pinning dividend is scoped
(threat-model review N8, corrected at the 2.4 close review). The first pin is
taken silently from the host keys the target seat's proxd serves over the
already-admitted, mutually-authenticated stream, keyed by `device_uuid`: first
connect trusts that named seat's own daemon, not the path, and nothing prompts
— so a target-side proxd already compromised at first contact can pin an
impostor key. After an honest pin, a later-compromised target-side proxd
cannot defeat it: it can splice to an impostor sshd, but the pin refuses
pre-splice, and OpenSSH's own known-hosts check, fed from the pin, stands
behind that. The dividend does not reach a target compromised at root, which
reads its real sshd host key and passes the pin; nor the **dialer-side**
proxd, which serves both the ProxyCommand byte stream (tag 102) and the
known-hosts answer (tag 103) and can therefore substitute both — the same
trust the dialer already places in its own `ssh` binary, on the same machine,
and named as a local trust boundary for exactly that reason. The one-pager
states the scope in our own words.

Traffic analysis (threat-model review N10, amended 2026-08-23): splicing
bytes end to end means an interactive session's one-packet-per-keystroke
cadence transits any relay on the path as a distinct flow between a known
pair — timing and volume, never content. This sits inside ADR 0012's
already-conceded metadata envelope and is not SSH-specific (the same relay
sees `proxenos/inference/1` flows today); it is conceded here explicitly
because an interactive shell's cadence is unusually legible.

Host-side hooks (threat-model review N12, amended 2026-08-23):
`proxenos-ssh enable` writes two executable hooks (`ProxyCommand`,
`KnownHostsCommand`) into a well-known path, invoked as the operator on
every subsequent `ssh`, in a product that ships writable host binds. A
sandbox holding a writable bind over `~/.ssh` (or over the client binary's
directory) could rewrite them. Mitigation: sandbox create logs a WARN when
a writable bind covers either path (advisory, never a refusal — the bind
is an explicit operator grant); the enable flow writes owner-only and
discloses every path it touches.

Posture caveat (amended 2026-08-23): `audit` posture is WEAKER than `off`
for this plane — admission advisory-admits denials and retention never
tears down — so the G1–G6 gates are meaningful only at posture `off` or
`on`, never `audit`. (Enforcement holds at `off` by construction: the
grant-set poller installs in every posture, and the admission point has no
posture-off collapse — serving ssh is the opt-in, the grant is the gate.)

## Honest limits

Not mosh: QUIC migration buys roaming, not local echo — high-latency links
still type like high-latency links. The relay tail is real interactive
traffic on the paid egress line (G6 measures it). Not an L3 VPN: this is a
single-protocol bridge, and a user who wants "all my devices on one flat
network, any TCP/UDP app" is better served by Tailscale today — say so
plainly when asked.

## Forward alignment (ADR 0031 — informing, not scope)

Two anticipated features shape this phase's surfaces without entering it
(recorded 2026-08-23): granting a particular **agent sandbox** SSH to a
specific mesh device (a test machine), and granting an agent access to a
**devcontainer** target (shape TBD). Their seams, named so this phase does
not make them harder: the agent principal arrives per ADR 0031 as an
`ssh-admission-v2` binding dimension via ceremony v6, gated on
`Requestor::Agent` (ADR 0031 decision 2) — none of which this phase
builds; this phase consumes admission-v1, answering that ADR's
"gortyn/2 should consider being born at v2" question in the negative
(the v1 profile froze with golden vectors in gortyn/1.1 before the ADR
was drafted, and its decision-2 gate is unbuilt), with the answer
recorded into the ADR at phase close. The engine-plane `SshDial` grant is
the attachment point for a future recipe-declared, pre-issued,
`AgentBound` dial authority — the dial door is caller-agnostic by
construction. A devcontainer target is `target_services` vocabulary
growth on the same `admission-v2` seam, and the target-side splice
destination dispatches on `target_service` from day one, so a second
service is a new match arm, not a refactor. Agent audit attribution, when
it comes, is an append-only payload field on existing kinds (ADR 0031
decision 8), never a new kind.

## Competitive analysis — Tailscale

**The mesh.** WireGuard data plane; a coordination server (closed-source;
Headscale is the community reimplementation) distributes keys, IPs, and ACL
policy; DERP relays for the NAT tail; MagicDNS for naming; a generous free
tier as the adoption wedge; tsnet for embedding; venture backing in the
$160M range per launch coverage. The positioning inversion to state
everywhere: Tailscale extends the *network* — connectivity is default-on
inside the tailnet and ACLs subtract from it. Proxenos extends
*capabilities* — everything is dark by default and grants add. Same word
"mesh," inverted default. They put machines on a network; we attach
capabilities to sandboxes. Coexistence is technically fine (proxd runs
happily over a tailnet); the competition is for the trust root, not the
packets — their root is the coordination server plus your IdP; ours is a
Secure Enclave in your pocket. Ecosystem gravity note: LM Link is
Tailscale-based; expect more AI-tool meshing to default to their substrate.

**Tailscale SSH.** tailscaled embeds its own SSH server and handles
connections to port 22 on the tailscale interface, replacing sshd
authentication with tailnet identity; policy is `ssh` rules in the tailnet
ACL file, pushed centrally with immediate effect; check mode forces browser
re-auth for sensitive hosts; enterprise session recording streams casts to
recorder nodes. Terminology discipline for sales use: this is **not MITM** —
no intermediate party sees anything, and the wire is encrypted end to end
*to the terminating agent*. The precise name is **endpoint substitution**.
Given their chosen constraints — identity-based auth from control plane +
IdP, zero host configuration (no authorized_keys, no CA trust anchors on
hosts), central policy, recording — owning the server end of the protocol
follows necessarily; the cert-issuance alternative (Teleport, smallstep)
requires host-side trust configuration and was excluded by the zero-config
goal. The substitution consumes both of SSH's native trust anchors: user-key
possession is replaced by tailnet identity adjudicated at the control plane,
and host-key verification becomes vestigial — the client checks tailscaled's
generated key, which verifies nothing the WireGuard layer hasn't already
asserted. Content accounting: vanilla SSH plaintext is visible to exactly
{client, sshd}; theirs to {client, tailscaled}, plus recorder nodes wherever
policy — which arrives from the control plane — enables it. Recording is a
knob that exists because termination exists. Our inversion is **transport
substitution strictly below SSH**: stock ssh and stock sshd at both ends,
plaintext visible to exactly the vanilla set, both trust anchors intact —
real publickey auth against real authorized_keys, the signatures made today
by stock SSH and the user's own agent (next, the agent plane brokers each
signing decision without replacing SSH's signatures — gortyn/phase-3); host
keys meaningful and pinned under channel auth. The pin carries a non-obvious
dividend, scoped: the first pin is taken from the target seat's own daemon
over the authenticated stream, and after that honest pin our own target-side
component going bad cannot defeat it — a later-compromised target-side proxd
can splice the stream to an impostor sshd, but the pinned host-key check
fails at the dialer, pre-splice. SSH's own verification chain stands guard
even when the adversary is us. In their model that sentence is unwritable,
because compromising the node agent *is* owning the endpoint. The dialer-side
proxd sits outside the dividend by construction: it serves both the stream
and the pin answer, on the user's own machine, holding exactly the trust the
`ssh` binary holds — the threat model names it as a local trust boundary.
Structural incapacity includes incapacity-when-compromised, scoped to where
the pin can reach, and there is no recording knob because there is nowhere
to attach one. Concede honestly: their ACL UX — one policy file,
central push, instant everywhere — is genuinely better for org-scale
management until `future/0038` (org key authority) exists; their session
recording is a real enterprise feature we structurally refuse — different
buyer, and the sales script should sort buyers early with the decision-7
honesty line. Blast-radius corollary for the one-pager: compromise of their
control plane or IdP approximates fleet-wide SSH access (tailnet lock
narrows rogue-node injection, but ACL policy and user identity still
originate there). Compromise of our coordinator can delay, deny, and see
who talks to whom — it can never grant, because it never signs and never
enforces: a withheld snapshot stalls updates inside the poll bound, an absent
coordinator costs availability, and the membership metadata it publishes is
metadata it sees. Optional grant-set carriage (`future/0102`) would add the
joined access graph to that view — said here first. *(2026-12-27: it was built
otherwise. Seats hand the set to each other and no coordinator carries it, so the
graph does not join that view.)*

**Aperture.** Their AI gateway, and the sharpest collision course: a
centralized gateway on the tailnet that authenticates by Tailscale identity
and forwards requests to OpenAI/Anthropic/Google and self-hosted models. Key
custody sits at the gateway in its default/override mode, which stores and
injects a configured credential; [passthrough mode](https://tailscale.com/docs/aperture/how-to/use-passthrough-mode)
forwards each client's own credential instead, with an optional fallback to
the configured key. Around that: per-request telemetry (identity, model,
provider, timestamp, token count), agent support via base-URL replacement
(Claude Code, Codex, Gemini CLI), MCP server proxying with automatically
injected auth; generally available since 2026-08-26. Read structurally,
Aperture is the inverted thesis wearing our use case: whichever credential
mode is on, the gateway necessarily sees every prompt and response in
plaintext, because it is the box the request transits. Revocation there is
grant-shaped, to be fair: model and MCP access is deny-by-default and
[revoked by narrowing or removing its grants](https://tailscale.com/docs/aperture/how-grants-work),
not only by removing a user from the tailnet. Ours is the same grant shape
with no box: keys brokered locally under phone-rooted attenuation, the
coordinator blind, revocation by phone-approved grant omission or narrowing
or by device detach, and no remote gateway in the traffic path at all.
Aperture is simultaneously the
strongest demand validation we could ask for (key sprawl, agent credentials,
MCP auth injection — a now-GA product proving the pain) and the
architecture our PBC charter exists to oppose. Expect enterprise collisions
where both objection scripts run: theirs against us is "who manages policy
centrally?" (answer today: per-node grants; answer tomorrow: `future/0038`,
whose demand trigger may arrive via exactly this collision); ours against
them is "name the box where your prompts transit in plaintext, and who holds
its keys."

**Distilled contrast (lead the one-pager with this).** Tailscale SSH works
by becoming the SSH server: tailscaled answers the connection, the control
plane decides who may connect, and session recording exists as a feature
because a terminating agent can see everything. Proxenos works by becoming
only the wire: stock ssh authenticates to stock sshd, both of SSH's trust
anchors intact, through a stream we relay but cannot read. Theirs is a
guarantee of policy — nothing is seen unless configured. Ours is a guarantee
of architecture — there is nothing that can be configured to see. Tagline
form: "Their policy says won't. Our architecture says can't." Wedge question
for prospects to ask any vendor: "Who in your architecture *could* read a
session if policy allowed it?" Our answer is nobody off your own machines:
no intermediary, and no party off the two endpoints. The only components
that could are the two proxd processes on the endpoints themselves — the
dialer's on the machine that already runs your `ssh`, the target's beside
the `sshd` it fronts — and after an honest first pin not even our own
target-side component going bad (the scoped dividend; the qualification is
in §Threat model and in the one-pager's box). Discipline: never claim
Tailscale reads sessions (recording goes to customer recorder nodes); the
claim is capability-existence, which is stronger and unrebuttable. Note the
fractal property: this is the SSH-plane instance of structural incapacity —
same message at every altitude.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Host-key pin store | Target `device_uuid` → sshd host-key fingerprint (public material) | Written at first-connect/enrollment; served locally to `KnownHostsCommand` | Seat-local state dir | Until the operator re-pins or removes the seat |
| Flow audit rows | Dialer seat, target seat, timestamps, byte counts, duration, path kind — never content | Local hash-chained audit log on each end; **fleet-readable** (threat-model review N5): any member seat holding a `query_audit` capability envelope reads them via the a2a `QueryAudit` door | `audit_entries` | Indefinite (append-only chain) |
| Latency/relay measurements (G5/G6) | RTT/overhead samples, path attribution | Recorded to results JSONL; feeds the relay cost model | `results/` | Committed capstone evidence |

## Custody table

No key material changes custody in this phase: sshd host keys stay where
sshd keeps them; user keys stay in the operator's agent (phase-3's
subject); the bridge carries ciphertext it cannot read (decision 1). The pin
store holds public fingerprints only.

**Disclosure:** as-built at the close — the `proxenos-ssh enable` flow
discloses exactly what it writes (`~/.ssh/config.d/proxenos` and, when needed,
the global Include in `~/.ssh/config`); the
loopback-sshd migration guidance is the runbook
([phase-2-loopback-sshd-runbook.md](phase-2-loopback-sshd-runbook.md), §1's
preconditions including the dialer-key and per-source-penalty ones learned
on the fleet); the phase close text is this header plus
`results/M2.4-real-fleet.md`; the Windows asymmetry (the Windows seats stay
outside the G2 gate and the client is untested live) is in the header's
honest-close list. The release-bump commit itself changed no runtime behaviour.

## Non-goals

Session content recording (structural refusal, decisions 1/7);
`authorized_keys` materialization (future/, decision 6); subnet routing,
exit nodes, or any L3 ambition; Windows target until OV signing;
port-forwarding UI (`-L/-R/-D` already work because this is real ssh —
document, don't build).

## Open decisions (owned)

Client binary name — RESOLVED (2026-08-23): `proxenos-ssh` (decision 2).
Dial-door grant shape — RESOLVED (2026-08-23): `CapabilityGrant::SshDial`, tag
27, mint-per-dial (decision 2). Final latency targets — RESOLVED
(2026-09-01, gortyn/2.4): the 2.3 proposals were ratified or retained in
place on the real fleet (the close annotations under §Increments and gates;
`results/M2.3.jsonl` → `results/M2.4.jsonl`); no bracket moved, the three
unmet ones carried as findings. ControlMaster guidance — RESOLVED: recommend
it; the shape is the ControlPersist harvest alias the 2.4 collection used
(`results/M2.4-real-fleet.md`, the instrument section — the relay G6 control
dial rode it, recorded as warm), and the `enable`-flow client docs carry it
when they are written with phase 3's joint demo. Service/port dimension —
CORRECTED (2026-08-23):
the phase-1 as-built already carries `target_services` (required, closed
vocabulary `["ssh"]`); a second service is an `admission-v2` profile + domain
label, never an in-place field (the canonical-bytes re-encode refuses
non-default appends and an all-default append is invisible) — decided when one
exists.

## Terminal artifacts

The `proxenos-ssh` client (dial + enable + KnownHostsCommand serving); the ssh
config include template; the `device_uuid`-keyed pin store; the
`ssh-admission` enforcement at ALPN accept + sweep registration; audit kinds
(metadata-only; since gortyn/2.3 the dialed `ssh.stream_closed` row also says
whether the session reused a connection — `dial_kind`); latency/relay
measurement JSONL and report feeding the relay cost model (2.3's local
baselines: `results/M2.3.jsonl` + `results/M2.3-baselines.md`); joint demo
script (shared with phase-3); the competitive section above extracted as a
standalone one-pager for design-partner conversations. As-built at the
close: the loopback-sshd runbook
([phase-2-loopback-sshd-runbook.md](phase-2-loopback-sshd-runbook.md)); the
real-fleet record (`results/M2.4.jsonl` + `results/M2.4-real-fleet.md` +
`results/transcripts/M2.4-*`, ninety-eight files); the one-pager
([phase-2-ssh-competitive-one-pager.md](phase-2-ssh-competitive-one-pager.md));
the collectors, the one derivation, the assembler and the standing validator
under `tools/gortyn-m24/` (their hermetic self-tests registered as panoptest
`m24-selftests`, the record's re-derivation as the `evidence` gate). The
joint demo script is phase 3's.

## References

OpenSSH ProxyCommand / KnownHostsCommand / Include; CVE-2024-6387
(regreSSHion); dumbpipe (n0); Tailscale SSH documentation; Tailscale
Aperture documentation and launch/self-serve posts (2026); Headscale;
Teleport (recording contrast);
[gortyn/phase-1](phase-1-capability-grant-model.md);
[gortyn/phase-3](phase-3-ssh-agent-brokering.md); `future/0038` (org key
authority); conversation 2026-07-29.
