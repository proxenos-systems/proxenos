# PRD: gortyn/phase-3 — ssh-agent credential brokering

> **Status: CLOSED (2026-09-15 — gortyn/3.4, the real-fleet close; workspace
> `0.26.0`).** Scope authored 2026-07-29, vetted against the tree and landed
> 2026-08-08; decision 3 amended 2026-08-09 (the session-bind survey);
> **re-partitioned 2026-09-04** (planning session, before build) — what this
> PRD called Increment 1, the sandbox passthrough filter, became the whole
> phase. Built as gortyn/3.1 (the protocol core, pure — PR #306), 3.2 (the
> daemon door on Linux — PR #308), 3.3 (the VM backends — PR #314), a
> fleet-ops window that is not a milestone (the seq-4 ceremony of
> 2026-09-14/15: the validity refresh due before `2026-10-01T19:26:11Z` plus
> the first `ssh-signing` grants, one ceremony — epoch 22 / grant seq 4 / 9
> members; and the §10 flip-script rehearsals, P3-25), then 3.4 (evaluate +
> close on the real fleet — PR #316). Phase-closed at `0.26.0` on the real
> fleet: nine criteria, the seven hard ones all met, the one proposed bracket
> met — G3 RATIFIED — and the Checkpoint recorded; verdict **PASS**
> (`results/M3.4.jsonl`, `results/M3.4-real-fleet.md`,
> `results/transcripts/M3.4-*` — 121 files, content root `76195d92…`,
> re-derived by the `m34-evidence` suite in the panoptest `evidence` gate).
> Per-item close texts P3-1 … P3-25 and P3-29 … P3-33: the dated "Close texts
> (gortyn/3.4)" list under §Milestones and gates, which also carries the
> per-gate G1–G4 rulings; the 3.4 items (P3-26 … P3-28, P3-34):
> `results/M3.4-real-fleet.md` §Close texts.
> Deferred, named (honest-close). **`Requester::Peer` leaves inert** — the
> `ssh-signing` binding's requester dimension is built and tested, but the
> door passes `Requester::SelfSeat` on every production path and nothing
> constructs a peer requester; phase 4 supplies it from the
> mutually-authenticated mesh connection. **The presence grant cannot be
> attenuated to a subset of sandboxes** — tag 28 is a `UnitGrant` whose
> `Attenuable` matches itself, so a holder's recipe-launched sandbox gets the
> door or does not. **The prompt verdict is a refusal, not a prompt**: a
> record with `human_in_loop` denies `prompt_unavailable`, because no factor
> channel exists to ask on (that channel is the live-factor-channel phase's).
> **Windows/HCS has no tier** (decision 8) — the directive refuses typed at
> the registry door and in the codec, proved on the Windows lane, and stays
> that way. **Counted `ssh-signing` budgets are unexercised live**: the
> machinery denies `budget_exhausted`, but the seq-4 signing record carries no
> budget, so nothing has ever spent one on the fleet (carried from phase 1
> with the tag-99 spent-count read). **Coordinator carriage of grant sets**
> remains `future/0102` — the courier is still out-of-band. **Firecracker's G1
> line is the M3.3 rig record, not a fleet line**: no Firecracker dogfood leg
> ran, and the fleet ratification covers the container tier (odin-dev) and the
> AVF tier (mac-dev) only. **The field-27 derived seat NAME is decided
> AGAINST**, not deferred (plan D2); reopening trigger: a phone-signed naming
> artifact, and even then render-at-read is preferred. **P3-25's initial fulla
> hold was resolved on 2026-09-15**: the `remote_login_was=on` legacy rollback,
> boot-triggered rollback and gen-C verification ran (close text below).
> The loopback runbook's §7 emergency-revert note now applies to frigg only.
> Tracked, each with its own doc: `future/0111` (the
> `counted` audit flag can follow a newer set), `0112` (noncanonical admitted
> host names), `0113` (a wildcard-heavy `known_hosts` exhausts the matching
> budget), `0114` (an audit row lost to a cancelled caller after a durable
> spend), and `0116` (the aging warning names only the set's age, so it fires
> on every boot of a fleet whose certs are shorter than half the ceiling).
> Process and infrastructure: the **hlin-1 CI runner** still cannot write an
> sshd host key from its service domain, so the G1 rig self-skips in CI and is
> real only on odin's `remote-gate` (the fix is the infra repo's); the
> **`arcbox-vz` backlog fix lives in our vendored patch** and has not been
> offered upstream; and the **P3-10 startup line arrived at 3.4, not 3.2**.
> Two collection-shaped findings stand by decision: **mac-dev's
> `proxenos/default` cannot serve `claude -p`** (HTTP 400, "failed to parse
> grammar"), so the dogfood leg pinned `gpt-oss-120b-MXFP4-Q8`; and
> **Bitwarden's approval gate makes a collection attended** — custody by
> design, but it shapes any future automated fleet run. Owner: DD.
> **Note (2026-11-01):** the vendored patch left with #796; `proxenos-avf` bounds the
> backlog, and upstream dropped the listener, so there is nothing to offer.
> Increment 2 (mesh agent forwarding, ALPN `proxenos/agent/1`, gates G5–G6)
> and the joint demo phase 2 assigned to "the agent phase" moved to
> [gortyn/phase-4](phase-4-mesh-agent-forwarding.md) (PLANNED); gate numbers
> travel unchanged. Increment 3 (phone-resident keys, G7–G8) stays as
> written, gated on the live-factor-channel candidate phase, and is re-homed
> when that phase is planned. Folded in at the re-partition, as dated
> annotations under the decisions they touch: the identities ANSWER is
> filtered (decision 2); a forwarding-marked session-bind taints its
> connection (decisions 2/6); the destination is a host KEY, never a
> hostname — the phase-1 as-built correction this text had not absorbed
> (decision 3, §Audit, G4, §Data inventory); upstream-agent discovery is a
> config key (decision 5); the engine-plane grant lands at tag 28, not 27
> (§Producer dependency); an approval-surface block; a prior-art subsection;
> one re-litigation guard (§Considered alternatives). Peer
> deliverable to [gortyn/phase-2](phase-2-ssh-stream-bridge.md) (the
> transport half — CLOSED 2026-09-01 at `0.25.0`, PR #294); the composition
> of the two is gortyn/phase-4; consumes the `ssh-signing` grant class from
> [gortyn/phase-1](phase-1-capability-grant-model.md).
> **Framing:** This is not a new initiative. Credential brokering is a named
> pillar of the trust model; this PRD is the *interface decision* on committed
> work — adopt the universal ssh-agent socket rather than invent a
> proxd-native credential API that captures zero existing clients.
> `SSH_AUTH_SOCK` is understood by OpenSSH, git, scp, rsync, Ansible, and
> most CI; gpg-agent emulates it. Adoption value = deployed clients × thesis
> fit; this scores maximum on both.

## Thesis

An agent socket materialized inside a sandbox is a capability attached as a
virtual device: grant is attach, revocation is detach, and per-signature
mediation is structural incapacity made tangible — the sandbox provably never
holds the key. OpenSSH 8.9's destination constraints (`ssh-add -h`,
`session-bind@openssh.com`) are the incumbent's own concession that per-key
global trust was wrong; proxd generalizes the idea with a policy lattice that
auto-decides within attenuated scopes and escalates to a human above them.
Demand evidence: Krypton (loved, orphaned by Akamai acquisition), Secretive
(Mac SE keys), 1Password agent — all prompt humans; none serve autonomous
agents. *Qualifier (2026-09-04):* the agent platforms that do let an agent
push today — GitHub Copilot coding agent, OpenAI Codex cloud — do it with a
platform-held, platform-scoped token, over HTTPS, to GitHub only,
server-enforced (Copilot may push only to `copilot/*` branches): the
platform's credential under the platform's policy, never the operator's own
key under the operator's own per-signature, destination-bound policy, and
never to an arbitrary SSH destination. Stated precisely, that is the gap —
the differentiator and also the immediate internal need (sandboxed sessions
want `git push` today).

## Locked decisions

1. **Wire format:** ssh-agent protocol per draft-miller-ssh-agent as
   implemented by OpenSSH. proxd speaks it bug-compatibly; no proxd-native
   credential message types on this endpoint, ever.
2. **Sandbox-facing message allow-list:** permit `SSH_AGENTC_REQUEST_IDENTITIES`
   (11), `SSH_AGENTC_SIGN_REQUEST` (13), and `SSH_AGENTC_EXTENSION` (27)
   restricted to `session-bind@openssh.com` and `query`. Everything else —
   add-identity (17/25), remove (18/19, and the SSH1-era 9 that OpenSSH's
   agent still serves as a wipe and `ssh-add -D` still sends — named
   2026-09-06 from the 3.1 review), smartcard add/remove (20/21/26),
   lock/unlock (22/23) — returns `SSH_AGENT_FAILURE` (5) and an audit line.
   Refusing the smartcard/PKCS#11 family forecloses the CVE-2023-38408
   pattern (forwarded agent loading provider `.so` → workstation RCE)
   permanently and by construction.
   - *Identities-answer note (amended 2026-09-04):* permitting
     `SSH_AGENTC_REQUEST_IDENTITIES` said nothing about its ANSWER. The
     identities returned to a sandbox are exactly (the keys covered by a
     grant naming this requester — the union across covering grants) ∩ (what
     the upstream agent lists at that moment). Every returned key's comment
     field is rewritten to the key's `SHA256:` fingerprint, so no operator
     metadata — key comments, file paths, token labels — crosses into the
     sandbox. An empty answer is a state, not an error. The sandbox cannot
     request what it cannot see, and the filter is a courtesy to the client,
     never the authorization: a SIGN_REQUEST naming an unlisted key is
     refused exactly as any uncovered request is. In this phase the requester
     is the enforcing seat itself (`Requester::SelfSeat` — the grants that
     count carry `allow_self_requester`).
   - *Forwarding-bind note (amended 2026-09-04; amends decision 6 with it):*
     `session-bind@openssh.com` carries four fields — host key, session
     identifier, the host key's signature over it, and `is_forwarding` (the
     survey's own tap records it: `agent-tap.ts`
     `binds: {hostkey_fp, session_digest, is_forwarding}`). A bind with
     `is_forwarding` set is REFUSED (`SSH_AGENT_EXTENSION_FAILURE` (28) +
     audit line — corrected 2026-09-06 from this note's original
     `SSH_AGENT_FAILURE`: the as-built answers 28, OpenSSH's
     `send_status_generic` on a supported extension that fails, pinned by
     `driver_table` and the recorded vectors) AND taints the connection:
     every later request on it is refused, whatever it is, with
     `SSH_AGENT_FAILURE` (5). The taint, not the refusal, is the control, because of how the
     client behaves: OpenSSH's `ssh` opens a fresh agent connection per
     forwarded-agent channel and sends the bind with `is_forwarding=1` as
     that connection's first message (`clientloop.c`,
     `client_request_agent`), and treats a failed bind as debug-level only —
     it forwards anyway. A sandbox never re-forwards its brokered agent. A
     client that omits the bind gains nothing: the destination bound still
     applies to every signature. The legitimate cross-seat case is phase 4's
     structurally attributed path (`requester_device_uuids`), never a
     forwarded channel. The survey recorded no forwarded bind (twelve
     `is_forwarding: false`), so the taint's test is synthetic — 3.1's table
     twin.
3. **Strict to-be-signed validation (signature-oracle defense):**
   SIGN_REQUEST payloads are parsed and must be one of: (a) a well-formed SSH
   userauth blob — session-id, msg 50, user, service `ssh-connection`,
   `publickey`, TRUE, algo, pubkey — from which policy extracts user +
   service, plus hostname when a valid session-bind preceded it; (b) an
   SSHSIG blob (`SSHSIG` magic) with an allow-listed namespace (initially
   `git`; additions per-grant). Malformed or unrecognized structures are
   refused. proxd never signs opaque bytes.
   - *Amendment (2026-08-09, from the session-bind survey — see the evidence
     note below):* clause (a) as written admits only the classic `publickey`
     method, which **no current OpenSSH client uses**. The validator MUST also
     admit `publickey-hostbound-v00@openssh.com` (OpenSSH 8.9+), whose blob
     appends the **server host key** after the offered public key. That field
     is the strongest destination signal available — it is inside the bytes
     being signed, so it needs no per-connection extension state — and it is
     what the binding's hostname dimension should key on, with session-bind as
     the corroborating second channel.
   - *Destination note (amended 2026-09-04 — the phase-1 as-built correction,
     threat-model review G4):* "hostname" in clause (a) and "the binding's
     hostname dimension" in the amendment above are wrong and were always
     wrong: `session-bind@openssh.com` carries a host KEY, the hostbound blob
     carries a host KEY, and neither carries a hostname; the binding's
     dimension is `dest_hostkey_fingerprints` — "a host key, never a
     hostname." Read "hostname" as host-key fingerprint throughout this PRD.
     Two precisions the amendment under-states: (i) the two channels are
     co-equal proofs, not a primary and a corroborator — a destination is
     established by EITHER the hostbound blob's host key OR a session-bind
     whose host-key signature over the session identifier VERIFIED and whose
     session identifier matches the to-be-signed blob's (an unverified or
     unmatched bind proves nothing and is no destination); when both are
     present they must agree — the survey measured zero disagreements, and a
     disagreement is a refusal + audit line; (ii) the session-bind channel is
     the common case, not the fallback: git hosting front ends do not
     negotiate the hostbound method, so a modern client pushing to GitHub
     sends session-bind to the agent and classic `publickey` on the wire —
     the shared verify path already says so (`SignKind::Userauth`'s
     `dest_hostkey_fp` doc). Which channel bound each signature is an audit
     field. A seat name may be DERIVED at audit time when the daemon's ssh
     pin store maps the host key to a fleet `device_uuid`, recorded as
     derived; otherwise absent — a public host is named by its key alone.
     *As built (2026-09-15, gortyn/3.4 plan D2):* "recorded as derived" is
     the row's `derived_device_uuid` (`agent.request` field 14) — the seat's
     identity under ADR 0030 — never a name; a human-readable name is
     rendered by the READER from its own petnames, not written into the
     chain.
   - *Renderable-scalar note (as-built 2026-09-07, gortyn/3.2 — the code
     review's C21 handoff):* the parsed `user` and `namespace` obey the grant
     format's renderable-scalar rule (no C0/C1 controls, no bidi-format or
     line/paragraph-separator scalars) at the crate's `text()` — the one
     parse point — rather than at the daemon's row writer, so no audit row
     and no verdict can carry text an explicit grant field could never equal
     (`future/0105` item 13; pinned by
     `users_and_namespaces_require_the_grant_formats_renderable_scalars`).
4. **Verdict model:** the phase-1 tri-state — allow (auto, within an
   attenuated `ssh-signing` grant), prompt (human-in-loop per grant policy),
   deny. Out-of-scope is deny, not prompt; prompt is reserved for grants
   explicitly marked human-in-loop (e.g., production hosts, tag signing).
   **Launch reality (phase-1 decision 4): prompt-marked verdicts answer
   deny-with-named-reason + audit until the live factor channel exists; the
   operator pre-mints standing grants instead.** A desktop-approval dialog
   was considered for the interim and rejected — one verdict semantics,
   arriving with the channel that can carry it.
5. **Increment 1 holds no keys:** filtered, audited passthrough to the
   operator's existing upstream agent (ssh-agent, Secretive, 1Password —
   anything speaking the protocol). proxd's structural incapacity extends to
   this component from day one.
   - *Upstream-agent discovery (amended 2026-09-04):* proxd runs as a
     per-user LaunchAgent on macOS and a systemd user service on Linux,
     where `SSH_AUTH_SOCK` is not in the environment as a rule — a Linux
     user service carries none, and Secretive / 1Password set their socket
     path in the operator's shell, not launchd's. The upstream agent is
     therefore a config-file setting, never an environment assumption: a key
     in `<state_dir>/config.toml` under the standing precedence rule (flag ▸
     env ▸ file ▸ default), default = the daemon's own `SSH_AUTH_SOCK` when
     set; unset ⇒ the door answers `unavailable` (the pin-store precedent:
     an unset seam refuses, it never guesses). NOT on the app's key-scoped
     config write surface — a launch default the operator edits by hand,
     applied at restart. The key's name lands at 3.2. proxd is a client of
     that socket exactly as `ssh-add` is; it is never an agent of record.
   - *As-built (2026-09-07, gortyn/3.2):* the key is `ssh_agent_socket` in
     `<state_dir>/config.toml`; precedence `--ssh-agent-socket` ▸
     `PROXENOS_SSH_AGENT_SOCKET` ▸ the file ▸ the daemon's own
     `SSH_AUTH_SOCK`; the path must be absolute (a relative one refuses
     startup); unset ⇒ an opted-in launch answers `unavailable`; an
     unreachable or failing upstream refuses the request
     (`upstream_unavailable` / `upstream_failed`). Pinned by
     `agent_socket_flag_and_environment_override_the_file_and_fallback`.
   - *Posture note (as-built 2026-09-07 — the code review's C40 handoff):*
     the grant plane's three postures reach this door as follows. `off` is
     the UNFILTERED door (the egress precedent): the socket, decision 2's
     message allow-list, the to-be-signed parser, session-bind verification
     and the forwarding taint all still apply, but no `ssh-signing` verdict
     is evaluated, the identities answer is the upstream's full list, and
     `key_covered` is absent from the row. `audit` evaluates and records the
     verdict (`grant.denied` with the advisory flag; `key_covered` recorded)
     but proceeds, and the identities answer is likewise unfiltered. `on`
     enforces: uncovered requests are refused and the identities answer is
     coverage-filtered. Key comments are rewritten to fingerprints in every
     posture. `agent.request` carries the posture actually in force
     (`posture` = `off | audit | on`), so 3.4's counts never read `off`
     disguised as `audit` — the third state the review asked for lives in
     the row, not in the pure crate's two-state `Coverage`.
6. **Per-sandbox sockets, per-connection state:** one socket per sandbox
   (0600, sandbox-scoped uid), session-bind state tracked per connection and
   never shared across sandboxes or connections; no ambient agent visible
   anywhere inside a sandbox beyond its own.
   - *Amendment (2026-09-04):* per-connection state now includes the
     forwarding taint and the last VERIFIED session-bind (decision 2's
     notes; decision 3's destination note); per-sandbox state includes the
     identities filter's covered-key set. Neither crosses a connection or a
     sandbox.
7. **Fence:** this door speaks ssh-agent messages only. General secrets, API
   keys, and tokens continue through the existing credential-brokering
   design; any pressure to widen this endpoint is a signal to write a
   different PRD, not to extend this one.
8. **Windows:** named-pipe variant (`\\.\pipe\openssh-ssh-agent`) deferred,
   consistent with the source-only posture until OV signing (and with
   phase-2's Windows-target carve-out: the Windows seat keeps its legacy SSH
   flow meanwhile).
   *(Amended 2026-10-22, gortyn/phase-8: the host side shipped, the
   upstream client on `\\.\pipe\openssh-ssh-agent` (8.1) and the host pipe
   door (8.3); the HCS sandbox tier still refuses the agent-socket directive
   typed, the successor phase's. [phase-8 PRD](phase-8-windows-fleet-ssh.md)
   §The invariants delta.)*
9. **G1's network path (decided 2026-09-07, S5; ADR 0037):** SSH leaves a
   `DnsAllowList` sandbox through the one existing CONNECT path, admitted
   under the recipe's declared `Ssh` destination — never relabeled as HTTPS,
   never a second transport, never `NetworkingMode::Host` (unbuilt on Linux
   and a bypass), never the reserved transparent interceptor (its trigger,
   a client with no proxy affordance, is unmet: OpenSSH has `ProxyCommand`).
   "Zero configuration" is OPERATOR-FACING: the operator and the harness
   configure nothing beyond the recipe's declarations; Proxenos injects the
   client plumbing as it injects `HTTPS_PROXY` — a system ssh_config stanza
   (`ProxyCommand` → the in-guest relay via `proxenos-agent-entrypoint
   --egress-connect`, `StrictHostKeyChecking yes`, `IdentityAgent` = the
   brokered socket iff present) and a `known_hosts` DERIVED from the
   operator's own `~/.ssh/known_hosts` + `/etc/ssh/ssh_known_hosts`,
   filtered to the declared `(host, port)`s (hashed lines matched by HMAC
   over declared exact names; globs derive nothing and say so). The
   symmetry is the design: the agent socket supplies the operator's keys ∩
   the grants; the known_hosts file supplies the operator's host trust ∩
   the network policy. The container's control-directory bind is read-only;
   on the VM tiers the 0644 files live on guest tmpfs and guest root can
   replace them. An empty derivation is a state — the client fails
   closed on the host and the operator's action is on the host, never
   `StrictHostKeyChecking no`, never sandbox-side TOFU. The stanza is
   overridable by a user config inside the sandbox and bounds nothing: the
   proxy and this door's destination check are the controls; in-sandbox
   host-key trust is load-bearing only under a grant whose destination
   bound is permissive. The network row (host:port, at the listener) and
   the agent row (host KEY) correlate by sandbox and time, not
   cryptographically. Recipe declarations for the dogfood: `{github.com,
   Ssh}` beside the existing `Https` entries; SSH-over-443 is `{ssh.github.com,
   Ssh, ports: [443]}`. The literal reading ("nothing but `SSH_AUTH_SOCK`")
   is rejected: it requires the transparent path AND an untrusted host-key
   source. The sandbox metadata read for the recipe hash is
   `SandboxSummary.recipe_content_hash` (tag 13) on List/Get. Create WARNs
   (advisory, the N12 shape) when a bind mounts a `.ssh` directory into an
   agent-brokered sandbox — an `IdentityAgent` there shadows the socket.

## Producer dependency (gortyn/phase-1)

Full lattice predicates over (key fingerprint × message class × parsed
context) are the phase-1 grant grammar's job. This phase (the former
Increment 1) deliberately requires only static per-sandbox grant tables (key
allow-list + host/namespace allow-list + verdict class) — which under the
phase-1 model are **pre-minted standing `ssh-signing` grants**, nothing more
(the draft's `[CONFIRM …]` bracket is discharged by phase-1 decision 4). The
enforcement site consumes the shared verify path from the phase-1 spike; no
per-consumer verifier fork.

The engine plane still gates the door itself (Principle 16): on recipe
launches, socket presence is **recipe-declared** and pre-issued by
`recipe_launch` exactly like the writable-binds axis — a recipe that doesn't
declare agent brokering gets no socket. The existing `git_ssh_auth`
credential-operation discriminant
(currently consumer-less in the capability vocabulary) is the natural hook;
the exact grant shape lands at the build session (grant-variant tags **28+**,
append-only — tag 27 is phase 2's `SshDial`; corrected 2026-09-04).

*Precision (2026-09-04):* the shared verify path already models this
operation end to end — `ClassOperation::SshSigning { key_fp, requester,
kind }` with `SignKind::Userauth { user, dest_hostkey_fp }` /
`SignKind::Sshsig { namespace }` and `Requester::SelfSeat | Peer(uuid)`;
3.1's verdict adapter fills that shape from the parsed to-be-signed bytes and
asks `covered`, adding no predicate of its own. Two names, kept distinct: the
socket *directive* is injected by `resolve_launch` (the `Mount::InferenceSocket`
precedent — "platform plumbing, never recipe content"); the engine *grant* is
pre-issued by `recipe_launch` beside `SandboxLifecycle` / `NetworkPolicy` /
`SandboxExec`. At 3.2 that grant is PRESENCE-ONLY — the phase-1 seat-level
`ssh-signing` grant is the whole authorization, "nothing more" as written
above; a per-sandbox attenuable key/destination subset is named here as the
append-only growth path (effective = the seat's coverage ∩ the recipe's
declared subset, never widening — the relay-ceiling pattern), not built.
One duty the phase-1 close scheduled to this increment (ADR 0029 decision
2): the launch recipe's content hash is persisted in sandbox metadata + audit
from birth, so a later principal dimension has something to key on.

## Evidence note — the session-bind survey (2026-08-09)

Measured before the `ssh-signing` binding encoding locks, because the binding's
destination dimension (a host key — decision 3's destination note) is only
worth what real clients actually supply. Rig,
method, and honest limits: [`spikes/ssh-session-bind-survey/`](../../../spikes/ssh-session-bind-survey/README.md);
raw evidence in that spike's `results/`. Nine signatures across eight legs, on
a throwaway agent/key/sshd — the four findings that bear on this PRD:

1. **Two binding channels, not one.** Every transport signature from OpenSSH
   10.3p1 (`ssh`, `scp`, `sftp`, `rsync`, `git push`, `git clone`) carried
   *both* `session-bind@openssh.com` *and* the
   `publickey-hostbound-v00@openssh.com` method, naming the same host key with
   zero disagreements. *Scope note (2026-09-04):* measured against the
   survey's own loopback OpenSSH sshd. A git hosting front end does not
   negotiate the hostbound method; against GitHub the expected shape is
   session-bind + classic `publickey`, and the 3.4 dogfood records which
   channel bound.
2. **The hostbound method is the stronger channel** — it is the reason for the
   amendment to locked decision 3. The host key rides inside the signed blob,
   so the parser this PRD already mandates yields the destination directly, with
   no per-connection extension state to track or trust.
3. **Pre-8.9 degrades cleanly, and no worse than assumed.** OpenSSH 8.4p1 sent
   plain `publickey`: no extension, no host key, user + service only. The
   degradation is binary — a client has both channels or neither — which makes
   "record client capability in audit" a two-valued fact rather than a spectrum.
4. **SSHSIG has no destination to bind, on any version.** Git commit signing
   opens no session, so `git`-namespace signatures carry no host context at
   all. Host-shaped binding is structurally inapplicable there; the namespace
   allow-list is the whole control, as this PRD already assumes.
5. *(Added 2026-09-04, from the same records.)* **Forwarding intent is on the
   wire.** Every bind carried `is_forwarding` — twelve of twelve `false`, no
   leg used `-A` — so the flag is decision 2's refusal signal, and its
   positive case has no recorded sample: the taint is tested synthetically.

One operational finding, for the phase-2 `proxenos-ssh enable` flow rather than
this phase: a global `IdentityAgent` in `~/.ssh/config` **silently overrides
`$SSH_AUTH_SOCK`** — the survey's first run recorded zero traffic for exactly
that reason. Any host-side brokering flow that assumes the environment variable
suffices is bypassed with no error. (Inside a sandbox the injected socket is
unambiguous ONLY when no operator ssh config carrying `IdentityAgent` is
mounted into it — the G1 qualifier below. Phase 2 closed with
`IdentityAgent: reserved` in its generated stanza; writing it for a
host-side shell is phase 4's remote-seat case, not this phase's.)

## Milestones and gates (re-partitioned 2026-09-04)

**This phase — the sandbox passthrough filter (the former Increment 1), built
as four milestones and one fleet-ops window** (labels `gortyn/3.x`, evidence
`results/M3.x.jsonl` — the phase-2 pattern):

| Milestone | Scope | Gates |
|---|---|---|
| **3.1 protocol core** (pure; no daemon) | length-prefixed codec/framing; the to-be-signed parser for classic `publickey`, `publickey-hostbound-v00@openssh.com` and SSHSIG; session-bind parse + host-key-signature verification + session-identifier match + the forwarding taint; the message allow-list; the identities filter (comment → fingerprint); the verdict adapter onto `ClassOperation::SshSigning` through the shared phase-1 verify path; an in-process fake upstream agent; proptest + table-driven twin; the cargo-fuzz corpus stood up; **the security review, here, on the pure crate** | **G2** (whole) |
| **3.2 daemon door, Linux** | the upstream-agent config key (unset ⇒ `unavailable`); proxd as a client of the operator's upstream agent; the per-sandbox `agent.sock` listener in the control directory; the `Mount` directive (the `InferenceSocket` precedent) injected by `resolve_launch`; the engine-plane grant at tag 28, recipe-declared, pre-issued by `recipe_launch` (presence-only); the recipe content hash persisted at sandbox birth (the ADR 0029 duty); a read-only key→`device_uuid` lookup over the pin store (none exists today); the audit kinds; the youki mount | **G1** (container); **G3** baseline — a PROPOSAL |
| **3.3 VM backends** | the guest shim; ONE agent port **52007** on AVF (vsock) and Firecracker (mux) — the AVF **52003** planned here was amended to the uniform number at the 3.3 plan (2026-09-08; the build notes below); base-image rebuilds (the images are SHA-256-sentinelled); AVF first | **G1** (AVF, then Firecracker) — **MET** 2026-09-09, `results/M3.3.jsonl` |
| *fleet-ops window* (not a milestone) | the seq-4 ceremony: the validity refresh due before `2026-10-01T19:26:11Z` PLUS the first `ssh-signing` grants — one ceremony; the set re-carries the standing `ssh-admission` records (their windows run to 2026-10-28; re-cut by hand if wanted — `future/0100` is unbuilt); the loopback runbook's §10 flip-script rehearsals on fulla and odin | — |
| **3.4 evaluate + close** | **G4** on the real fleet with a real OpenSSH ≥ 8.9 client; the dogfood — a sandboxed Claude Code pushing to GitHub through the operator's agent, recording which channel bound; the G1/G3 brackets ratified or retained (the house rule); close text in this header; workspace `0.26.0` | **G1–G4** rulings |

Per-backend plumbing, grounded:

- *Container/youki (Linux, 3.2):* `agent.sock` beside `daemon.sock` and
  `inference.sock` in the per-sandbox control directory (the directory is
  what gets bind-mounted), injected via a `Mount` directive following the
  `InferenceSocket` precedent — platform plumbing, never recipe content.
- *AVF (macOS, 3.3):* vsock port **52003** — a new data-plane port, carrying
  the documented justification the invariant demands: per-signature
  request/response traffic is a data plane like egress (52001) and inference
  (52002), not a host-mediated control operation, and the guest must expose
  it as a filesystem `SSH_AUTH_SOCK` unix socket, which the control-frame
  oneof cannot be. *As built (3.3, 2026-09-09):* port **52007**, uniform with
  Firecracker — settled at the 3.3 plan so the guest ABI stays constants-only
  (AVF leaves 52003–52006 unallocated); the justification as recorded in
  invariants.md is per-CONNECTION agent state (a stream mux inside the frame
  protocol otherwise), the adversary's bytes off the credential/exec
  connection, and the filesystem-socket shape — throughput is not the
  argument.
- *Firecracker (3.3):* mux port **52007** (52003–52006 are the 9p share
  plane — `P9_SHARE_PORT_BASE = 52003`, `MAX_P9_SHARES = 4`; 52007 is
  unallocated). *As built:* `v.sock_52007`, bound before `InstanceStart` iff
  the directive, served by the container tier's accept loop verbatim.
- *HCS/Windows:* deferred (decision 8).
- *Guest side (3.3):* a minimal `proxenos-*` guest shim bridges a guest-local
  `SSH_AUTH_SOCK` unix socket to the vsock/mux port — a named deliverable
  (base-image addition; the guest image is SHA-256-validated, so this is an
  image rebuild). A new binary or a mode of `proxenos-agent-entrypoint`,
  which already dials vsock and carries selftest modes — 3.3's call. *As
  built:* a third relay arm in the entrypoint's daemon loop, gated by
  `PROXENOS_AGENT_LISTEN` through the `proxenos.env.<i>` tokens (the
  `PROXENOS_INFERENCE_LISTEN` precedent) — not a binary, not a CLI mode; the
  SSH client files reach the guest by the `SshClientFiles` control frame
  (tag 17).

*3.2 build notes (2026-09-07; PR #308, draft — the door, P3-10..P3-16, on
`main` 6a9bcfc; the network path of decision 9 follows):* three recorded
deviations from the build plan. **P3-11** the upstream client holds ONE
upstream connection per sandbox client connection (opened at the first
forwarded request, held for the connection's life, never retried after a
successful write), not a connection per request — request order is kept on
one stream and a partial upstream reply closes the client connection;
`future/0109`'s parenthetical is corrected to match. **P3-14** the recipe
content hash rides `SandboxSpecProto.recipe_content_hash` (tag 11) inside
the persisted `spec_payload`, plus `sandbox.created` field 9 and
`recipe.launched` field 8 — no column, no migration; the raw create door
clears a client-supplied value and only `recipe_launch` sets it; the
metadata READ is decision 9's `SandboxSummary.recipe_content_hash` (tag 13)
— as built at S7 (P3-14b): `Sandbox` carries the hash as a read-time
projection of the persisted spec BLOB (no column, no migration), every
backend copies it from the spec at create, and `sandbox_to_summary` answers
it on List and Get; pinned at the wire by
`sandbox_summary_carries_the_recipe_hash_on_get_and_list` (a raw create
answers empty there too) and at the store by
`recipe_hash_is_projected_from_the_spec_payload`.
**P3-15** two audit kinds, not four: `agent.request` (every judged request —
served, refused, denied — with the parsed context, grant reference,
`posture`, timing, `client_capability` `destination_bound |
destination_unbound` for a parsed userauth, `presence_capability`) and
`agent.connection_closed` (`reason` ∈ `eof | framing | io | sandbox_closed |
capability_denied`, request count, duration); registered kinds 58 → 60.
Also as-built: the presence grant is `agent_brokering = 28`, a `UnitGrant`
automatically issued only by `recipe_launch` (`Attenuable` matches itself;
never template-seeded, the owner set stays 8). Explicit issuance through the
existing `IssueCapability` door remains available to an authorized holder of
`CapabilityIssue` (ADR 0007); a raw `SandboxCreate` may supply that grant,
subject to the same presence check and without recipe provenance. Pinned by
`agent_create_requires_its_capability_and_cannot_assert_recipe_provenance`.
The `Mount::AgentSocket` directive (mount tag 5) carries the capability id
and is injected by `resolve_launch` iff
the recipe declares `agent_brokering` (recipe tag 25; old descriptors decode
false); a duplicate directive or an `SSH_AUTH_SOCK` env conflict refuses
`bad_request`; the AVF, Firecracker and HCS backends refuse the directive
typed until 3.3; the Linux base image gains `openssh-client`. Known and
documented in the door's module doc: a forward cancelled by teardown between
the verdict's detached spend + `grant.allowed` append and the upstream reply
leaves no `agent.request` row (`agent.connection_closed` with
`sandbox_closed` correlates). Validated: the full macOS gate; the real gate
on odin via `tools/fleet/remote-gate` (the youki tests on a base image
rebuilt with `openssh-client`); the real Git/OpenSSH SSHSIG round trip
(`real_git_sshsig_uses_the_broker_and_openssh_upstream`, opt-in via
`PROXENOS_TEST_AGENT_CLIENTS=1`); CI fully green. Discriminate proofs, each
observed red on the pre-fix code through the `discriminate` suite, then
green:

| Protection | Test | Red run |
|---|---|---|
| A counted spend keeps its audit after cancellation | `cancellation_after_a_counted_spend_keeps_its_audit_without_signing` | `20260907-091833Z-60936-000000` |
| Parsed user/namespace obey the grant's scalar rule | `users_and_namespaces_require_the_grant_formats_renderable_scalars` | `20260907-092022Z-64329-000000` |
| A verified bind records its destination before any signature; `query` does not | `verified_bind_records_its_destination_before_any_signature_and_query_does_not` | `20260907-092244Z-64884-000000` |
| A raw create cannot claim a recipe hash | `agent_create_requires_its_capability_and_cannot_assert_recipe_provenance` | `20260907-093048Z-67450-000000` |
| Teardown keeps a judged refusal's audit | `teardown_preserves_the_audit_of_an_already_judged_protocol_refusal` | `20260907-094223Z-75857-000000` |
| Userauth binding metadata is distinct from the presence permission | `userauth_audit_reports_observed_binding_capability` | `20260907-095328Z-77614-000000` |
| A broken upstream reply closes the client before any pipelined request or reconnect | `upstream_framing_fault_closes_before_a_pipelined_request_or_reconnect` | `20260908-185323Z-14972-000000` |
| Client framing, fragmentation and I/O determine the close reason after draining | `client_framing_and_io_close_reasons_follow_the_drained_bytes` | `20260908-185648Z-15776-000000` |
| Established upstream write failure is terminal; an initial dial failure can recover | `closed_upstream_write_is_terminal_for_the_client` + `initial_upstream_dial_failure_allows_the_first_connection_to_recover` | `20260908-191314Z-21366-000000` |
| State-directory binds WARN even read-only; the event itself, not just the count, is pinned | expanded N12 tables + `read_only_state_binds_emit_a_socket_warning_without_agent_brokering` | `20260908-191843Z-25686-000000`; WARN-only deletion `20260908-191939Z-26020-000000` |
| Applicable host-key revocations survive port, wildcard and terminal-dot matching; opaque hashed revocations fail closed | `derive_known_hosts_table` + four revocation/lookup regressions | `20260908-192626Z-30716-000000` (5/5 red on original) |
| Wildcard matching honors all negatives and empties all trust on budget exhaustion | exhaustive-language and budget-exhaustion regressions | `20260908-192801Z-31210-000000` |
| The concrete-name shortcut cannot bypass the matching budget | `concrete_positive_matching_is_charged_for_worst_case_backtracking` | `20260908-193045Z-31761-000000` |
| Transient accept exhaustion preserves held clients and recovers queued/fresh peers | `agent_listener_recovers_descriptor_exhaustion_without_cancelling_held_clients` | `20260908-194253Z-40864-000000` (original loop red) |
| Exhaustion actually suspends; refusal events WARN once per listener, then DEBUG | `accept_error_recovery_suspends_exhaustion_and_preserves_fatal_faults` + strengthened refusal test | `20260908-194355Z-41346-000000` (pause/log deletion, 2/2 red) |
| CONNECT rejects non-HTTP success lines and over-limit terminated heads across read splits | `egress_connect_handshake_requires_an_http_status_line` + `egress_connect_reply_head_limit_is_independent_of_read_boundaries` | `20260908-195129Z-47109-000000` (exact original parser, 2/2 red) |
| Refused port 80 is tcp; canonical protocol order is pinned beyond Https-first | expanded refusal integration test + `admitting_protocol_table` | `20260908-195724Z-51967-000000` (original label and Ssh/Http swap, 2/2 red) |
| M3.2 rejects missing/misleading policy, identity, mirror and per-commit evidence | validator self-test, expanded 22 → 55 mutations | new self-test on original implementation exits 1: `missing mirror was not refused (problems: [])`; corrected self-test `20260908-200434Z-57560-000000` |
| The matching budget admits an honest fleet-sized store (20,000 `host,ip` lines, two-port wildcard destination) | `derive_known_hosts_budget_admits_a_fleet_sized_store` | red at the 1M budget `20260908-210529Z-75837-000000`; the resized charge test red without its charge `20260908-210625Z-76299-000000` |
| The control and inference accept loops survive descriptor exhaustion (Linux-only, real `RLIMIT_NOFILE`) | `control_listener_recovers_descriptor_exhaustion_before_the_entrypoint_hello` + `inference_listener_recovers_descriptor_exhaustion_without_losing_queued_peers` | odin, uncaptured: 3 exhaustion tests run / 3 passed; both loops spliced to a raw accept → 2/2 red; restored green |
| The derived known_hosts consults OpenSSH's bare-name fallback for a non-default port; an exact host inherits an overlapping wildcard's ports; an overlong subpattern never revives | `derive_known_hosts_keeps_bare_name_lines_for_non_default_port_lookups`, `derive_known_hosts_exact_hosts_inherit_the_ports_of_overlapping_wildcards`, `parse_hosts_field_refuses_an_overlong_subpattern_like_openssh`, `derived_store_reaches_the_source_store_verdict_under_a_real_client` | `20260908-223017Z-91955-000000` (2/2), `20260908-223044Z-92408-000000` (2/2), `20260908-223112Z-92865-000000`; the oracle (a real `ssh` against `sshd -i`) REVOKED on both stores, macOS and odin |
| The control exhaustion test observes the backoff (a vacant reserve) | the rewritten `control_listener_recovers_descriptor_exhaustion_before_the_entrypoint_hello` | odin: raw accept → red; the ipc `Backoff` arm returning → red; restored green |
| Wildcard bare-name trust on a non-default port is withheld beside any hashed line (an unresolvable pin could block the fallback in the source) | `derive_known_hosts_withholds_wildcard_bare_trust_beside_unresolvable_hashed_pins` + the oracle's changed-pin case (source CHANGED, derived UNKNOWN) | `20260908-230340Z-4638-000000` (2/2 red without the withholding) |
| Under that hazard a wildcard pattern crosses as trust only by its own reach (bracket-anchored), whichever target admitted it; the policy is judged as a whole | `derive_known_hosts_holds_bare_capable_wildcard_patterns_by_their_reach` + the oracle's D and E (source CHANGED, derived UNKNOWN) | `20260908-233843Z-16577-000000` (2/2 red with every pattern treated as bracket-anchored) |

*Note (2026-12-27, ADR 0039): the code of the Linux container is gone, and with it
`control_listener_recovers_descriptor_exhaustion_before_the_entrypoint_hello` and
`inference_listener_recovers_descriptor_exhaustion_without_losing_queued_peers`. In a micro-VM
`control_mux_recovers_descriptor_exhaustion_before_the_entrypoint_hello` and
`inference_mux_recovers_descriptor_exhaustion_without_losing_queued_peers` check the same of its
own accept loops. The recorded runs stand.*

*S7 (2026-09-07, the network path of decision 9, PR #308 still draft):*
P3-19a the admission rule (`NetworkPolicy::admitting_protocol`, the proxy's
one policy read; a refused target's rows carry the scheme-default macro's
label — `:22` → `ssh`, `:443` → `https`, else `tcp` — settled at the S7 plan
review), P3-19b the `--egress-connect` ProxyCommand mode (exit 255 + one
line before the tunnel; the pump is `relay_pump`'s two-thread copy, not
`poll`), P3-19c the image drop-in (Debian reads `ssh_config.d/*.conf`
first; a missing Include target is ignored — both observed in the rebuilt
image), P3-19d the stanza + the derived known_hosts (Linux backend; the
files ride the existing read-only control-directory bind; the derivation
is OpenSSH-faithful — per-destination negation, the 20-byte salt rule,
marker validation, alias trimming; the hashed-line pin uses real
`ssh-keygen -H` vectors because a fixture computed by the code under test
stayed green under the HMAC splice), P3-19e the `.ssh`-bind WARN, and
P3-14b `SandboxSummary.recipe_content_hash = 13` (the pin split three ways
because the kickoff's single extension could not discriminate the
projection). Observed for S8: OpenSSH resolves `~/.ssh/config` from uid 0's
`/root` on the read-only rootfs, so the stanza is not overridable inside a
container sandbox. Deferred to the S9 fix round, veto-able: the `derived`
hostname on the agent audit row; emitting `protocol_not_allowed`.

*S8 (2026-09-08, the G1 rig + the G3 proposal + the M3.2 record, PR #308
still draft):* P3-17 as-built —
`crates/proxenos-daemon/tests/integration/ssh_e2e/g1.rs`, the container-tier
rig: a REGISTERED `DnsAllowList` recipe declaring `{exact localhost, ports
[p], [Ssh]}` + `agent_brokering`; an unmodified `git clone`/`push` through
the injected stanza, the CONNECT proxy and the brokered userauth signature;
the undeclared-port 403 refusal (attempt row `tcp`, denial
`destination_not_in_policy`); revocation on a HELD agent connection with
positive controls (12/14 before, 5 + EOF after, the upstream untouched, a
fresh connection refused with its own `capability_denied` row, the sandbox
still active); the agent and network audit rows for all of it. Three
deviations from the kickoff: a REAL `ssh-agent` behind a rig-owned recording
relay (not a ported in-process fake); the held connection is the rig's
host-side raw client on the sandbox's own `agent.sock` (no in-image client
holds one across a pause); self-detect rather than an env opt-in
(`remote-gate` forwards no env). Proofs on odin: the proxy re-pinned to
Https → red (ce923cba); the `IdentityAgent` line dropped → red (12afb957);
the presence check hoisted to once per connection → the held connection red
while the fresh-connection step stays green, the unit pin red with it
(d85b191e); green c58409dd. The rig's first real run FOUND a defect: the
`--egress-connect` pump's `io::copy` became a socket→pipe `splice(2)` that
holds the pipe mutex while sleeping, deadlocking single-threaded `ssh` at
KEX until `LoginGraceTime` — fixed in `8e33735` with a read/write pump and a
real-pipe unit test red under the old pump (29387225); the S7 socketpair
test could not see it. P3-18: `g3_brokered_sign_latency_vs_direct_upstream`,
the same raw client and SSHSIG request N = 30 times through `agent.sock` and
through the relay to the real agent — brokered p95 987 µs / direct p95
313 µs / delta 674 µs on odin, posture off: a PROPOSAL under the bracket,
unratified until 3.4; the on-posture verdict cost is unmeasured. M3.2
landed: `results/M3.2.jsonl`, ASSEMBLED by
`tools/gortyn-m32/validate-m32-evidence.mjs` from the odin transcripts
(`M3.2-odin-*`, `M3.2-s7-pins.txt`; the runner `tools/gortyn-m32/run-m32.sh`),
seven criteria evaluated, verdict MET on the container tier; the
validator's 22-mutation self-test and the `m32-evidence` suite in the
panoptest `evidence` gate (20260908-092436Z-73608-000000 met on all four
records). G2 re-cut at the branch head (the M3.1 record's pin named a
protocol core that 9aedf95 + 6df01a2 had changed): framing 7900467 / tbs
28086983 / session_bind 75010 runs, clean, corpus 34/11/11. Attribution by
listener is a documented posture (`sandboxing.md`), not a finding; the
invariants text now says "every request", which is what the code did.
Deferred to S9 beside the Q2 optionals: the state-dir-bind WARN gap and
the agent-socket backpressure observability (the S8 adversarial pass).

*As-built note (2026-10-29, future/0158):* the G1 rig's destination moved off
loopback; see the note under P3-17 below.

*S9 (2026-09-08, the fix round before the door review, PR #308 still
draft):* the two S8 findings closed, the two S7 optionals settled, the
as-built re-read done. **C1** the N12 net's third hook: a writable `Bind`
overlapping the daemon's state directory WARNs at create (`state_dir`
beside `ssh_config_dir` / `client_binary_dir` — `sandbox-sockets/<id>/`
under it holds every sandbox's control, inference and agent sockets beside
the audit database and the pin store). Its original writable-only scope
is corrected by the independent door review below: read-only mounts also
permit socket connections. The state dir reaches the kernel as
`Kernel::state_dir` (the `ssh_pins` `OnceLock` idiom: set by the daemon at
startup, unset in kernel tests ⇒ that hook is not checked); pinned by the
three N12 tables — the third `paths_overlap` arm spliced out → 3 run / 3
failed (`20260908-175910Z-2165-000000`). **C2** the agent accept loop
reports a refused push: `run_uds_agent_listener_loop` (the inference twin's
shape) WARNs once per listener, then debug, and the stream drops so the
guest reads EOF; pinned by
`agent_listener_drops_a_refused_connection_and_keeps_accepting` (a one-slot
queue: the first connection queued and open, the second EOF, the loop
alive; the daemon side gone: every connection EOF) — on odin the refusal
branch spliced to `return` turns it red (`2493cd99-f167-41cc-b062-84cba5b753ea`),
restored green (`b1dcf197-e0d9-45cb-9312-709dbf528fc2`); `remote-gate fast`
PASSED and the G1 rig ran for real beside it (`74b9eba9-421f-48b4-92cd-344610efdb6c`).
Decided, recorded in the door's module doc: **no idle read deadline** —
OpenSSH's own agent has none, and a library client that opens
`SSH_AUTH_SOCK` early and signs late (paramiko's `Agent`, for one) would
see EOF on its next request; 64 held connections wedge only the sandbox's
own door, the WARN is the trace, the 3.4 dogfood is the revisit trigger.
The S7 optionals: `protocol_not_allowed` stays a reserved reason with no
producer — under ADR 0037 a declared host+port is admitted under its
declared protocol, so a miss is `destination_not_in_policy` and no "right
host, wrong protocol" case exists (network-policy.md says so); the
`derived` seat NAME on the agent row is placed at 3.4 with G4 (field 27 by
append; `derived_device_uuid` = 14 is the uuid half today; the name needs
the fleet view's uuid→name binding, which G4's real-fleet evaluation
supplies). *Recast 2026-09-15 (gortyn/3.4 plan D2): field 27 is decided
AGAINST, not deferred — no authoritative seat-side name exists (ADR 0030
decision 6 removed wire labels; tag 98 carries none; the "fleet view's
uuid→name binding" has no code), and a name in a fleet-readable hash chain is
written forever. The decoration stays `derived_device_uuid` (14). Reopening
trigger: a phone-signed naming artifact — and even then render-at-read is
preferred.* The as-built re-read: `signing_verdict`'s "no production caller
until phase-3" (invariants.md, `ssh.rs`) → the door; the tag-28 bullet's
"per-accept check" → per-request (it contradicted its own "every REQUEST"
clause); `future/0109`'s per-connection stream marked as built; the sandbox
README's `Mount` list gains `InferenceSocket` / `AgentSocket`; a new
invariants.md bullet for the two `agent.*` kinds, the closed-reason set, the
single-sited `capability_denied`, the per-request check and the listener
attribution, with CLAUDE.md's one-line pointer (the file trimmed 39,921 →
39,651 bytes). **The CI runner** (`hlin-1`, CI run 34210798953; probed
2026-09-08): SELinux enforcing; the runner unit runs in `initrc_t`;
`/usr/bin/ssh-keygen` is `ssh_keygen_exec_t`; from a transient service
unit as `ghrunner`, `ssh-keygen` writes a key directly into `/tmp`
(`tmp_t`) but fails with "Saving key … failed: Permission denied" into a
`mktemp -d` subdirectory of `/tmp` (labelled `initrc_tmp_t`) and into the
runner home (`user_home_dir_t`); from an unconfined shell the same
subdirectory is `user_tmp_t` and the write succeeds; no AVC is logged. The
CI failure's path was `/tmp/.tmpVqocDF/hostkey` — the first shape.
Consistent with `ssh-keygen` running confined when spawned from the service
domain; not confirmed by an AVC. The fix is the runner's (the infra repo);
until it lands the rig self-skips in CI with its reason and is real on
odin's `remote-gate`. This is the re-review the Checkpoint names ("3.2
re-reviews only what it adds"): the external door review ran at S9b
(the paragraphs below), briefed at the worktree's `.claude/codex-brief-308.md`.

*Independent door review correction (2026-09-08; maintainer-approved):*
state-directory binds now WARN in both modes, including in a sandbox that
has no `AgentSocket` directive. A read-only Linux bind still exposes live
UNIX sockets; another sandbox can use the mounted listener's attribution
and presence capability. The N12 net remains lexical and advisory, with
the writable ssh-hook rule unchanged. The expanded warning tables and
`read_only_state_binds_emit_a_socket_warning_without_agent_brokering` pin
the warning count and the actual WARN event.

*Independent door review — operator revocations (2026-09-08):* the
derived trust store now judges exclusions per effective-port lookup token,
keeps intersecting wildcard revocations, and includes the terminal-dot
alias that policy admits and default proxied OpenSSH retains. The former
aggregate-port/textual-wildcard matching could discard a revocation while
keeping ordinary trust. For an opaque hashed revocation, the maintainer's
Q3 decision is fail-closed: suppress wildcard provisioning and emit retained
exact destinations only as exact tokens. A bounded matcher intersects the
target and source-positive languages minus all source negatives; exhausting
its shared work budget empties the entire derivation and WARNs, so a later
unchecked revocation cannot disappear behind earlier trust. No stanza,
protocol-label, wire-field or signature-authority change.

*Independent door review — listener recovery (2026-09-08):* transient
accept errors no longer return from the agent listener and cancel its held
clients through the handle's drop guard. The portable Unix loop shares IPC's
descriptor reserve, error classification and exhaustion backoff; fatal errors
and explicit teardown still close it. A nextest-isolated real descriptor-limit
test proves recovery with a held client and queued/fresh peers. The S9 refusal
test now captures actual WARN/DEBUG events and sandbox IDs, replacing its
inspection-only claim; deleting the log branch fails while the existing
EOF/continued-acceptance assertions alone would remain green. The queue and
active-connection budgets, no-idle-deadline posture and listener attribution
are unchanged.

*Independent door review — CONNECT replies (2026-09-08):* the
ProxyCommand handshake now requires HTTP/1.0 or HTTP/1.1 and a three-digit
status, and counts the terminating CRLFCRLF inside the 8192-byte head limit.
Previously `nonsense 200 okay` was accepted, and an 8193-byte terminated head
could evade the cap when its terminator arrived in the same read that crossed
it. The private portable parser uses prescribed read boundaries in tests;
a single TCP write cannot promise the single read the original surplus test
assumed. Tunnel surplus is excluded from the head limit and preserved. The
Linux explicit read/write pump and its real-pipe deadlock pin are unchanged.

*Independent door review — refusal labels and admission-order pin
(2026-09-08):* refused-target labels now apply exactly the settled macro
(22 → ssh, 443 → https, otherwise tcp). Reusing admission's scheme-affinity
helper had incorrectly labeled a refused port 80 as http. The proxy's actual
audit and mirror rows are checked for all three labels, including port 80;
allowed labels still come from the admitting declaration. The admission table
now distinguishes Ssh/Http/Tcp canonical ordering, port-affine Http and its
allow_http fallback, including overlapping destinations. Swapping Ssh and Http
survived all 39 original capability tests in the isolated review probe; it
fails the expanded table. Production admission order is unchanged.

*Independent door review — evidence discrimination (2026-09-08):* the
M3.2 validator now checks the actual brokered SSH-only recipe and matching
clone port, exactly one listed key with its fingerprint in the identity field,
audit/mirror counts and decisions/reasons, host/pin provenance, and each S7
proof witness inside its own commit body. The clean fixture is independent of
the production proof-requirement table. All 33 added corruptions survived the
original validator in the isolated probe; the new self-test on that original
implementation exits 1 at the missing mirror. The corrected 55-mutation
self-test and unchanged historical evidence pass the named suites
(`20260908-200434Z-57560-000000`, `20260908-200434Z-57556-000000`); their
stdout was inspected because panoptest's generic parser records exit status
only. No record or transcript was edited; validation of those historical files
does not establish G1/G3 for this review's new runtime revision.

*S9b (2026-09-08, the confirmation pass over the door review, PR #308
still draft):* the eight review commits above CONFIRMED — every
production diff re-read, every cited discriminate run re-observed from
the local panoptest store (the killed-test names match), the validator
re-run on the historical record and its 55-mutation self-test, the hard
boundaries checked (`results/`, the transcripts, the protos, the
manifests, the reason sets and the tag map byte-unchanged), the full
local gate and odin's `remote-gate fast` green on the reviewed tree, the
three Opus lenses holding on the final tree. Four claims the fixes rest
on were checked independently (OpenSSH 10.3 keeps the lookup hostname's
trailing dot; a read-only bind permits socket `connect(2)` — the kernel's
read-only check exempts socket inodes and the G1 rig itself connects
through the read-only control-dir bind, so the S9 "cannot `connect(2)`"
sentence was the wrong one and the Q1 doc correction is ratified; the
proxy's `HTTP/1.1 200` satisfies the strict parser; the refusal macro is
`22 → ssh, 443 → https, else tcp`). Three re-review commits followed the
operator's decisions: **`60c45ec`** the known_hosts matching budget 1M →
64M — measured on the tree (12–18 ns per unit, linear), the 1M budget's
concrete-name charge emptied the WHOLE derivation for an honest
`host,ip` store at ~500 lines against a two-port wildcard destination
(~1,000 one-port), a cliff a decade-old workstation or a fleet's
distributed `ssh_known_hosts` reaches; 64M holds a pathological store
near one second at one create (+6 MB) and clears ~25,000 two-port lines
(pinned by a 20,000-line store, red at 1M `20260908-210529Z-75837-000000`;
the resized backtracking-charge test red without its charge
`20260908-210625Z-76299-000000`); **`359ab6e`** the control and
inference accept loops on `UnixAcceptSupport` beside the agent loop (the
review's static finding, fixed here by decision rather than deferred:
the control listener is the sandbox's only door) — on odin the three
exhaustion tests ran uncaptured 3/3, both loops spliced to a raw accept
2/2 red, restored green; invariants.md and CLAUDE.md name the three
per-sandbox listeners; **`6ff0ac3`** `future/0111` (Q4 — the counted
audit flag can follow a newer grant set; recorded, an additive fix in
its own patch PR, trigger the first live set replacement) and
`future/0112` (noncanonical admitted names, a v1.0/phase-3 parser +
matcher change). One consequence of the derivation rewrite is noted, not
changed: a wildcard source line whose language intersects a declared
family crosses verbatim (S7 copied only `*` and the exact family form) —
no trust beyond the operator's own store for any host the policy
admits. M3.2 was then RE-COLLECTED on odin at `359ab6e`
(run `M3.2-2026-09-08-359ab6e`, nextest `4b7a44aa-be4f-49bb-82ce-5b0330b07deb`: G1 all five criteria pass on the container tier, G3 brokered p95 1062 µs / direct 457 µs / delta 605 µs at N = 30, posture off — a PROPOSAL still; evidence gate `20260908-212307Z-79631-000000`), superseding the S8 record that predated the review's
runtime changes (the S8 transcripts stay in git history); the record
re-derives and `panoptest check evidence` is met. **The follow-up (the
same day):** the six design choices were put back to the reviewer
read-only before the merge; it BLOCKED: the derivation modelled only the
bracketed lookup of a non-default port, while OpenSSH retries the BARE
host on `HOST_NEW` — so a bare-name revocation for `host:2222` and a
hashed `[host]:2222` revocation reachable through an overlapping
wildcard were dropped while the trust crossed, reproduced with a real
client. **`e742d89`** models both lookup paths per reachable port (an
exact host inherits the ports of the wildcards that match it), refuses
the 1023-byte subpattern OpenSSH ignores (trimming revived it), and
states the verbatim-line disclosure; pinned by three unit pins and a
real-client oracle (`ssh -p 2222` against `sshd -i` over the
ProxyCommand's stdio — REVOKED on the source AND the derived store, on
macOS and odin), each red under its splice (`20260908-223017Z-91955-000000`,
`…-223044Z-92408…`, `…-223112Z-92865…`). **`fde8d79`** the control
exhaustion test starts with a vacant reserve and observes the backoff
(odin: raw accept red, the backoff-returns mutation red). **`0cd61c8`**
`future/0113` (a wildcard-heavy store exhausts the budget at 100–500
lines per port — the constant's doc corrected), `future/0114` (an egress
/ ssh-admission audit row lost to a cancelled caller after a durable
spend), `future/0111`'s patch-PR requirements. The reviewer also found
the proposed key-scoped narrowing of the hashed-revocation suppression
UNSOUND (certificate cases), so the store-global rule stays. M3.2
re-collected a second time at `fde8d79` (run `M3.2-2026-09-08-fde8d79`, nextest `b0a1477f-9354-4f6c-9480-e4413b606339`: G1 all five criteria pass, G3 brokered p95 766 µs / direct 304 µs / delta 461 µs at N = 30, posture off; evidence gate `20260908-224600Z-95408-000000`). **The second follow-up:** the
fix put back to the reviewer BLOCKED again — two ORDINARY lines,
`*.corp.example B` and a hashed pin for `[api.corp.example]:2222` with
another key, under a glob-only policy: the source's bracketed lookup hits
the conflicting pin (CHANGED, refused, no fallback) while the derivation,
unable to resolve the hash for a wildcard member, drops it and the
client falls back to the bare name and accepts B. **`119156d`**
withholds bare-spelling wildcard trust on a non-default port whenever any
hashed line exists (revocations and bracketed trust still cross; the new
`GlobFallbackTrustWithheld` gap WARNs at create), states the real
property (source refuses ⇒ derived refuses, per reachable lookup and
presented key), and hardens the oracle (four verdicts requiring banner
AND stage; the changed-pin case — source CHANGED, derived UNKNOWN; a
hashed positive control); red without the withholding
(`20260908-230340Z-4638-000000`). M3.2 re-collected a third time at
`119156d` (run `M3.2-2026-09-08-119156d`, nextest `ff6c0e03-c301-4628-9a94-418acd433dab`: G1 all five criteria pass, G3 brokered p95 913 µs / direct 306 µs / delta 607 µs at N = 30, posture off; evidence gate `20260908-231651Z-7666-000000`). **The third follow-up:** the
per-target withholding BLOCKED again on three shapes with one root — an
emitted pattern's reach is not confined to the target that admitted it
(an exact neighbour or a broader family reviving `*.corp.example B`; a
`*` with a bracket-specific negative; a family split across two
declarations judged per entry). **`b9d46bb`** decides by the pattern
itself: under the hazard, judged over the whole policy, a wildcard
positive crosses only if bracket-anchored (`[…]:port` can never match a
bare name), exact neighbours are projected, revocations cross; pinned by
the reach test (D, D′, E, E′, F×3) and the oracle's D and E, red with
every pattern treated as bracket-anchored (`20260908-233843Z-16577-000000`).
M3.2 re-collected a fourth time at `b9d46bb` (run `M3.2-2026-09-08-b9d46bb`, nextest `03c2653a-6c7f-4bb6-bf30-82980fcbda7e`: G1 all five criteria pass, G3 brokered p95 731 µs / direct 345 µs / delta 387 µs at N = 30, posture off; evidence gate `20260908-234516Z-18455-000000`). **The fourth look: CLEAR** — no
remaining source-refused → derived-verified case on the reviewed paths
(a bounded 2.4-million-pattern enumeration of the reach predicate; a
268-comparison live matrix with real and certificate-bearing hosts, zero
escapes); the whole-policy spill and the predicate's conservatism are
accepted availability costs (`future/0113`); its two notes landed as
`ad9a4f4` (the WARN's attribution; a per-element membership row, red
under an `is_empty` mutation `20260909-000536Z-27872-000000`) after the
collection at `b9d46bb` — a log string and a test, no runtime path the
rig exercises. The round
and its follow-up are recorded in `phase-3-code-security-review.md`
§"gortyn/3.2 daemon door — the Codex review round (2026-09-08)".

*3.3 build notes (2026-09-09; PR-3 draft — the VM backends, P3-29..P3-33,
on `main` bcfe676; sessions S7a/S7b/S8a/S8b):* the plan
(`plan-gortyn-3.3-vm-backends`, four calls settled with the operator on
2026-09-08) and its deviations, recorded per item. **The port:** ONE
uniform agent port **52007** on both VM tiers — the AVF 52003 this PRD
planned is amended (the milestone row and the per-backend bullets above):
AVF leaves 52003–52006, the Firecracker 9p plane's numbers, unallocated, so
the guest ABI stays constants-only (the entrypoint's `AGENT_VSOCK_PORT`
mirrors `proxenos_sandbox::agent::AGENT_PORT`; no port on the wire, no new
token grammar). **P3-29a the guest shim:** a third relay arm in
`proxenos-agent-entrypoint`'s daemon loop, VM transports only, gated by
`PROXENOS_AGENT_LISTEN`; bind under a sibling temp name, chmod 0600, rename
(the canonical name is published at 0600; the temporary name can be visible
with its umask-derived mode before chmod, inside the one root trust domain).
There is no guest-side connection cap: the daemon broker's 32 driven + 32
queued connections bound admission to the broker, not the guest threads and
vsock dials created before admission or the host transport's callback queue.
When the daemon-to-client copy ends at EOF or an I/O error, the agent relay
shuts down both directions of the client socket, so an idle client cannot
retain a worker waiting for client input; the TCP relay arms retain
write-side half-close. `AgentUpstreamDial` is the one test seam (the vsock
dial has no loopback stand-in). **P3-29b + P3-30c the plumbing frame:**
`SshClientFiles` at `SandboxControlFrame.body` tag 17 — `known_hosts`
BEFORE `ssh_config`, temp+rename at 0644, stop at the first failure. This
prevents a stanza without its trust store on the initial install; the two
renames are not a transaction across repeated frames. The frame is sent once
at handshake step 5b after `CredentialEnv`, before `exec_in`, and bounded
by the 16 MiB frame cap, an over-cap derivation refusing `unavailable` at
create (chosen over `bad_request`: the spec is well-formed; the store and
the declared destinations are the resource that does not fit). The plan's
"the 64M matching budget, not the frame, is the binding limit" was WRONG:
measured (the table on `GUEST_RUN_DIR_TMPFS_BYTES`), a one-port rsa-4096
wildcard store crosses the frame cap (37.57 MiB) before the budget clears
at 52,675 lines, and the two-port shape lands within 100 KiB of it; the
per-sandbox `/run/proxenos` tmpfs (every AVF or Firecracker sandbox, brokered
or not) is sized `MAX_FRAME_BYTES + 2 pages` so the cap is the ONE limit. AVF and
Firecracker reserve that declared guest path: both `Bind` modes and `Tmpfs`
destinations equal to it, above it, or below it are refused `bad_request`
before starting a VM (`FeatureUnsupported`). The component comparison folds
`.`/`..` and the shipped `/var/run` → `/run` alias as it walks, including
`/var/run/..` → `/`; `/run/proxenos-data` is outside this reservation. It does
not resolve arbitrary guest symlinks or use host filesystem canonicalization. **P3-30a/b
the host listeners:** AVF's `plan_create → CreatePlan` seam (everything
`create()` decides before the first AVF call; the listener set `{52000} ∪
{52001 iff egress wired AND DnsAllowList} ∪ {52002 iff inference wired AND
the directive} ∪ {52007 iff the agent sink available AND a resolved
directive}` is ONE authority installed in one loop — the first pin of this
backend's port set), Firecracker's `bind_mux(52007)` iff the directive with
NO drop loop and `MAX_MUX_PORT` computed from the true maximum, the
container tier's accept loop reused verbatim on the mux; the create-time
gate hoisted from the container backend to both (a sink with an upstream, a
resolved presence capability, else `unavailable` before any VMM call); no
`DaemonSocket` precondition on the VM tiers (the socket lives on the
backend's own tmpfs); `/run/proxenos` in the Firecracker guest's landlock RW
set unconditionally. The independent review found a host admission gap
outside the broker's 32+32 bound: the vendored AVF listener (`arcbox-vz`)
queued callback connections without a bound and held their duplicated
descriptors as raw integers, so a guest burst could allocate host descriptors
before broker admission and a listener dropped with entries queued leaked
them — on every per-VM port, since v1.0/3.5, not only 52007. Fixed in the
vendored patch after the round (the operator's call: `third_party/` fixes are
this repo's own): the callback backlog is bounded per port at the port's
own consumer's admission depth (`NativeMacOsVmBackend::listener_backlog`:
1 handshake on control, `MAX_INFLIGHT_EGRESS` = 256 on egress,
`INFERENCE_QUEUE_DEPTH` = 16, `AGENT_QUEUE_DEPTH` = 32 — the re-review's
answer to "is 32 wrong for any port": one depth for all four refused egress
bursts the daemon would have admitted; the callback refuses beyond the depth)
and each queued entry owns its descriptor (`OwnedFd`), pinned hermetically by
`avf_listener_backlog_is_bounded_and_queued_descriptors_close` (red under an
unbounded depth, a leaked refusal and a never-closing queue) and
`avf_listener_backlog_per_port_is_the_consumers_admission_depth`. **P3-30d/e:** one `agent_sink` per Unix host handed to all three
backends; the registry's pre-gate narrowed to the Windows-only
door with the codec's verbatim text (`WINDOWS_AGENT_SOCKET_REFUSAL`); the
refusal/admission table is four pins — two refusals (the registry door on
the Windows lane, the codec translator everywhere), two admissions (the AVF
gate table, the Firecracker mux test) — claimed with the Windows CI lane.
**P3-31 the images:** the AVF and Firecracker Containerfiles gain `openssh-client`, the
`ssh_config.d` Include, the `/usr/local/bin/proxenos-agent-entrypoint`
symlink (the stanza bytes identical on every tier) and `RUN ssh -V`; the
AVF `/run/proxenos` mountpoint lives in the `/sbin/proxenos-init`
TRAMPOLINE, not the rootdisk — Debian's initramfs moves its own tmpfs onto
`/run` and shadows a baked directory (a baked image was built first and
died at the prelude, exit 64); the Firecracker rootdisk keeps its baked
directory. Baselines: macOS guest `20fc39db…` (149,358,809 B); Firecracker
rootdisk `7355ca67…`, archive `f1b3f4df…` (115,760,318 B), vmlinux
unchanged. **P3-32 G1 on both VM tiers:** the rig tier-parameterized
(`Tier { Container, Firecracker, Avf }`, `run_g1`; `g1_macos.rs` in the
`avf-vms` nextest group and gate.sh's avf lane); step 4's held connection
is an in-guest `node` holder (`g1_holder.js`, crossing INTO the guest over
the writable workspace share at step 4 — never baked into an image)
rendezvousing over `ready`/`go`/`result.json`, the four facts (12, 14
before; 5 + EOF after, the upstream untouched) asserted once in the shared
body; the holder's EOF wait (10 s) is shorter than the rig's result wait
(30 s) so a served post-revoke sign fails on the KIND, never a timeout;
the once-per-connection presence-check splice red on BOTH tiers. The
holder also times 10 in-guest SSHSIG round trips as an OBSERVATION of the
relay + vsock hop (thor p50 909 / p95 1059 µs; odin p50 968 / p95 1113 µs
at the record) — recorded, never a criterion; G3 stays the container-tier
proposal. **M3.3 landed:** `results/M3.3.jsonl`, ASSEMBLED by
`tools/gortyn-m33/validate-m33-evidence.mjs` from the thor AVF leg
(621a2e3, nextest c7ea3430) and the odin Firecracker leg (f4a6d33, nextest
36b0f468; the runner `tools/gortyn-m33/run-m33.sh`, one tier per host,
either self-skip shape a hard failure), the G1 body shared with M3.2
through `tools/gortyn-evidence/g1-criteria.mjs` (extracted; the M3.2
record and its 55-mutation self-test the oracle, `--assemble` byte-equal);
eleven criteria (`G1.avf.*`, `G1.firecracker.*`, `P3-29-32.pins` — the
plan's `P3-29-30.pins`, widened because the rig also leans on the images
and on itself), verdict MET; the validator's 102-mutation self-test and
`m33-evidence` in the panoptest `evidence` gate
(20260909-192017Z-84384-000000 met on all five records). **3.3 review notes
(S8c, 2026-09-10):** the Codex round over the whole artifact landed eleven
signed commits (one High, three Medium, seven Low as the reviewer classed
them; the record's "gortyn/3.3 VM backends — the Codex review round"
section carries each with its observed discrimination): the AVF supervisor
now aborts the accept loops it used to detach; both VM creates reserve
`/run/proxenos` against recipe mounts (`bad_request`, the `/var/run` alias
folded); the G1 rig and the shared validator join the held refusal to the
same connection's positive controls; the agent relay reaps both workers on
upstream EOF; three validator gaps and three test-shape gaps closed; the
teardown snapshot carries the pending files. The High — the vendored
`arcbox-vz` accept callback's unbounded queue of bare descriptors — was
fixed in the vendored patch (above). The confirmation pass re-observed
every runtime fix by fresh splices on thor and odin, found the AVF gate
lane had never signed the sandbox test binary (its live-VM tests
PARITY-SKIPped; the lane now signs and surfaces skips), and re-collected
M3.3 on both hosts at the final code commit. No version bump (3.4 closes
at `0.26.0`).

> **Note (2026-11-01):** `avf_listener_backlog_is_bounded_and_queued_descriptors_close` retired by the AVF port (#796, `proxenos-avf`); the claim is now pinned by `admit_table` and `admit_matches_a_bounded_queue` in `crates/proxenos-avf/src/pins.rs` (the depth, the refused descriptor's close, the queue's close) with `avf_listener_backlog_per_port_is_the_consumers_admission_depth` (the per-port depth, unchanged).

*Close texts (2026-09-15, gortyn/3.4 — the real fleet at epoch 22 / grant seq
4 / 9 members: thor as `mac-dev` at `enforce = "on"`, odin as `odin-dev` at
`off`; evidence `results/M3.4.jsonl` + `results/M3.4-real-fleet.md`,
re-derived from `results/transcripts/M3.4-*` by `tools/gortyn-m34/`; verdict
PASS).* One line per numbered item — what shipped, how it differs from the
spec, which test pins it and the red that proved the test discriminates. The
3.4 items (P3-26, P3-27, P3-28, P3-34) are in the record's §Close texts; the
per-gate rulings close this list.

- **P3-1 — the framing codec.** Shipped: length-prefixed frames with the
  256 KiB ceiling, typed refusals for zero / over / truncated lengths,
  per-connection buffering (`framing.rs`), plus a redacting `Debug` on the
  decoder and no compaction shadow (3.1 review C01–C03). Differs from the
  spec: nothing. Pinned by `framing_table` + `framing_proptest` under the
  whole-crate `mutants-ssh-agent-broker` sweep (`expect = "all-caught"` — the
  generator is the discriminator here, not a hand splice), and by the
  `framing` fuzz target: 34 recorded seeds replay clean, the 600 s explore
  completed at 7,900,467 runs (`G2.framing-corpus`).
- **P3-2 — the message allow-list.** Shipped: a total function over all 256
  type bytes → allow or `FAILURE` + reason, with the `EXTENSION`
  sub-allow-list (`session-bind`, `query`). Differs from the spec: the
  SSH1-era type 9 is refused BY NAME rather than falling to the generic arm
  (3.1 review C34), and malformed bodies of a supported extension are
  distinguished from unsupported ones. Pinned by
  `allow_list_table::every_type_byte_has_exactly_its_expected_disposition`,
  which partitions all 256 bytes (3 handled / 10 forbidden by name, the rest
  generic) and is cited as `G2.forbidden-types`.
- **P3-3 — the to-be-signed parsers.** Shipped: classic,
  `publickey-hostbound-v00@openssh.com` and SSHSIG grammars, everything else
  refused; golden vectors recorded with the survey rig and committed under
  `tests/vectors/`; ECDSA host-key points validated at parse — uncompressed
  and on the curve (3.1 review C09). Differs from the spec: nothing. Pinned
  by `tbs_table` + `tbs_proptest` + `vectors.rs`, and by the `tbs` fuzz
  target (28,086,983 runs, coverage 1984).
- **P3-4 — session-bind.** Shipped: parse, host-key-signature verification
  over the session identifier, per-connection state, the forwarding taint,
  the session-id match at sign time and the both-present-must-agree rule; the
  destination is a host KEY, never a hostname. Differs from the spec:
  nothing. Pinned by `session_bind_table` + `session_bind_proptest` with the
  ordering pinned both ways, and by the fuzz invariants asserted on every
  seed and explore input — `G2.session-bind` (every resolved destination
  proved by its channel) and `G2.forwarding-taint` (the taint flips exactly
  on a `bind_forwarding` refusal, reply 28, then every reply is 5), 75,010
  `session_bind` runs.
- **P3-5 — the identities filter.** Shipped: `upstream ∩ covered`, the
  comment rewritten to the fingerprint, empty is a state, and an unlisted key
  on `SIGN_REQUEST` refused `key_not_covered`. Differs from the spec: the
  posture is re-read on a FAILED identities answer as well (3.1 codex
  review) — a stale posture could otherwise outlive a revocation. Pinned by
  `identities_table` + `identities_proptest` and by `G2.identities-filter`
  (the fake's 13 keys answered as 11, each with its fingerprint comment, in
  the fake's order).
- **P3-6 — the verdict adapter.** Shipped: `ClassOperation::SshSigning`
  through the shared phase-1 `verify_against`, the deny-reason vocabulary and
  `bound_by`; `key_covered` is read BEFORE the destination and the posture
  rides every record (3.1 review C15/C16/C18). Differs from the spec:
  nothing — deliberately no re-implementation of the lattice, whose own tests
  stay its proof. Pinned by `verdict_table` and by the vocabulary tests
  closed over their enums' union (C17/C35), so a new variant cannot be added
  without a sample.
- **P3-7 — the fake upstream and the driver surface.** Shipped: the
  in-process fake agent (fixture key, scripted answers, failure injection)
  and a connection driver over any byte stream, with no daemon types in the
  crate. Differs from the spec: nothing; an abandoned effect additionally
  POISONS the connection (3.1 review C16) rather than being silently
  dropped. Pinned by `driver_table` + `driver_proptest`.
- **P3-8 — the twin and the fuzz lane.** Shipped: the crate registered in
  `panoptest.toml` as `mutants-ssh-agent-broker`, three cargo-fuzz targets
  with their seed corpus under the crate's own `fuzz/` workspace-excluded
  member, the `fuzz-replay` and `fuzz-explore` suites carrying the dated
  nightly in their `cmd`, and the testing skill's fuzz section. Differs from
  the spec: the lane was hardened after the 3.1 review — status checked
  before the seed count, libFuzzer's own count rules honoured, both pins kept
  in one home, and the raw `session_bind` half run under two coverages
  (C23–C28). Pinned by `fuzz_seeds_table` and `G2.fuzz-lane`; the
  instrument's own discrimination is the house rule that a missing nightly
  reports `instrument_error`, never green.
- **P3-9 — the security review and G2.** Shipped: the cross-model round
  recorded in `phase-3-code-security-review.md` (40 clusters — 27 confirmed,
  11 disputed, 2 refuted; 32 addressed; 191 holds; the agent/session limits
  disclosed), the CI `fuzz` job in the same PR, one 600 s `fuzz-explore` per
  target before merge, and **G2 evaluated on the pure crate** →
  `results/M3.1.jsonl`, nine criteria, verdict MET. Differs from the spec:
  nothing. Pinned by the record's own re-derivation (`m31-evidence`, in the
  panoptest `evidence` gate) — and re-cut at the 3.2 branch head once
  `9aedf95` + `6df01a2` had changed the core, because a G2 record that names
  a superseded protocol core proves nothing.
- **P3-10 — the config key and the startup line.** Shipped:
  `ssh_agent_socket` as a launch-default key (flag ▸ env ▸ file ▸ the
  daemon's own `SSH_AUTH_SOCK`), unset ⇒ `unavailable`, and a startup line
  naming the resolved socket and its source. Differs from the spec: the LINE
  ARRIVED LATE — it landed at 3.4 S9a (`6923c01b`), not at 3.2, and it
  PROBE-CONNECTS rather than merely reporting a path. Pinned by the config
  parse table (including the unknown-field refusal), the door's
  `unavailable`-when-unset test, and `6923c01b`'s own pins. The late line
  immediately earned its place: the S9c collection read
  `source="from SSH_AUTH_SOCK"` on BOTH seats before arming — a selfhost
  service inherits the service manager's agent (record §Findings 3), which no
  earlier evidence would have surfaced.
- **P3-11 — the upstream client.** Shipped: ONE upstream connection per
  sandbox client connection, opened at the first forwarded request, held for
  that connection's life and never retried after a successful write;
  `upstream_unavailable` / `upstream_failed` refusals with their audit.
  Differs from the spec: the plan specified a per-REQUEST connect — this is
  the first of 3.2's three recorded deviations. Request order is kept on one
  stream and a partial upstream reply closes the client connection;
  `future/0109`'s parenthetical was corrected to match. Pinned by
  `upstream_framing_fault_closes_before_a_pipelined_request_or_reconnect`
  (red `20260908-185323Z-14972-000000`) and by
  `closed_upstream_write_is_terminal_for_the_client` +
  `initial_upstream_dial_failure_allows_the_first_connection_to_recover`
  (red `20260908-191314Z-21366-000000`).
- **P3-12 — the per-sandbox listener and `Mount::AgentSocket`.** Shipped:
  `agent.sock` beside `daemon.sock` and `inference.sock` in the per-sandbox
  control directory; mount tag 5 carrying the capability id, injected by
  `resolve_launch` iff the recipe declares `agent_brokering` (recipe tag 25;
  old descriptors decode false); a duplicate directive or an `SSH_AUTH_SOCK`
  env conflict refuses `bad_request`. Differs from the spec: the accept loop
  later moved onto the shared `UnixAcceptSupport` beside the control and
  inference loops — the door review's static finding, fixed by decision
  rather than deferred. Pinned by the codec round trip, the injection table,
  `agent_listener_drops_a_refused_connection_and_keeps_accepting` (odin
  splice red `2493cd99-f167-41cc-b062-84cba5b753ea`) and
  `agent_listener_recovers_descriptor_exhaustion_without_cancelling_held_clients`
  (red `20260908-194253Z-40864-000000`).
- **P3-13 — the presence grant at tag 28.** Shipped: `agent_brokering = 28`,
  a `UnitGrant` whose `Attenuable` matches itself, pre-issued only by
  `recipe_launch`, never template-seeded (the owner set stays 8). Differs
  from the spec: the check is per REQUEST, not at connection accept — the
  tag-28 bullet's "per-accept" wording contradicted its own "every REQUEST"
  clause and was corrected at S9. Explicit issuance through the existing
  `IssueCapability` door remains available to an authorized holder, and a raw
  `SandboxCreate` may supply the grant under the same presence check but
  cannot claim recipe provenance. Pinned by
  `agent_create_requires_its_capability_and_cannot_assert_recipe_provenance`
  (red `20260907-093048Z-67450-000000`), the proto tag test, and the
  unchanged owner-set count test.
- **P3-14 — the recipe content hash at birth.** Shipped:
  `SandboxSpecProto.recipe_content_hash` (tag 11) inside the persisted
  `spec_payload`, plus `sandbox.created` field 9 and `recipe.launched` field
  8; the raw create door clears a client-supplied value and only
  `recipe_launch` sets it. The metadata READ is
  `SandboxSummary.recipe_content_hash` (tag 13) on List and Get (P3-14b), a
  read-time projection of the spec BLOB. Differs from the spec: NO column and
  NO migration — the plan's "append-only migration (one column)" was not
  built and was not needed. Pinned by
  `sandbox_summary_carries_the_recipe_hash_on_get_and_list` (a raw create
  answers empty there too) and `recipe_hash_is_projected_from_the_spec_payload`;
  the pin split three ways at S7 because a single extension could not
  discriminate the projection. The operator-facing consequence surfaced at
  S9c: `recipe get` renders no content hash, so the M3.4 record binds the
  recipe on file to both launches through their `recipe.launched` rows
  instead (record §Findings 1; fixed at `b3f0c568`, five mutations).
- **P3-15 — the audit kinds.** Shipped: `agent.request` (every judged
  request — served, refused, denied — with the parsed context, the grant
  reference, `posture`, timing, `client_capability` and
  `presence_capability`) and `agent.connection_closed` (`reason` ∈
  `eof | framing | io | sandbox_closed | capability_denied`, request count,
  duration); registered kinds 58 → 60, with CLAUDE.md and invariants.md moved
  in the same commit. Differs from the spec: TWO kinds, not the four the plan
  named (identities / sign_allowed / sign_denied / refused) — the served,
  refused and denied dispositions are one row's field, not three kinds.
  Pinned by `proto_audited_markers_match_registered_kinds` and
  `docs_cite_current_audit_kind_count`; the row shapes by
  `userauth_audit_reports_observed_binding_capability`
  (red `20260907-095328Z-77614-000000`),
  `verified_bind_records_its_destination_before_any_signature_and_query_does_not`
  (red `20260907-092244Z-64884-000000`),
  `teardown_preserves_the_audit_of_an_already_judged_protocol_refusal`
  (red `20260907-094223Z-75857-000000`) and
  `cancellation_after_a_counted_spend_keeps_its_audit_without_signing`
  (red `20260907-091833Z-60936-000000`). Known and documented in the door's
  module doc: a forward cancelled by teardown between the verdict's detached
  spend and the upstream reply leaves no `agent.request` row — the
  `agent.connection_closed` row with `sandbox_closed` correlates
  (`future/0114`).
- **P3-16 — the pin-store key→uuid read.** Shipped: the read-only lookup
  that fingerprints the pinned lines and answers a `device_uuid` or nothing.
  Differs from the spec: it feeds `derived_device_uuid` (field 14) ONLY — the
  "derived seat NAME" this item was specified for is decided AGAINST, not
  deferred (plan D2, 2026-09-15): no authoritative seat-side name exists (ADR
  0030 decision 6 removed wire labels, tag 98 carries none), and a name in a
  fleet-readable hash chain is written forever. Reopening trigger: a
  phone-signed naming artifact — and even then render-at-read is preferred.
  Pinned by the lookup table and by `a6898b0d`'s decoration pin. On today's
  fleet the field is empty on every sandbox row because the pinned seats are
  loopback-only: 13/13 on mac-dev and 10/10 on odin-dev in the M3.4
  harvests, recorded as observations, never judged.
- **P3-17 — the G1 container rig.** Shipped:
  `crates/proxenos-daemon/tests/integration/ssh_e2e/g1.rs` — a REGISTERED
  `DnsAllowList` recipe declaring `{exact localhost, ports [p], [Ssh]}` plus
  `agent_brokering`; an unmodified `git clone`/`push` through the injected
  stanza, the CONNECT proxy and the brokered userauth signature; the
  undeclared-port 403 refusal (attempt row `tcp`, denial
  `destination_not_in_policy`); revocation on a HELD agent connection with
  positive controls (12/14 before, 5 + EOF after, the upstream untouched, a
  fresh connection refused with its own `capability_denied` row, the sandbox
  still active). Differs from the spec: three deviations — a REAL `ssh-agent`
  behind a rig-owned recording relay rather than a ported in-process fake,
  the held connection is the rig's host-side raw client on the sandbox's own
  `agent.sock` (no in-image client holds one across a pause), and self-detect
  replaced the env opt-in because `remote-gate` forwards no env. Pinned by
  the rig itself, discriminated on odin: the proxy re-pinned to Https red
  (`ce923cba`), the `IdentityAgent` line dropped red (`12afb957`), the
  presence check hoisted to once-per-connection red on the held connection
  while the fresh-connection step stayed green (`d85b191e`); green at
  `c58409dd`. Its first real run FOUND a defect the S7 socketpair test could
  not see — the `--egress-connect` pump's `io::copy` became a socket→pipe
  `splice(2)` holding the pipe mutex while sleeping, deadlocking
  single-threaded `ssh` at KEX until `LoginGraceTime` — fixed at `8e33735`
  with a read/write pump and a real-pipe unit test red under the old pump
  (`29387225`).
  *As-built note (2026-10-29, future/0158):* the rig's sshd now listens on the
  host's non-loopback address, and the recipe declares that address with
  `allow_private_addresses`: the egress proxy refuses a loopback answer, and
  the write doors refuse `localhost`. The steps and assertions are otherwise
  unchanged. The rig re-ran green on odin on 2026-10-29
  (`g1_container_clone_push_refusal_and_revocation`, with
  `PROXENOS_REQUIRE_SSH_TOOLS=1`); the discrimination splices above predate
  the move and were not re-run against it. The results record is not
  rewritten.
  *Dated note (2026-11-04, the #786 review's F2, `release-readiness/main-findings-786`):*
  the three discrimination splices above were re-run against the moved test. The original
  splice commits are not in the repository, so each was re-authored from its description
  here as a patch file. The author ran them first; those runs are superseded, because the
  author also chose and judged them: `20261104-061409Z-499248-000000`,
  `20261104-061508Z-526537-000000`, `20261104-061526Z-532039-000000`, control
  `20261104-061620Z-539584-000000`. A non-author verifier then re-ran them on odin against
  predictions frozen after the author's runs and before the verifier's
  (`PROXENOS_REQUIRE_SSH_TOOLS=1`; panoptest 0.6.0-dev `804cc6b`): splice S5 (the proxy's
  admitted protocol re-pinned to Https, `d19cca73450d340e`) at 8de54fb8: discriminate
  `20261104-062528Z-857517-000000` MET, 1 selected / 1 failed; splice S6 (the
  `IdentityAgent` line dropped, `5a6ac4676bf045e8`) at 8de54fb8: discriminate
  `20261104-062543Z-863271-000000` MET, 1 selected / 1 failed; splice S7 (the presence
  check once per connection, `51c92ad6ad3a103b`) at 8de54fb8: discriminate
  `20261104-062557Z-868761-000000` MET, 1 selected / 1 failed; control
  `20261104-062651Z-876257-000000` VIOLATED. Each failed on its predicted assertion: the
  in-sandbox clone, "ssh -G printed no identityagent", and the held agent connection
  outliving the revoke. The verifier's four runs held one odin fleet lock between them, so
  no other test ran beside them, and the control passed under the same conditions. The
  runs' verdict objects are not committed (`evidence.mjs verdicts`, #799), for two
  reasons: gortyn/phase-3 has no registered results record to carry them, and T13g's cited
  set is frozen at its own rev, so these ids cannot be added without rebuilding a closed
  record. This is a disclosed gap, not an exemption (rr-main-findings-9). The odin runs'
  path spelling is owed t13/47. G4 is unchanged: the 2026-10-29 note below stands. The
  text above stands as recorded.
  *Dated note (2026-11-04, release-readiness/T13k):* the verifier's four runs above now
  have a registered record, release-readiness T13k (`docs/prds/release-readiness/README.md`,
  `results/T13k.jsonl`), whose evidence carries their verdicts; the three patches and the
  frozen predictions are in the repository under
  `docs/prds/release-readiness/results/transcripts/T13k/splices/`. The operator ruled on
  2026-11-04 that these runs get a record, which reverses the disclosed-gap reading of
  rr-main-findings-9. The odin path spelling stays owed t13/47. On the runs' environment: the
  note above gives `PROXENOS_REQUIRE_SSH_TOOLS=1`, and T13k's close text gives that plus
  `PROXENOS_REQUIRE_SECCOMP_PROBE=1`. Both come from the verifier, whose report records the two
  (`docs/prds/release-readiness/results/transcripts/T13k/splices/verifier-report-odin.md`). The run records carry no environment names, because the
  variables were set in the verifier's shell rather than through the suite.
- **P3-18 — the G3 baseline.** Shipped:
  `g3_brokered_sign_latency_vs_direct_upstream` — the same raw client and
  SSHSIG request N = 30 times through `agent.sock` and through the relay to
  the real agent, p95 nearest-rank, as a PROPOSAL in `results/M3.2.jsonl` at
  posture `off`. Differs from the spec: nothing in shape; the number moved
  four times as the door review changed the runtime (delta p95 674 → 605 →
  461 → 607 → 387 µs across the re-collections), each stated in the record it
  belongs to rather than silently replaced. RATIFIED at 3.4 — the G3 ruling
  below.
  *Note (2026-12-27, ADR 0039): the test went with the Linux container tier.
  The recorded figures stand for that tier; the micro-VM has none
  (`owed/release-readiness/t7/36`).*
- **P3-19a–e — the network path (decision 9).** Shipped: the admission rule
  (`NetworkPolicy::admitting_protocol`, the proxy's one policy read; a
  refused target's label is the scheme-default macro — `:22` → `ssh`,
  `:443` → `https`, else `tcp`); the `--egress-connect` ProxyCommand mode;
  the image drop-in; the `ssh_config` stanza with its derived known_hosts;
  the `.ssh`-bind WARN. Differs from the spec: the derivation grew far past
  its sketch under four independent-review rounds — the matching budget 1M →
  64M (measured at 12–18 ns per unit, linear), BOTH OpenSSH lookup paths
  modelled per reachable port, the 1023-byte subpattern refused as OpenSSH
  refuses it, bare-spelling wildcard trust withheld beside any hashed line,
  and under that hazard a wildcard positive crossing only if
  bracket-anchored, judged over the whole policy. `protocol_not_allowed`
  stays a reserved reason with NO producer: under ADR 0037 a declared
  host+port is admitted under its declared protocol, so a miss is
  `destination_not_in_policy` and no "right host, wrong protocol" case
  exists. Pinned by the `derive_known_hosts_*` family — the reach test red
  with every pattern treated as bracket-anchored
  (`20260908-233843Z-16577-000000`), the withholding red without it
  (`20260908-230340Z-4638-000000`), the bare-name / port-inheritance /
  subpattern trio red (`20260908-223017Z-91955-000000`,
  `20260908-223044Z-92408-000000`, `20260908-223112Z-92865-000000`), the
  fleet-sized budget red at 1M (`20260908-210529Z-75837-000000`) — and by a
  real-client ORACLE (`ssh -p 2222` against `sshd -i` over the
  ProxyCommand's stdio, REVOKED on the source AND the derived store, on macOS
  and odin); the labels by `admitting_protocol_table` and the expanded
  refusal integration test (red with the original label and an Ssh/Http swap,
  `20260908-195724Z-51967-000000`).
- **P3-25 — the §10 flip-script rehearsals.** Shipped: recorded, not gated —
  thor and fulla on the macOS path, odin over the KVM. Differs from the spec:
  initially SPLIT: thor stood in for fulla on the macOS general path
  (fulla had no Screen Sharing at P0). The rehearsal found two defects:
  Linux's not-found unit returned `inactive` with rc 4 under systemd 259
  (fixed at `62e2ed56`), and macOS's asynchronous bootout needed an absence
  proof (fixed at `4b0a4c71`). **Fulla's hold was resolved on 2026-09-15**:
  the [legacy rollback transcript](results/transcripts/M3.4-f1-p325-fulla-23-revert-legacy.txt)
  shows `remote_login_was=on` restored; the
  [post-boot transcript](results/transcripts/M3.4-f1-p325-fulla-29-genB-lan-probe-after-boot.txt)
  shows stock sshd reachable on the LAN after a real reboot; and
  [gen-C verification](results/transcripts/M3.4-f1-p325-fulla-33-genC-status-verified.txt)
  records the subsequent verified state. The loopback runbook's §10 records
  the completed rehearsals; its §7 emergency-revert note applies to frigg
  only. Pinned by the flip scripts' self-tests, those rehearsal transcripts
  and the G2 gate scans.
- **P3-29a — the guest shim.** Shipped: a third relay arm in
  `proxenos-agent-entrypoint`'s daemon loop, VM transports only, gated by
  `PROXENOS_AGENT_LISTEN` through the `proxenos.env.<i>` tokens; the socket
  bound under a sibling temp name, chmod 0600, then renamed. Differs from the
  spec: not a new binary and not a CLI mode — the relay-arm option this PRD
  left to 3.3's call. There is deliberately no guest-side connection cap: the
  daemon broker's 32 driven + 32 queued connections bound admission, not the
  guest threads. Pinned by the entrypoint's relay tests over
  `AgentUpstreamDial`, the one test seam (the vsock dial has no loopback
  stand-in); the 3.3 review added the reaping of both workers on upstream EOF.
- **P3-29b + P3-30c — the plumbing frame.** Shipped: `SshClientFiles` at
  `SandboxControlFrame.body` tag 17 — `known_hosts` BEFORE `ssh_config`,
  temp+rename at 0644, stopping at the first failure so a stanza never
  installs without its trust store; sent once at handshake step 5b after
  `CredentialEnv` and before `exec_in`. Differs from the spec: the plan's
  "the 64M matching budget, not the frame, is the binding limit" was WRONG —
  measured, a one-port rsa-4096 wildcard store crosses the 16 MiB frame cap
  (37.57 MiB) before the budget clears at 52,675 lines, so the per-sandbox
  `/run/proxenos` tmpfs is sized `MAX_FRAME_BYTES + 2 pages` and the frame
  cap is the ONE limit; an over-cap derivation refuses `unavailable` (not
  `bad_request`) at create, because the spec is well-formed and the store is
  the resource that does not fit. Pinned by the frame and reservation tables;
  both VM creates reserve `/run/proxenos` against recipe `Bind` and `Tmpfs`
  destinations (`bad_request`, the `/var/run` alias folded) — a 3.3 review fix.
- **P3-30a/b — the host listeners.** Shipped: AVF's `plan_create →
  CreatePlan` seam, where the listener set `{52000} ∪ {52001 …} ∪ {52002 …} ∪
  {52007 iff the agent sink is available and the directive resolved}` is ONE
  authority installed in one loop — the first pin of this backend's port set;
  Firecracker's `bind_mux(52007)` iff the directive, with `MAX_MUX_PORT`
  computed from the true maximum and the container tier's accept loop reused
  verbatim; the create-time gate hoisted from the container backend to both
  (a sink with an upstream and a resolved presence capability, else
  `unavailable` before any VMM call). Differs from the spec: ONE uniform port
  **52007** on both VM tiers — the AVF **52003** this PRD planned was amended
  at the 3.3 plan so the guest ABI stays constants-only, leaving 52003–52006
  unallocated on AVF. Pinned by the AVF gate table and the Firecracker mux
  test. The 3.3 review then found a host admission gap OUTSIDE the broker's
  32+32 bound, in the VENDORED AVF listener: `arcbox-vz` queued callback
  connections unbounded and held their duplicated descriptors as raw
  integers, on every per-VM port since v1.0/3.5. Fixed in the vendored patch
  (the operator's call that `third_party/` fixes are this repo's own), each
  queued entry owning an `OwnedFd` and the backlog bounded per port at its
  own consumer's admission depth; pinned hermetically by
  `avf_listener_backlog_is_bounded_and_queued_descriptors_close` (red under
  an unbounded depth, a leaked refusal and a never-closing queue) and
  `avf_listener_backlog_per_port_is_the_consumers_admission_depth`.

  > **Note (2026-11-01):** `avf_listener_backlog_is_bounded_and_queued_descriptors_close` retired by the AVF port (#796, `proxenos-avf`); the claim is now pinned by `admit_table` and `admit_matches_a_bounded_queue` in `crates/proxenos-avf/src/pins.rs` (the depth, the refused descriptor's close, the queue's close) with `avf_listener_backlog_per_port_is_the_consumers_admission_depth` (the per-port depth, unchanged).

- **P3-30d/e — the sink and the refusal table.** Shipped: one `agent_sink`
  per Unix host handed to all three backends, and the registry's pre-gate
  narrowed to the Windows-only door carrying the codec's verbatim
  `WINDOWS_AGENT_SOCKET_REFUSAL`. Differs from the spec: nothing. Pinned by
  four tests — two refusals (the registry door on the Windows lane, the codec
  translator everywhere) and two admissions (the AVF gate table, the
  Firecracker mux test) — claimed with the Windows CI lane, so the refusal is
  proved on the platform that refuses.
- **P3-31 — the image rebuilds.** Shipped: the AVF and Firecracker
  Containerfiles gain `openssh-client`, the `ssh_config.d` Include (the
  stanza bytes identical on every tier), the
  `/usr/local/bin/proxenos-agent-entrypoint` symlink and `RUN ssh -V`.
  Differs from the spec: the AVF `/run/proxenos` mountpoint could NOT be
  baked into the rootdisk — Debian's initramfs moves its own tmpfs onto
  `/run` and shadows a baked directory (the baked image was built first and
  died at the prelude, exit 64, `mount "tmpfs" -> "/run/proxenos": No such
  file or directory`), so it lives in the `/sbin/proxenos-init` trampoline;
  the Firecracker rootdisk keeps its baked directory. Pinned by
  `scripts/gate.sh avf` and the G1 AVF rig; baselines in
  `docs/build/base-image.md` — 3.3's macOS guest `20fc39db…`, superseded at
  3.4 by the openssh-bearing `0dc7b26a…` the fleet legs actually ran.
- **P3-32 — G1 on both VM tiers.** Shipped: the rig tier-parameterized
  (`Tier { Container, Firecracker, Avf }`, `run_g1`; `g1_macos.rs` in the
  `avf-vms` nextest group and gate.sh's avf lane), with step 4's held
  connection an in-guest `node` holder crossing INTO the guest over the
  writable workspace share at step 4 — never baked into an image —
  rendezvousing over `ready`/`go`/`result.json`, and the four facts asserted
  once in the shared body. Differs from the spec: the holder's EOF wait
  (10 s) is deliberately SHORTER than the rig's result wait (30 s) so a
  served post-revoke signature fails on the KIND rather than on a timeout;
  the holder's 10 in-guest SSHSIG round trips (thor p50 909 / p95 1059 µs;
  odin p50 968 / p95 1113 µs) are OBSERVATIONS of the relay + vsock hop, not
  a criterion — G3 stays the container-tier measurement. Pinned by the
  once-per-connection presence-check splice, red on BOTH tiers.
- **P3-33 — the M3.3 record and the invariants.** Shipped:
  `results/M3.3.jsonl`, assembled by
  `tools/gortyn-m33/validate-m33-evidence.mjs` from the thor AVF leg
  (`621a2e3`) and the odin Firecracker leg (`f4a6d33`), with the G1 body
  shared with M3.2 through `tools/gortyn-evidence/g1-criteria.mjs`; eleven
  criteria, verdict MET; the validator's 102-mutation self-test and
  `m33-evidence` in the panoptest `evidence` gate; the invariants
  data-plane-port entry, `sandboxing.md`, ADR 0037 and both READMEs. Differs
  from the spec: the pins criterion widened from the plan's `P3-29-30.pins`
  to `P3-29-32.pins`, because the rig leans on the images and on itself.
  Pinned by the record's own re-derivation, re-collected on both hosts at the
  final code commit after the Codex round's eleven signed fixes.

*Gate rulings (2026-09-15, gortyn/3.4; brackets ratified or retained in
place, no number moved):*

- **G1 — a stock client through the door, per backend.** RECORDED at 3.2
  (container, `results/M3.2.jsonl`) and 3.3 (AVF and Firecracker,
  `results/M3.3.jsonl`), both validators re-run green at this close and their
  verdicts cited in the M3.4 row. **RATIFIED ON THE REAL FLEET** for the
  container tier (odin-dev, `native_linux`, 3 served signs) and the AVF tier
  (mac-dev, `native_macos_vm`, 3 served signs) by the two dogfood legs — an
  unmodified `git` and OpenSSH 10.0p2 inside the guest, configured with
  nothing beyond the injected `SSH_AUTH_SOCK`. **Firecracker's fleet line is
  the M3.3 rig record, stated as such**: no Firecracker dogfood leg ran
  (honest-close list).
  *Note (2026-12-27, ADR 0039): the container tier is gone, so the Linux tier
  that is left has no fleet line (`owed/release-readiness/t7/36`).*
- **G2 — the adversarial corpus over the protocol core.** RATIFIED at 3.1 on
  the pure crate (`results/M3.1.jsonl`, nine criteria, MET) and re-cut at the
  3.2 branch head. Unchanged at this close.
- **G3 — p95 added sign latency.** **RATIFIED at `< 5 ms`**, and the bracket
  is removed from the gate text above. Measured on odin under
  `fleet-lock.sh`, N = 30 per leg, nearest-rank, both postures in one run at
  `b3f0c568`: at `off` brokered p95 965 µs / direct p95 315 µs, **delta
  650 µs** (inside M3.2's 387–674 µs comparability anchor); at `on` brokered
  p95 1028 µs / direct p95 316 µs, **delta 712 µs**; so the enforcement
  verdict-cost estimate is **62 µs**. The **712 µs added-path delta** is
  about 7× below the 5000 µs bracket; the whole brokered path's 1028 µs p95
  is about 4.9× below it. RATIFIED **qualified to the
  instrument**: the container tier, the rig's recording relay in front of a
  real `ssh-agent`, N = 30, one host. The real seats' own `duration_us` stay
  OBSERVATIONS and are not comparable — mac-dev's upstream is Bitwarden,
  which may prompt (mac-dev served p50 8,380 / p95 10,274 µs; odin-dev 965 /
  1,557 µs).
- **G4 — a denied attempt to a non-granted host.** **MET on the real fleet**
  (`G4.denied_uncovered_destination`): from a brokered AVF sandbox on mac-dev
  at `enforce = "on"`, `ssh -v -T -p 2222 git@localhost` against a throwaway
  OpenSSH container with a fresh host key answered `PK_OK` then "agent
  refused operation" — exactly one REFUSED userauth SIGN at sequence 125673,
  reason `no_matching_grant`, `bound_by both`, with an ADJACENT
  `grant.denied{ssh-signing, advisory false}` at 125672 and NO upstream
  contact. The destination is the fresh host key
  (`SHA256:5v9jKIaf…`), absent from every earlier row; the served controls
  immediately before (125648) and after (125723) in the same quiet boot
  differ from it only in `destination_fingerprint`; and the decoded seq-4
  binding re-evaluated over each judged row holds on every conjunct **except
  `dest_ok`**. The audit line carries the host-key fingerprint as the
  2026-09-04 correction required; the seat-name half is decided against
  (P3-16).
  *As-built note (2026-10-29, future/0158):* G4 stands as the 2026-09
  observation and is not re-verifiable as written: a recipe declaring
  `localhost` is refused at registration, and a name that resolves to
  loopback is refused at the egress proxy (`destination_address_forbidden`)
  before any userauth. An equivalent repro would target a throwaway sshd on
  the host's LAN address with the destination's opt-in; none was run.

**For the `0.26.0` release notes.** Consolidated at the 3.4 close
(2026-09-15) from the S5 disclosure block, the 3.3 additions and the plan's
§Disclosure — one list, so nothing user-visible in this phase is disclosed
only in a milestone note. Nothing in CI reads this block; it is the
authoring source for the release body.

- The agent socket and the SSH client plumbing are live on the AVF and
  Firecracker tiers (gortyn/3.3; ONE port, 52007, on both; HCS refuses the
  directive typed): a brokered VM sandbox's `SSH_AUTH_SOCK` is
  `/run/proxenos/agent.sock`, an in-guest relay to the daemon's broker that
  adds no authority and whose absence fails closed; the guest asserts no
  identity — the per-VM listener is the attribution.
- Every AVF or Firecracker sandbox, brokered or not, carries a small
  `/run/proxenos` tmpfs holding that socket and the two SSH client files, which reach the guest by
  one control frame (`SshClientFiles`, tag 17; `known_hosts` first); the
  Firecracker guest's landlock RW set includes it. AVF and Firecracker now
  refuse recipe `Bind` and `Tmpfs` destinations overlapping this reserved
  directory (`bad_request`), including normalized `/var/run` aliases; move
  those mounts to a non-overlapping destination.
  The AVF and Firecracker images carry `openssh-client` and the same `ssh_config.d`
  Include as the base image. The VM's 0644 client files are writable by guest
  root; the container's existing control-directory bind remains read-only.

- A broken exchange on an established upstream agent connection closes the
  sandbox client after recording the refusal and sending FAILURE. The
  independent door review found that a truncated reply previously allowed
  a pipelined request to reconnect upstream; the P3-11 lifetime contract
  above is now enforced. Initial dial unavailability remains recoverable.

- `Ssh`, `Tcp` and `Http` (`allow_http`) destinations are reachable through
  the egress proxy under the recipe's declared protocol; the audit and
  `network_connections` `protocol` label is that declaration, or the
  scheme-default macro for a refused target.
- An already-registered recipe carrying an `Ssh` (or `Tcp`, or `Http` +
  `allow_http`) destination is live at its next launch; the seeded recipes
  carry none.
- A `DnsAllowList` sandbox (Linux) carries a Proxenos ssh_config stanza at
  `/run/proxenos/ssh_config` (`ProxyCommand` → the egress proxy,
  `StrictHostKeyChecking yes`, `IdentityAgent` iff brokered) and a derived
  `/run/proxenos/known_hosts`; the base image's
  `/etc/ssh/ssh_config.d/proxenos.conf` includes the stanza.
- proxd reads the operator's `~/.ssh/known_hosts` and
  `/etc/ssh/ssh_known_hosts` at sandbox create and copies only the lines
  for the declared destinations; an empty derivation makes `ssh` inside
  the sandbox fail closed — the remedy is on the host.
  Revocations retain their per-port, overlapping-wildcard, terminal-dot
  and bare-name-fallback lookup semantics (a non-default port is looked
  up as `[host]:port` and then as the bare host). Hashed revocations
  suppress wildcard provisioning, and any hashed line withholds a
  wildcard's bare-name trust on a non-default port (a hashed pin the
  daemon cannot resolve could be what blocks that fallback); declaring
  exact destinations preserves matching trust and revocations.
- Create warns on a `.ssh` bind into an agent-brokered sandbox, read-only
  included, and on every bind overlapping the daemon's state directory
  (read-only mounts also expose the control sockets that live under it).
- The per-sandbox control, inference and agent listeners ride out
  descriptor exhaustion (a spare descriptor and a backoff) instead of
  closing; a derived known_hosts that exhausts its matching budget is
  empty and WARNs (the budget clears fleet-sized stores).
- `SandboxSummary` (List/Get) gains `recipe_content_hash`.

*Added at the 3.4 close:*

- **The agent door is live on every Unix tier**: Linux containers (3.2),
  and the AVF and Firecracker micro-VMs (3.3). Windows/HCS refuses the
  directive typed — there is no Windows agent tier and none is planned in
  this phase (decision 8). A brokered sandbox's `SSH_AUTH_SOCK` is a
  filtered, audited socket onto the operator's OWN upstream agent: the
  sandbox never holds a key, every signature is judged on its own, and the
  identities answer lists only keys a grant covers, with each comment
  rewritten to the key's fingerprint.
- **Posture, stated exactly.** `[grants].enforce` defaults to `off`, and at
  `off` the signing door is an UNFILTERED signing oracle to every brokered
  sandbox: it forwards to the upstream agent without a `ssh-signing`
  verdict. That is not the same as "nothing enforces" — ssh ADMISSION is
  evaluated and enforced at every posture, `off` included. To filter
  signing, arm the seat per
  [the grant arming runbook](phase-1-grant-arming-runbook.md); configuring
  `ssh_agent_socket` on an unarmed seat is the shape to avoid.
- **The operator CLI** (`proxenos-test-client`) gains `recipe register
  --ssh`, which registers a recipe declaring `agent_brokering` and its
  `Ssh` destinations, and `recipe launch --exec`, which runs a scripted
  series of steps over ONE sandbox session and records a single transcript
  (each step `sh -c`).
- **A startup line names the upstream agent socket** and whether the
  daemon could reach it: the configured path, or the one inherited from
  the daemon's own `SSH_AUTH_SOCK`, or unset — and the daemon
  PROBE-CONNECTS, so an unreachable socket is visible at boot rather than
  at the first signature. Read it: a service manager can inject an agent
  the operator did not configure (launchd's per-user agent on macOS,
  `/run/user/<uid>/ssh-agent.socket` under systemd), and unsetting the
  config key alone therefore does NOT close the door.
- **The arming runbook** gains a scoped audit step — a soak at
  `enforce = "audit"` is REQUIRED before `on` for a seat with any
  non-local-sovereignty backend, because a mis-scoped `endpoint_host`
  binding fails SILENTLY there; an all-local, ssh-only seat arms directly,
  with a positive control at `on`. It also warns that `audit` WIDENS ssh
  admission rather than narrowing it: an uncovered member dial that `off`
  refuses is admitted advisory, and revocation teardown is suspended for
  the window. The admission stop is `serve_ssh = false` plus a restart.
- **Added sign latency is ratified at `< 5 ms`** (G3): measured on the
  container tier at both postures, the brokered path's added p95 is
  650 µs unarmed and 712 µs armed, so the enforcement verdict itself costs
  about 62 µs. Qualified to that instrument — a real `ssh-agent` behind a
  recording relay, N = 30, one host; an agent that prompts a human (a
  hardware-backed vault, for instance) is bounded by the human, not by
  this number.

Open at this cut: the Codex round, then un-draft and merge. Inherited
beyond 3.2: the hlin-1 runner fix (the infra repo, not this repo);
`future/0111` + `0114` (the counted audit flag; the audit row a cancelled
caller loses — one patch PR); `future/0112` (noncanonical admitted names —
a coordinated v1.0/phase-3 parser + matcher change); `future/0113` (a
wildcard-heavy known_hosts exhausts the matching budget); `future/0116`
(the aging warning names only the set's age). The `derived` seat NAME is
no longer inherited — it is decided against at 3.4 (plan D2); the row
carries `derived_device_uuid` and nothing else.

New deps, flagged per convention: `ssh-agent-lib` + RustCrypto `ssh-key`
(absent from the lock today; both Apache-2.0/MIT — AGPL-outbound compatible;
through cargo-deny at wiring). Verified still absent 2026-09-04; whether 3.1
owns its codec outright — the fuzz surface IS the codec — is 3.1's call.

Gates: **G1** unmodified `git clone`/`push` from inside a sandbox with zero
configuration beyond `SSH_AUTH_SOCK` — *qualified (2026-09-04):* holds when
no operator ssh config carrying `IdentityAgent` is mounted into the sandbox,
since a global `IdentityAgent` silently overrides `$SSH_AUTH_SOCK` (phase-2
decision 3's precedence note); the gate's rig mounts no `~/.ssh/config`, and
the sandbox docs say so. Per backend (container at 3.2; AVF and Firecracker
at 3.3); ratified on the fleet at 3.4. *Amended 2026-09-07 (decision 9):*
"zero configuration beyond `SSH_AUTH_SOCK`" reads operator-facing — the
operator and the harness configure nothing beyond the recipe's declarations
(`agent_brokering` + an `Ssh` destination); the platform-injected plumbing
(`SSH_AUTH_SOCK`, the ssh_config stanza, the derived known_hosts) is
disclosed in the sandbox docs and is not configuration in this gate's sense.
G1 is evaluated under `DnsAllowList` mediation at every milestone; a
Host-networking rig would be a qualified component-only line, retained as a
finding, never the gate. **G2** every forbidden message type
refused with FAILURE + audit line, validated by an adversarial corpus over
the length-prefixed framing — parsing is the attack surface; *extended
(2026-09-04):* the corpus also covers the identities filter (an unlisted key
is unrequestable), the forwarding taint (a forwarding bind, then any
request), and session-bind verification (a bind whose signature fails, or
whose session identifier does not match, is no destination). In-gate: a
proptest + table-driven twin over the framing/TBS parsers (the house
pattern); deep coverage: a cargo-fuzz corpus as out-of-gate tooling (not in
the tree today; stood up at 3.1). Fuzzing is not optional; its *placement*
is the only degree of freedom. The whole gate at 3.1. **G3** p95 added sign
latency < 5 ms local — baselined at 3.2 as a PROPOSAL, ratified at the 3.4
close, never moved silently. *Baselined 2026-09-08 (S8, PROPOSAL): brokered
p95 987 µs / direct p95 313 µs / delta 674 µs on odin, N = 30, posture off
(`results/M3.2.jsonl` G3.proposal); the bracket carried as `[target 5] ms`
until 3.4.* *RATIFIED 2026-09-15 (gortyn/3.4, `results/M3.4.jsonl`
`G3.ratification`): the bracket is `< 5 ms` and the brackets around the
number are gone. Measured on odin under `fleet-lock.sh` at BOTH postures in
one run (`b3f0c568`), N = 30 per leg, nearest-rank — off: brokered p95
965 µs / direct p95 315 µs, delta 650 µs; on: 1028 µs / 316 µs, delta
712 µs; the enforcement verdict's own cost is 62 µs. Qualified to the
instrument: the container tier, the rig's recording relay in front of a real
`ssh-agent`, one host. The real seats' own `duration_us` stay observations
(mac-dev's upstream is Bitwarden, which may prompt).* **G4** auth attempt to a
non-granted host from an OpenSSH ≥ 8.9 client is denied with a
host-key-fingerprint-bearing audit line (corrected 2026-09-04 from
"hostname-bearing"; a seat name beside it, marked derived, when the daemon's
pin store maps that key to a fleet `device_uuid`, else absent; read as the
row's `derived_device_uuid`, not a name — 3.4 as-built, 2026-09-15, plan D2)
— on the real fleet at 3.4, with the dogfood, recording which channel bound
the destination.

**Mesh agent forwarding — moved to
[gortyn/phase-4](phase-4-mesh-agent-forwarding.md) (2026-09-04).** The agent
endpoint as an iroh ALPN tenant (`proxenos/agent/1`; gates G5–G6, numbers
unchanged) and the joint demo phase 2 recorded as "Increment 2 — joint demo
with the agent phase" are phase 4's, verbatim. One statement travels with
them, implied by the binding's requester dimension but never written here:
enforcement lives at the KEY-HOLDING seat — the seat whose upstream agent
signs evaluates `ssh-signing` with `Requester::Peer(<dialer device_uuid>)`
resolved from the mutually-authenticated connection, never asserted —
mirroring phase 2's "admission authority lives on the target"; the remote
seat's own filter is defense in depth, never the authority. Phase 4 inherits
the phase-1 close's other scheduled duty (`proxenos/agent/1` designed with
the principal-attestation slot named, or `/2` pre-declared — ADR 0029
decision 2) and sequences against the live-factor-channel candidate phase,
its one open decision; nothing in this phase waits on it.

*Re-homing note (2026-09-04):* Increment 3 below stays here verbatim, gated
as written, until the live-factor-channel phase is planned; G7–G8 and its
custody row travel with it.

**Increment 3 — phone-resident keys.** The iOS app holds an
`ecdsa-sha2-nistp256` key in the Secure Enclave; proxd routes sign requests
to the phone; FaceID tap per policy. **Gated on the live-factor-channel
candidate phase** (phase-1 decision 4): today the phone's bounded egress and
file-based ceremony I/O are load-bearing invariants, and a per-signature
round trip requires the channel that phase designs — its ADR revises the
invariant deliberately or the increment does not ship. Laptop theft becomes
a non-event; the demo is FaceID-prompt-when-CI-signs, aimed at the homelab
demographic. Recovery honesty: SE keys are non-extractable, so
loss-of-device recovery is enroll-new-key + rotate `authorized_keys`, never
escrow — the ADR 0014 "phone loss is re-pair" posture, stated, not softened
(Krypton's orphaning is the cautionary tale for stranding users; ours is
mitigated because the protocol is standard and the upstream agent path
always remains). Gates: **G7** phone-tap round trip p95 < 10 s, inside
default client timeout budgets; **G8** prompt rate-limiting and batching
demonstrated under a deliberately noisy sandbox (no prompt-fatigue DoS).

## Threat model (adversary: compromised sandbox)

Key exfiltration: structurally impossible at every increment — private keys
exist only in the upstream agent (1–2) or Secure Enclave (3); proxd and
sandboxes see messages and signatures only. Unauthorized destination:
bounded by the hostbound userauth method and session-bind hostkey binding for
OpenSSH ≥ 8.9 clients — both measured on 100% of transport signatures from a
current client (evidence note above); for older clients granularity degrades to
user + service, measured at 0% bound on 8.4p1 — compensate with the binding's
`allow_unbound_destination` bit (an operator can refuse unbound requests
outright without enumerating every host), seat-side rate limiting, and
prompt-class defaults, and record client capability in audit (a two-valued
fact: both channels or neither). *Amended gortyn/1.1:* rate limiting is
**seat-side operational policy, not a grant field**. It is a local
denial-of-service control rather than a statement of authorization scope, so
it does not belong in a human-approved, phone-signed, fleet-distributed
artifact — and putting it there would be irreversible, since a limit appended
to the binding after the format freezes cannot be added in place at all: a
non-default binding append is **refused** by every v1 verifier
(`NonCanonicalBinding`, from `decode_binding`'s re-encode byte-compare), so it
would cost a `ssh-signing`-v2 label rather than a field. Signature oracle: locked decision 3. Cross-sandbox confused deputy:
locked decision 6. Prompt-fatigue DoS: G8 (with increment 3). Replay:
userauth signatures bind session-id and SSHSIG binds message hash —
server-side concern; noted, not mitigated here. Related prior record: the
prover's architecture notes record ssh-as-tunnel credential exfiltration
through *policy-allowed* egress as an accepted v1.0 trust-boundary non-goal —
this phase narrows that surface for SSH specifically, because the key never
enters the sandbox and every signature is destination-checked.

*Amended 2026-09-04:* re-forwarding from inside the sandbox (`ssh -A`
re-exporting the brokered socket to a further host) — the forwarding taint,
decision 2. Operator metadata leaking through key comments — the identities
filter, decision 2. The "100% of transport signatures" figure above is
against the survey's own OpenSSH sshd; against a git hosting front end the
hostbound channel is absent by the server's choice and session-bind carries
the destination — "both channels or neither" is a client fact, "which
channel" is a per-server fact, and audit records both. Verdict rows are
fleet-readable (threat-model review N5): a member seat holding a
`query_audit` envelope reads key and destination fingerprints — public
material, the posture phase 2 recorded for its flow rows. Prompt-fatigue
DoS: G8 travels with the re-homed increment 3.

## Audit

Verdict and refusal events land as registered append-only `AuditPayload`
kinds with requestor attribution (the standing audit discipline — the
draft's per-message JSONL schema is recast into kinds + payload fields:
sandbox, connection, message type, key fingerprint, parsed context
{kind, user, service, dest host-key fp, bound_by (hostbound | session-bind |
both | none), seat — derived when the daemon's pin store maps the host key
to a pinned `device_uuid`, marked derived, else absent — namespace,
is_forwarding / taint, client capability}, verdict, rule/grant id,
latencies, error; identities answered / withheld as counts). *Corrected
2026-09-04:* "hostname" retired per decision 3's destination note. The
derived seat name needs a read the pin store does not have today — it is
keyed by `device_uuid` (`pin_or_verify`, `pinned_keys`) over raw key lines;
a key→uuid lookup that fingerprints the pinned lines is a read-only 3.2
addition, its name the build session's. Kind names and payload shapes land
with the implementation (the marker ↔ registry lockstep + CI doc-count
lockstep). *As-built (2026-09-07, gortyn/3.2):* two kinds — `agent.request`
and `agent.connection_closed` (the 3.2 build notes); the per-message schema
above collapses into `agent.request`'s fields, with `bound_by` realized as
`hostbound | session_bind | both | none`, the client's capability as
`client_capability` (`destination_bound | destination_unbound` — observed
protocol behaviour, never a version guess), and the derived seat as a
pin-store lookup that decorates only a unique match. *3.4 (2026-09-15):*
that lookup IS the seat field — `derived_device_uuid`; no name field follows
(the S9 note's field 27, decided against). Spike and capstone
evidence JSONL stays separate under `results/` — evidence files, not the
audit stream.

## Considered alternatives (recorded to avoid re-litigation)

Proxd-native credential API: zero client capture; rejected. SSH CA issuing
short-lived certificates: moves mediation to issuance time (TTL minutes),
reduces per-sign traffic but forfeits per-operation audit and attenuation —
per-access mediation *is* the thesis; certificates remain a future
enterprise-interop pointer (some fleets require cert auth), spawn a future/
item on demand, do not fold in here. Interim desktop-approval dialog for
prompt verdicts: rejected (decision 4) — deny-only until the live factor
channel, one verdict semantics.

**Execution split — the harness sandbox calls into a devcontainer to run git
(rejected 2026-09-04; a re-litigation guard).** Whatever door invokes the
devcontainer is authority the harness holds, and it is COARSER than
per-signature destination-bound mediation; the devcontainer needs the agent
socket anyway, so nothing leaves the trust boundary — it moves one hop.
Principle 17 forbids the daemon modelling "a development operation" (no
daemon path assumes a harness). The topology already composes: a
devcontainer as an SSH *target* is the ADR 0031 `target_services` seam that
phase 2's "Forward alignment" recorded, reached over phase 2's bridge with
this phase's brokered signature. Ref-level policy (force-push, protected
branches) is byte-invisible to an SSH signature and belongs server-side.
Git-over-HTTPS with a brokered bearer token is strictly weaker — the token
enters the sandbox for its TTL. The salvageable half — project-specific
toolchain images, `devcontainer.json` as a recipe input — is `future/0103`,
not this phase's scope.

## Prior art (recorded 2026-09-04)

Qubes Split SSH / Split GPG — qrexec `allow` / `ask` / `deny` per VM: the
tri-state and the per-sandbox scoping, in production since ~2013, minus
content inspection. Plan 9 `factotum` (Cox, Grosse, Pike, Presotto, Quinlan,
2002) — the agent that holds keys so processes never do. SPIRE's Workload
API — a per-workload socket whose caller is attested by which socket it
connected on: the per-sandbox `agent.sock` is that attribution model.
BuildKit `RUN --mount=type=ssh` and VS Code devcontainer agent forwarding —
socket-into-container, passthrough, no policy: the shape without the
verdict. Debian's `ssh-agent-filter` — a filtering agent proxy for untrusted
hosts: this phase's shape minus destination binding. `ssh-add -c` confirm
mode and FIDO2 `-sk` keys (OpenSSH 8.2, a touch per signature) —
per-signature human gating, host-local, no policy lattice. HashiCorp
Boundary — a terminology collision, no rename: Boundary's "credential
brokering" returns credentials to the user and its "credential injection"
keeps them from the user; Proxenos's "brokering" is Boundary's "injection."
GitHub Copilot coding agent and OpenAI Codex cloud — agents that push today,
via platform-side scoped tokens, HTTPS + GitHub only, server-enforced
(Copilot: `copilot/*` branches only); the Thesis's qualifier.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Agent protocol messages | Identity lists, TBS blobs, signatures — key handles, never private keys | Sandbox ↔ proxd ↔ upstream agent (phase 4: across the mesh inside QUIC) | Not stored — transient, in-memory per connection | Connection lifetime |
| Verdict audit rows | Parsed context metadata (user, service, dest host-key fp, bound_by, derived seat, namespace, key fp), verdict, grant id — never TBS payloads or signatures | Local hash-chained audit log; **fleet-readable** (threat-model review N5): any member seat holding a `query_audit` capability envelope reads them via the a2a `QueryAudit` door | `audit_entries` | Indefinite (append-only chain) |
| Adversarial parser corpus | Synthetic framing inputs | Developer tooling | Repo, beside the pure crate's fuzz target | Committed; grows append-only |
| Upstream-agent socket path | A filesystem path (config) | Read at daemon start | `<state_dir>/config.toml` | Until the operator edits it |
| Recipe provenance (3.2) | SHA-256 of the canonical stored recipe encoding | `recipe_launch` → the sandbox spec payload + `sandbox.created` / `recipe.launched` → the List/Get read (decision 9) | The existing sandbox spec row + the audit log | The sandbox row's lifetime; audit indefinite |

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| User private keys (this phase; unchanged by phase 4) | The operator's upstream agent (ssh-agent / Secretive / 1Password) | As that agent holds them — proxd never loads them | The upstream agent's owner; proxd sees signatures only |
| User private key (increment 3 — travels with the re-homing) | Phone Secure Enclave | Hardware-held, non-extractable | FaceID-gated signing only; recovery = re-enroll + rotate |
| Key comments / operator metadata | The upstream agent's identities answer | Plaintext in proxd memory, per request | Never the sandbox — rewritten to fingerprints before crossing (decision 2) |
| Signatures / TBS blobs | proxd memory, per connection | Transient plaintext (public-verifiable material) | The brokering daemon during the request |
| Agent sockets | Per-sandbox control dir / vsock | 0600, sandbox-scoped | The one sandbox; no ambient agent |
| Upstream agent socket | Operator's host session | Untouched — proxd is a client of it | Operator + proxd |

**Approval surface** (added 2026-09-04): unchanged — this phase mints no new
signed format. The `ssh-signing` v1 binding, its domain label and its
ceremony rendering are phase 1's, and the seq-4 ceremony renders these
grants exactly as phase 1 renders them (structured fields, diffed against
the phone's baseline, petnames phone-side). The engine-plane grant at tag 28
is an unsigned IPC capability minted by `recipe_launch` on the seat; it
never reaches a human approver. The upstream-agent config key is an
operator-edited launch default, not an authorization. Nothing new for an
approver to see: the template's four questions keep phase 1's answers.

**Disclosure:** no runtime change at landing (docs only). At ship (3.2/3.3):
the upstream-agent config key is documented beside `[mesh]` in the daemon
config docs; the recipe-level agent-brokering declaration with the recipe
docs; the sandbox docs state the identities filter, the forwarding taint (a
sandboxed `ssh -A` will not work, by design) and the G1 `IdentityAgent`
qualifier. The 3.4 close text (this header + `results/M3.4-real-fleet.md`)
and the `0.26.0` release notes disclose the socket's presence and the
allow-list posture.

## License split

This phase lands in the AGPL core as the adoption driver (phase 4's
forwarding likewise, recorded there); org-level
policy distribution and centralized audit are `ee/` candidates (the one-way
edge rules apply; the zero-knowledge floor stays AGPL).

## Open decisions (owned)

Crate placement — RESOLVED in shape (2026-09-04): 3.1 is a pure protocol
crate (no daemon, no I/O beyond an in-process fake upstream; the proptest
twin and the cargo-fuzz target live with it — a fuzz target needs a crate
boundary) and the daemon door is a module beside the `ssh` door; the
crate's name is 3.1's under the `proxenos-*` convention (the draft's
`proxenos-agentd` spelling was daemon-shaped and is retired). Engine-plane
grant fields, the config key's name and env spelling — RESOLVED at 3.2
(`agent_brokering = 28`, presence-only, a `UnitGrant`; the `ssh_agent_socket`
launch-default key, flag ▸ env ▸ file ▸ the daemon's `SSH_AUTH_SOCK`, unset ⇒
`unavailable`). Guest shim: a
new binary vs a mode of `proxenos-agent-entrypoint` — 3.3. Latency targets —
RESOLVED at 3.4 (2026-09-15): G3 RATIFIED at `< 5 ms`, qualified to its
instrument; the VM tiers' in-guest round trips stay observations, never a
bracket (the gate rulings under §Milestones and gates). SSHSIG namespace
additions — per-grant, as demanded. The `agent` directory-service string — phase 4's
(phase 2 answered "none needed" for `ssh`).

## Checkpoint

The "increments 2 vs 3" ordering this section existed to decide is moot
(2026-09-04): 2 is phase 4, 3 is re-homed. The 3.4 close is the dated
keep/scale decision: brokered sign ops, unique keys, deny counts by reason
(uncovered key, unbound destination, forwarding taint, forbidden type),
latency distributions, and which channel bound each destination — from the
audit kinds — decide phase 4's sequencing against the live-factor-channel
phase. Security review of the parser and policy path is a 3.1 ship-gate on
the pure crate (the surface — the framing and the to-be-signed grammar — is
all in 3.1), not post-hoc; 3.2 re-reviews only what it adds (the listener,
the upstream client, the grant). This component touches live credential
flows and carries fat-tailed estimates; product-grade or not at all.

*The ruling (2026-09-15, gortyn/3.4 — recorded, never gated; inputs in
`results/M3.4.jsonl` `CHECKPOINT.inputs` and the record's §P3-34 pins and the
Checkpoint).* **KEEP, do not scale yet.** Over the two collection windows —
mac-dev sequences 124626–125728 and odin-dev 21525–21783, one session per
seat, the sample size stated because it is small — the door ran **7 brokered
sign operations** in total: mac-dev 4 (3 served, 1 denied
`no_matching_grant`), odin-dev 3 (3 served, no denials); **one unique key per
seat** (K on mac-dev through Bitwarden, K2 on odin-dev through a stock
`ssh-agent`); `bound_by both` on the single destination each reached
(GitHub, `SHA256:+DiY3wvv…`) — session-bind and hostbound agreeing, which is
the channel question this Checkpoint existed to answer; served-sign
`duration_us` p50/p95 of 8,380/10,274 µs on mac-dev (Bitwarden in the path)
and 965/1,557 µs on odin-dev. What that decides: the destination channel is
**settled** — GitHub binds by both channels, so phase 4's forwarding design
need not hedge on which one carries the destination — and nothing in the
deny/latency shape argues for widening the door before phase 4. What it does
NOT decide: any rate, budget or prompt-policy question, for which 7
operations are no sample at all. A **second harvest rides S12's pre-cut
collection** (before the fleet is moved to `0.26.0`, harvesting before any
restart); if it moves the picture, it amends this ruling in place with its
own window and sample size. Phase 4's sequencing against the
live-factor-channel phase is therefore decided on the architecture, not on
volume — and that is stated rather than implied.

## Terminal artifacts

By milestone (2026-09-04). 3.1: the pure protocol crate (codec, to-be-signed
parser, session-bind verifier + taint, allow-list, identities filter,
verdict adapter on the shared phase-1 verify path), the proptest + table
twin, the out-of-gate fuzz corpus, the security-review checklist. 3.2: the
upstream-agent config key + docs, the upstream client, the per-sandbox
`agent.sock` listener, the `Mount` directive + `resolve_launch` injection,
the tag-28 grant pre-issued by `recipe_launch`, the recipe-hash persistence,
the pin-store key→uuid read, the audit kinds, the youki mount. 3.3: the
guest shim, the AVF + Firecracker 52007 listeners (as built: one port on
both), the base-image rebuilds, the invariants data-plane-port entry,
`results/M3.3.jsonl`. Fleet-ops: the seq-4
ceremony record. 3.4: `results/M3.4.jsonl` + `M3.4-real-fleet.md`, the
dogfood transcript, the close text, `0.26.0`. The FaceID-when-CI-signs demo
script travels with increment 3; the joint demo script is phase 4's.
*Landed at gortyn/4.6 (2026-09-23):* `tools/gortyn-m46/demo.sh` and its
recording, `results/transcripts/M4.6-demo.cast`
([`results/M4.6-real-fleet.md`](results/M4.6-real-fleet.md) §The joint demo).

*As built (2026-09-15, gortyn/3.4).* Every line above shipped, with these
additions the plan did not name. **3.1:** `proxenos-ssh-agent-broker` with
the `mutants-ssh-agent-broker` integrity gate, three cargo-fuzz targets and
the `fuzz-replay`/`fuzz-explore` suites, `phase-3-code-security-review.md`,
`results/M3.1.jsonl` + `m31-evidence`. **3.2:** additionally the whole
decision-9 network path (P3-19a–e — the admission rule, the
`--egress-connect` ProxyCommand mode, the image drop-in, the stanza and the
derived known_hosts, the `.ssh`-bind WARN), the N12 state-directory warning
net, the shared `UnixAcceptSupport` accept loops, `results/M3.2.jsonl` +
`m32-evidence`, and `future/0111`–`0114`. **3.3:** additionally the vendored
`arcbox-vz` backlog fix under `third_party/`, `tools/gortyn-evidence/`
(the G1 criteria body shared with M3.2), `results/M3.3.jsonl` +
`m33-evidence`, ADR 0037. **Fleet-ops:** the seq-4 ceremony record
(`results/transcripts/M3.4-f1-*`) and the §10 flip-script fixes. **3.4:** the
operator CLI's `recipe register --ssh` and `recipe launch --exec` with 20
audit decoders, the probe-connecting P3-10 startup line, the fleet-shaped
verdict-refusal door pin, `tools/gortyn-m34/` (the chain-order joins, the
paged all-kinds harvest, the validator and its 206-mutation self-test) with
the `m34-evidence` and `m34-selftest` suites, `results/M3.4.jsonl` +
`M3.4-real-fleet.md` + 121 transcripts, the arming-runbook and
loopback-runbook amendments, and this close text.

## References

draft-miller-ssh-agent; OpenSSH `PROTOCOL.agent` (`session-bind@openssh.com`)
and `clientloop.c` `client_request_agent`; OpenSSH 8.9 release notes
(destination constraints, session-bind); OpenSSH 8.2 release notes (FIDO2
`-sk` keys); CVE-2023-38408; SSHSIG PROTOCOL.sshsig; Krypton/Akamai
postmortem coverage; Secretive; 1Password SSH agent docs; Qubes Split SSH /
Split GPG docs; Cox, Grosse, Pike, Presotto, Quinlan, "Security in Plan 9"
(2002); the SPIFFE Workload API; BuildKit `--mount=type=ssh`; the
devcontainers specification; Debian `ssh-agent-filter`; HashiCorp Boundary
credential brokering vs injection; GitHub Copilot coding agent docs; OpenAI
Codex cloud docs; ADR 0031; the [threat-model review](threat-model-review.md)
G3/G4/N5; `results/M2.4-real-fleet.md` (the validity-refresh date);
[gortyn/phase-1](phase-1-capability-grant-model.md);
[gortyn/phase-2](phase-2-ssh-stream-bridge.md);
[gortyn/phase-4](phase-4-mesh-agent-forwarding.md); ADR 0014 (re-pair
posture); conversation 2026-07-29; planning session 2026-09-04.
