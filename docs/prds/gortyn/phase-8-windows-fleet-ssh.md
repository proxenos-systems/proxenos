# PRD: gortyn/phase-8 — Windows fleet-SSH parity (the key-holding Windows seat)

> **Status: CLOSED (2026-10-23, `0.31.0`)**, [`results/M8.5.jsonl`](results/M8.5.jsonl). Below stand the plan, with
> its later amendments, and the close texts of the milestones. The status line that follows is from before the close.
>
> **Status: PLANNED (2026-10-12).** Written at the release-readiness S0
> wave from `.claude/kickoff-rr-phase8-prd.md` against `main` at
> `d3fedc74` (workspace `0.29.0`; ADR 0034 Accepted 2026-10-07). Operator
> rulings taken in session on 2026-10-12: **Q1** (the close split: the build
> milestones are gortyn/8.0–8.4 and **gortyn/8.5 is the close** — the review
> gate, the real-fleet leg L3 and the minor bump; confirmed by the
> release-readiness coordinator the same day) and **Q6** (mjolnir's grant
> records: none REQUIRED at the house re-root W3; two standing records on
> the first grant signing after 8.2/8.4 — answered as a Warrant, below;
> **Q6b**, ruled the same day: they ride W3's signing 2 if 8.0 has produced
> the key before the manifest freeze). The remaining
> questions stand on their defaults (§Open for the review) until the Fable
> design review and the operator's Codex rounds, to CLEAR. Every mechanism
> below is a HYPOTHESIS until built or measured; line anchors are to `main`
> at `d3fedc74` and drift.
>
> **Entry gate (RULED 2026-10-05, amending gortyn/phase-3 decision 8's "the
> source-only posture ends (OV signing)"):** *fleet source builds; ships in
> a tagged release only once signing exists.* The first public release
> carries this phase (release-readiness
> [REL-7](../release-readiness/README.md)).
>
> **How it got here.** Recorded 2026-09-17 at the gortyn/phase-4 planning as
> the candidate "Windows fleet-SSH parity" ([README](README.md) §Candidate
> later phases): Windows is behind on all three SSH phases, and the gaps are
> feature work, not validation. gortyn/4.5 proved on mjolnir that the
> supported Windows behaviour was unchanged (`results/M4.5.jsonl`). The
> release-readiness PRD (2026-10-06) made it track T6 and ruled the close
> split: the work after the first public release — the HCS sandbox door, the
> `.mesh` lift, the Windows factors — is a named successor phase, numbered
> when it is planned.
>
> **Read with:** the gortyn/phase-3 PRD decision 8 and the gortyn/phase-4 PRD
> decision 13 (where the Windows refusals were decided); the gortyn/phase-6
> PRD §Additivity (its last paragraph: Windows has no agent door, HCS refuses
> the directive); ADR 0034 decisions 2, 3, 6, 8, 9, 10 (only the successor's
> Windows factors touch them); `docs/future/` 0154, 0082 (folded here), 0090
> (the successor), 0032 (the native-Windows spectrum, untouched);
> `.claude/rules/mesh.md` §The `proxenos/agent/1` tenant and §The HOST agent
> door; the gortyn/phase-2 [loopback-sshd runbook](phase-2-loopback-sshd-runbook.md)
> (8.4's base).

## Thesis

Windows is the one fleet platform that cannot hold or serve an SSH key for
the mesh. A Windows seat neither dials nor serves `proxenos/agent/1`
(gortyn/phase-4 decision 13: `mod agent` and `mod mesh_agent` are
`cfg(unix)`, `crates/proxenos-daemon/src/main.rs:26-27`, `:39-40`, and the
config keys refuse at startup, `config.rs:388-394`, `:438-443`); its local
agent door is Unix-only (gortyn/phase-3 decision 8: no named-pipe client for
`\\.\pipe\openssh-ssh-agent`, `agent.rs:827` dials a `UnixStream`); `proxenos-ssh
enable --identity-agent` refuses there (`crates/proxenos-ssh/src/enable.rs:315-324`);
its sshd still answers on the LAN (the gortyn/phase-2 Windows-TARGET
carve-out; read on mjolnir 2026-10-12: `0.0.0.0:22` and `[::]:22`, no
`ListenAddress` line, the inbound rule enabled on the Private profile); and
the exposure scanner classifies it `n/a-windows`
(`tools/fleet/scan-ssh-exposure.sh:285`).

**The thesis: a Windows seat holding keys in the OpenSSH agent service
serves `proxenos/agent/1` like any other seat, dials `<uuid>.mesh` through a
host named-pipe door, and is loopback-only behind the mesh — gortyn/8.0–8.4,
with no new wire tag, audit kind, grant format, config key or IPC error
code, and no new `unsafe` outside `proxenos-ipc` (one block: the upstream
pipe's server check, review Q-1, ruled 2026-10-12).**
*(2026-10-16: plus the review's W44 and W3 calls, decision 14's amendment.)* The verdict path, the tenant's wire, the grant classes and the
door driver are already platform-neutral; what this phase changes is the
TRANSPORT the Windows seat lacks (a named pipe in place of a Unix socket, at
two places) and the Windows half of the operator's carve-out. Parity here
means the key-holding seat and the dialing seat; it does NOT mean the HCS
sandbox tier gets an agent door, that a Windows sandbox may name a `.mesh`
destination, or that a Windows seat can approve at runtime. Those are the
successor phase (§Deferred), after the first public release, each with its
own security review.

## Why this phase now (decided 2026-10-05 / 2026-10-06)

- **REL-7.** The first public release carries gortyn/phase-7 and this phase
  through its close. A release whose Windows seat cannot hold a key ships
  the asymmetry as a documented limitation on the platform most new users
  arrive from.
- **The Windows seats are the fleet's last `:22` listeners** (CLAUDE.md
  Status: "the Windows seats still answer on :22"); the exposure gate
  (`--expect-loopback`) cannot pass with an `n/a` class, and gortyn/phase-2's
  G2 was ratified "with the Windows seats carved out".
- **The entry gate moved.** Decision 8 tied the named-pipe client to OV
  signing because the Windows seat had no release channel; signing is now
  its own release-engineering track, so the gate is "fleet source builds".
- **The pieces exist.** The HCS crate already has `service_guid_for_port`
  and `HvSocketListener` (the successor's door); `proxenos-ipc` already binds
  SDDL-scoped pipes and reads the client SID (R39: `Listener::bind_pipe_scoped`,
  `peer::read_named_pipe_client`); tokio's `net` feature is on
  (`Cargo.toml:89`), so `tokio::net::windows::named_pipe` costs no dependency.
- **mjolnir is a live `0.29.0` seat** (since 2026-10-08; read 2026-10-12:
  proxd in session 1 under the Interactive `proxenos-seat` task), and saga
  carries the `windows` CI lane. The instrument and the live seat both exist.

## Warrant

A phase answers one line per goal its thesis names; every item that
implements a goal shares its line. Mechanism serving none of the goals is
answered in full.

- **A Windows key-holding seat serves `proxenos/agent/1` (8.1–8.2).** Not a
  fix — a goal the phase thesis ships; consumers: every released user with
  a Windows seat, and the house fleet's one Windows member (counts while
  every install is the operator's). Commitment: none permanent — a module
  split, an enum arm, a `cfg` flip, a value shape under an existing key; no
  kind, tag, field, key or migration. Cheapest alternative: keep refusing
  (today's state) — loses, because the first release would then ship the
  Windows seat as the one member that cannot hold a key.
- **A Windows seat dials `<uuid>.mesh` through its own host agent door
  (8.3).** Not a fix; the same consumers. The door's NAME is a derivation
  from the daemon's pipe name (one rule, like `agent_door_socket_path`),
  not a key. Cheapest alternative: OpenSSH's own `ForwardAgent yes` across
  the bridge — loses on the gortyn/phase-4 threat model (the incumbent's
  classic failure: every key, every host, no verdict).
- **The Windows seat is loopback-only behind the mesh (8.4).** Not a fix;
  consumers: the house fleet and any released Windows user following the
  runbook. Commitment: Windows DEFAULTS for two existing keys
  (`ssh_host_keys_dir`, the known_hosts sources) and a runbook section; the
  scanner's Windows class is tool output, not wire. Cheapest alternative:
  leave the carve-out — loses because the gate cannot pass and the Windows
  seats stay the last LAN listeners. *(Withdrawn for the house fleet
  2026-10-15: decision 9 as re-amended.)*
- **Mjolnir's grant records (Q6, RULED 2026-10-12).** Not a fix; **at the
  house re-root (W3 ≈ 2026-11-02) no one outside the dev seats needs
  them**: phase-8 is at 8.0/8.1 then, no build can honor a record for
  mjolnir before 8.2 (serving) and 8.4 (the target), and the key the
  `ssh-signing` record binds exists only after 8.0 (read 2026-10-12: the
  OpenSSH agent service is Stopped/Disabled, no key). Commitment: ceremony
  cost only (records are revoked by omission; ids are never reused).
  Cheapest alternative, **chosen**: W3 never WAITS for mjolnir; the
  standing records ride W3's signing 2 only if 8.0 has produced the key
  before the manifest freeze (Q6b, ruled 2026-10-12), else they get a
  DEDICATED small grant signing (one file ceremony on the phone, the
  gortyn/6.5 `compose-29.sh` shape) scheduled by the coordinator within ONE
  WEEK of 8.2 and 8.4 landing on the integration branch — never the
  pre-2026-12-20 standing renewal, which
  would push the close and so the first release (REL-7) into mid-December
  (operator, 2026-10-12: "we need this sorted out within a week or two").
  The W3 re-root runbook's §7 step 2 therefore reads "none required at W3"
  (the fold-in when the key exists, Q6b; that
  runbook is release-readiness R4's, not on `main` at `d3fedc74` — the
  phase-1 transition runbook's §7 is a different step; review Q-3).
- **Mechanism serving no goal: `future/0154`'s sleep-excluding clock.** If
  8.0 measures `Instant` counting sleep on Windows, the fix is FFI
  (`QueryUnbiasedInterruptTime`), i.e. a safe wrapper in an allowed-`unsafe`
  crate or a new dependency; it costs only log attribution on a Windows seat
  that sleeps. Default by the Warrant rule: the measurement is recorded and
  the fix DEFERRED (0154 stays open with the measured fact); building it is
  put to the operator as a question in 8.0's close text, beside this default
  (§Open, Q9).

## Locked decisions (the defaults, to be LOCKED at the review's CLEAR)

Each was discussed with the operator in prose where it was ruled; the rest
stand as recommended defaults with their reversibility stated. The
kickoff's question number is in brackets.

1. **The entry gate amendment [RULED 2026-10-05].** "Fleet source builds;
   ships in a tagged release only once signing exists." Why: decision 8's
   gate bound a security capability to a packaging event; signing is a
   release-engineering track now. Reversible: prose.
2. **The first release carries 8.0–8.4; gortyn/8.5 is the close; the
   successor is a named, unnumbered phase [Q1, RULED 2026-10-12].**
   A phase moves `main` once and bumps the minor once, at 8.5. Every closed
   gortyn phase ended in a numbered close milestone with its own kickoff and
   evidence record (4.6, 5.4, 6.5); 8.5 is free because the planning
   design's "8.5–8.7" are now the successor phase. The two-merge alternative
   (merge `gortyn/phase-8` to `main` twice) is rejected. The umbrella's
   REL-7 and §T6 are amended in this PRD's docs PR. Reversible until the
   first build kickoff is written.
3. **`agent` splits; it does not fork.** The upstream client, the verdict
   code and the forwarding door's driver compile on every lane; only the
   Unix socket LISTENERS (the per-sandbox door, the host door's Unix bind)
   stay `cfg(unix)`. Why: one verdict path is the gortyn/phase-3/4 invariant,
   and the Windows lane stops being blind to shared code. Reversible: a
   module move.
4. **`Upstream { Unix(UnixStream), Pipe(NamedPipeClient) }`** at BOTH
   upstream dials — the local door's `round_trip` (`agent.rs:819-841`) and
   the key-holding seat's own `round_trip` (`mesh_agent.rs:789-823`, the
   one 8.2 serves through; it takes its upstream slot BEFORE the dial and
   keeps that order) — and in `probe_upstream`, dialled from the SAME path
   value. On Windows the `tokio::net::windows::named_pipe::ClientOptions::open`
   call that fails `ERROR_PIPE_BUSY` is retried, with a short sleep, only
   until `UPSTREAM_PROBE_DEADLINE` (2 s) elapses — after that the probe
   reports unreachable exactly as a Unix `connect` timeout does, and a
   per-request dial that stays busy answers `upstream_unavailable` like a
   refused `connect`. Why: the OpenSSH-for-Windows agent serves pipe
   instances one client at a time and a busy pipe is transient; a missing
   pipe is not. Measured in 8.1's rig (a tokio pipe server with one
   instance). **The dial's impersonation level is a MEASUREMENT, not a
   default:** tokio's `ClientOptions` opens with `SECURITY_IDENTIFICATION |
   SECURITY_SQOS_PRESENT` (`peer.rs:266-270` pins why the daemon's own
   clients get no more), but the inbox agent impersonates its client to
   resolve that client's keys and to DPAPI-unprotect them, which an
   identification-level token may not permit; 8.0 G2 and 8.1's live probe
   record the lowest `security_qos_flags` level at which `ssh-add -l`
   through proxd's open lists the key. If that level is
   `SECURITY_IMPERSONATION`, proxd hands its token to whoever holds the pipe
   name — hence the server check. **RULED 2026-10-12 (review Q-1: "yes,
   measure then build"):** 8.1 measures the level AND, regardless of the
   result, verifies the pipe's SERVER before the first frame — the server
   process's token user (or the pipe object's owner; measured which NPFS
   answers) must be `LocalSystem` or this daemon's own SID, else the dial
   answers `upstream_unavailable` and the daemon WARNs once naming the
   owner it found (P8-7a). The check is one `// SAFETY:` block in
   `proxenos-ipc`. No new dependency (tokio `net`, `Cargo.toml:89`).
   Reversible. **MEASURED (gortyn/8.1, M8.1, 2026-10-13, mjolnir):** the
   agent did not need impersonation from the seat's own shape. From an
   Interactive task in session 1 it LISTED and SIGNED with the phase-8 key at
   `SECURITY_ANONYMOUS`, `SECURITY_IDENTIFICATION` and
   `SECURITY_IMPERSONATION` alike. From a NETWORK logon (an SSH session) it
   listed but refused to sign at all three levels, impersonation included
   (8.0's `ssh-keygen -Y sign` did sign from such a session; what differs is
   not the level, and is not known). Ruled by the operator the same day:
   proxd opens the pipe at `SECURITY_ANONYMOUS`
   (`proxenos_ipc::UPSTREAM_PIPE_QOS`), the least that serves the seat. A
   network-logon (SSH-launched) proxd is not a supported Windows seat.
5. **The upstream is named by the SAME key [Q10].** `ssh_agent_socket`
   takes `\\.\pipe\openssh-ssh-agent` on Windows; `SSH_AUTH_SOCK` stays the
   env fallback as on Unix, but is normally UNSET there (HYPOTHESIS, G2
   reads it: OpenSSH-for-Windows's `ssh.exe` falls back to the pipe
   internally and sets no variable), so the operator's line is the
   expected path; absent both, the existing startup refusal text names the
   pipe as the remedy. No built-in Windows default: a seat becomes
   key-holding only by an operator's line. Why: `<state_dir>/config.toml`
   is the ONE sanctioned daemon-behaviour addition, and a second spelling
   would be a second key. Reversible: a value's shape.

   **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of
   its own, `join.toml`, which stands under `config.toml` and turns the mesh on
   as a `[mesh]` table does.
6. **`mesh_agent` → `cfg(feature = "mesh")`; the Windows arm of
   `refuse_serve_agent_if_unsatisfiable` is dropped as a TABLE FLIP.** The
   function stays pure with `on_windows` passed in (`config.rs:376-379`), so
   both arms keep running on every lane and the pin
   `serve_agent_refuses_startup_without_an_upstream_and_on_windows`
   (`config.rs:1473`) is retargeted by name to "refuses without an upstream
   on both platforms", never deleted silently. The serve site's
   `#[cfg(not(unix))] let _ = serve_agent;` (`main.rs:1870-1871`) goes.
   gortyn/phase-4's decision 13 and its config table rows get dated
   amendment notes at the close.
7. **The host pipe door is the daemon pipe's `-agent` twin [Q8].** ONE
   derivation, `agent_door_socket_path`'s rule applied to the daemon's pipe
   name; bound by `Listener::bind_pipe_scoped` with the daemon user's SID +
   `LocalSystem` (the R39 SDDL, `D:P(A;;FA;;;SY)(A;;FA;;;<own-sid>)`),
   attributed by `peer::read_named_pipe_client`; accepted through the
   existing `Listener`, so no new `unsafe` for the door (decision 4's
   server check is the phase's one block).
   *(2026-10-16: plus the review's W44 and W3 calls, decision 14's amendment.)*
   The first instance is
   created `FILE_FLAG_FIRST_PIPE_INSTANCE` already (`listener.rs:114-120`),
   so a squatted name fails the bind; a failed twin bind REFUSES STARTUP
   like the Unix door's `AddrInUse` (`host_door.rs:474-480`), never a seat
   serving without its door. The daemon pipe's name is not SID-namespaced
   (`listener.rs:808-823`, a recorded coexistence residual), so the twin
   inherits it: a second user's daemon on one box refuses at that bind. The
   N12 owner-authority list (`runtime_dir_listeners`) gains the twin for the
   real-daemon enumeration test's Windows arm (`host_door_e2e.rs:121-129`,
   enumerating `\\.\pipe\`); the N12 create-time hook itself has nothing to
   warn on Windows — no sandbox bind can name a pipe. AUTHORITY IS
   UNCHANGED: the owner's live User-bound pair (tag 28 +
   `AgentForward{[seat]}`) is checked per request with no calling session;
   nothing mints; rows name the owner with an empty `sandbox_id`. Why: the
   Unix door's reach never exceeds the IPC listener's by construction (its
   runtime-dir rule); the pipe twin inherits the host pipe's DACL for the
   same reason. Reversible.
8. **`enable --identity-agent` on Windows writes the pipe path [Q3];
   the form is MEASURED.** The existence check that replaces the Unix
   `lstat` must not connect (a connect would raise a request on the owner's
   behalf). The default candidate is safe Rust: `std::fs::read_dir(r"\\.\pipe\")`
   enumerates the pipe namespace (`FindFirstFileW` on `\\.\pipe\*`) and
   opens no instance; the FFI candidates — `WaitNamedPipeW` with
   `NMPWAIT_NOWAIT` (`1`; a timeout of `0` is `NMPWAIT_USE_DEFAULT_WAIT`,
   the server's default, not "no wait") or a `CreateFileW` with no access
   rights (which NPFS may still complete as a connect) — each need a safe
   wrapper in `proxenos-ipc`, the one allowed-`unsafe` crate on this path,
   and are taken only if the enumeration proves blind; 8.3 measures. **The
   standard degrades on Windows and the PRD says so:** without a handle the
   check cannot read the pipe's OWNER, so it establishes "a pipe of that
   name exists", not "the daemon's pipe exists" — the Unix owner-and-mode
   half has no non-connecting twin (review Q-2; the compensators are
   decision 7's first-instance bind and startup refusal). The exact
   `IdentityAgent` quoting OpenSSH-for-Windows 9.5p2 accepts for a
   `\\.\pipe\` value is measured on mjolnir and pinned by the existing
   quoting-form tests; the `identity_agent_flip` Windows arm (`enable.rs:509`)
   and `refuse_identity_agent_on_windows` go. If no form is accepted,
   `enable` writes no line on Windows and prints the line for the operator
   to add by hand — an honest refusal, never a silent one.
9. **8.4 is the Windows TARGET.** `serve_ssh = true` on mjolnir (the bridge
   tenant is `cfg(feature = "mesh")`, not Unix-gated — `main.rs:67-68`,
   `ssh.rs` has no `cfg(unix)` — so gortyn/phase-2's carve-out was
   operational, not code), sshd `ListenAddress 127.0.0.1` and `::1`, the
   `OpenSSH SSH Server (sshd)` firewall rule disabled, a dead-man twin on
   the Task Scheduler [Q12], rollback from the console mjolnir has. The
   runbook's five rules hold verbatim; the GATE stays off-box
   (`scan-ssh-exposure.sh --expect-loopback` from another machine).
   **Amended 2026-10-15 (the operator, in the gortyn/8.4 session):** the
   `OpenSSH SSH Server (sshd)` rule stays ENABLED; sshd's loopback bind is
   the exposure control. Measured the same day from thor: mjolnir drops a
   SYN to any port with no listener, allowed or not, so the off-box gate
   (rule 4) can prove `:22` closed only with Windows Firewall's stealth mode
   off for the Private profile — off permanently. VERIFY at the attended
   flip, before relying on it: a SYN to mjolnir's LAN address on :22 draws
   a refusal once the bind is loopback-only.
   **Re-amended 2026-10-15 (operator ruling, after P8-27's practice run):
   mjolnir is NOT flipped.** Its sshd keeps LAN `:22`, key-only, beside the
   mesh path, and the gate lists it `expect=open`, as it lists saga; the
   Linux seats keep the loopback posture. Measured from thor the same day (3 s
   timeouts throughout): mjolnir's firewall never refused a SYN on its LAN
   address — not with stealth mode off in the policy store, not with it off
   in the local store as well, not on a port with a port-only allow rule and
   no listener, and not on `:22` while a throwaway generation held sshd on
   loopback (the built-in rule is scoped to `sshd.exe`). The off-box leg
   therefore cannot read `closed` on mjolnir (another Windows seat is
   unmeasured), so the stealth-off step is withdrawn and both values were removed. The reason for keeping both
   paths: on Windows a seat whose proxd is down is reachable only at its
   console. No address-scoped firewall rule. Strictly mesh-only remains
   available to an operator who accepts that (runbook §4b).
10. **The carve-out is proven through the mesh FIRST; `win-pwsh` is a
    config line, not mechanism [Q2].** Before the sshd edit, `ssh <mjolnir
    uuid>.mesh` from mac-dev works (needs decision 9's `serve_ssh` and the
    `ssh-admission` record of decision 11); thor's `mjolnir` alias (today
    plain `mjolnir:22`, no `ProxyCommand`) then gains
    `ProxyCommand proxenos-ssh dial <uuid>.mesh` so `tools/fleet/win-pwsh`
    keeps working. Nothing in proxd changes for it. A LAN firewall exception
    for thor is rejected: it is the listener the gate exists to remove.
    *(2026-10-15, decision 9 as re-amended: with no flip, thor's `mjolnir`
    alias stays plain LAN `:22`, so `win-pwsh` keeps working while mjolnir's
    proxd is down; the mesh path is a separate alias, `mjolnir-mesh`
    (`HostName <uuid>.mesh`, the `*.mesh` include's `ProxyCommand`), the
    `<name>-mesh` naming the retired frigg/fulla aliases used.)*
11. **Mjolnir's records are STANDING, never an allowance; none are
    REQUIRED at W3 [Q6, RULED 2026-10-12 as a Warrant] — they ride W3's
    signing 2 if 8.0 has the key by the manifest freeze, else the dedicated
    signing after 8.2/8.4 [Q6b, RULED the same day].** The records: (a) `ssh-signing`, seat =
    mjolnir, key = the phase-8 key's fingerprint, peer requester = mac-dev
    (odin-dev if the operator wants a second dialer), user `git`, GitHub's
    three host keys, kind `userauth`, no budget, a window ending with the
    standing set's (2026-12-20, so the December renewal re-issues it with
    everything else); (b)
    `ssh-admission`, target = mjolnir, dialer = mac-dev's seat, user
    `dustin`; (c) for the 8.3 dial leg, mjolnir's uuid added as a requester
    on a mac-dev `ssh-signing` record (the `ssh-signing-mac-dev-odin-dev-1`
    shape; a reissue or a new record). Why not an allowance: through 8.4
    mjolnir has no factor and the tenant never prompts, so a `human_in_loop`
    record there answers `prompt_unavailable` to every peer — dead until the
    successor — and the phone's human-in-loop copy ("today: Touch ID at this
    seat") would misdescribe the seat. Standing records render the existing
    ADDED card: no copy edit on any build. The W3 re-root runbook's §7
    step 2 (R4's document) reads "none required at W3"; W3 never waits on
    this phase. **The carrier is a
    dedicated signing within one week of 8.2 + 8.4** (the Warrant above);
    8.5 is scheduled against that signing, not against the December
    renewal. **Q6b, RULED 2026-10-12:** if 8.0 has produced the key before
    W3's manifest freeze, the three records ride signing 2 instead — the
    "none at W3" ruling says W3 does not WAIT for them, not that W3 may not
    carry them; the key's fingerprint goes to the coordinator the day it
    exists (§Open).
12. **The ship gate is a code-complete Fable security review of 8.1–8.4
    before 8.5 serves a real key to a peer** (gortyn/phase-6's 6.4b/6.4c
    precedent): a new platform serving signatures and a new named-pipe trust
    boundary. The operator may add a Codex round. Findings are dispositioned
    in `phase-8-code-security-review.md` before L3.
13. **The successor phase** — the HCS agent door (HvSocket on the guest's
    52007 via `service_guid_for_port`, host side through
    `Connection::from_owned_hvsocket`; fold `future/0090`), lifting the
    `.mesh` refusal (`registry_impl.rs:201-226`), and the Windows factors
    (YubiKey through the Smart Card KSP on gortyn/phase-7's
    `proxenos-factor` over `winscard`; Windows Hello only if the H0 spike
    finds P-256 r‖s over caller bytes [Q7]) — is after the first public
    release, each item with its own security review, and its vocabulary
    appends wait for H0 and gortyn/phase-7's set. Named in §Deferred;
    numbered when planned.
14. **Kinds stay 60; no new IPC tag, grant format, reason, error code or
    config key through 8.5; `unsafe` only the one block of decision 4's
    server check, in `proxenos-ipc`.** `future/0154`'s possible fix is answered in
    the Warrant (deferred by default, Q9); `future/0082` is a test clause,
    not mechanism. *(Amended 2026-10-16, the phase-8 security review.)*
    Beyond decision 4's server check, the review's fixes add Win32 calls in
    `proxenos-ipc` only: the state-dir custody read, create and adopt in
    `file_acl.rs` (W44), and the network-logon token check in
    `token_groups.rs` (W3). Each block carries a `// SAFETY:` comment.

## The normative surface

What changes, and what is pinned unchanged.

**Changes (all behind existing keys or operator actions):**

| Surface | Today | After this phase |
|---|---|---|
| `[mesh] serve_agent = true` on Windows | startup refusal ("the agent door and the upstream agent client are Unix-only") | accepted; requires a resolvable `ssh_agent_socket` exactly as on Unix |
| `ssh_agent_socket` / `--ssh-agent-socket` / `PROXENOS_SSH_AGENT_SOCKET` / `SSH_AUTH_SOCK` | a Unix socket path | also a Windows named-pipe path (`\\.\pipe\…`); dialled by `Upstream::Pipe` |
| `ssh_agent_forward_seat` on Windows | startup refusal | accepted; the host door is the daemon pipe's `-agent` twin, SDDL-scoped |
| `proxenos-ssh enable --identity-agent` on Windows | refused | writes `IdentityAgent` with the pipe path (measured form); refuses unless the pipe exists |
| `[mesh].ssh_host_keys_dir` absent | `/etc/ssh` | `/etc/ssh` on Unix; `C:\ProgramData\ssh` on Windows |
| known_hosts sources (the pin store's inputs) | `~/.ssh/known_hosts`, `/etc/ssh/ssh_known_hosts` (`cfg(unix)`) | plus `%USERPROFILE%\.ssh\known_hosts`, `C:\ProgramData\ssh\ssh_known_hosts` on Windows |
| `scan-ssh-exposure.sh` Windows seats | `SEAT_CLASS="n/a-windows"`, no on-node leg | an on-node leg over `win-pwsh` (as built: `Get-NetTCPConnection -State Listen`, every listener, filtered to the port in the script, since `-LocalPort` throws on an empty match), classified like Linux; inconclusive ⇒ fail closed; a seat marked `expect=open` (Windows seats only) is exempt from the exposure checks, never from an inconclusive leg (amended by the gortyn/phase-8 code security review, W36, operator-approved 2026-10-16) |
| `phase-2-loopback-sshd-runbook.md` | Windows seats "not covered" (§9) | a Windows section: preconditions, the bridge proof, the flip, the dead-man twin, the gate, rollback |

**Pinned unchanged (tests name each):** the `proxenos/agent/1` wire and its
ALPN; the two `agent.*` kinds and their reason sets; the 60 registered audit
kinds; the `ssh-signing` / `ssh-admission` record formats; tag 28's axes;
the per-sandbox door's Unix listener; the HCS tier's typed refusals
(`agent_socket_refused_by_platform`, `WINDOWS_AGENT_SOCKET_REFUSAL`, the
`.mesh` refusal) — those are the successor's; the IPC error codes (8); the
host pipe's SDDL and `PeerInfo.sid` semantics (R39).

## Additivity: the paper walk (the successor against this phase's seams)

The hard constraint: the successor phase lands WITHOUT changing anything
8.0–8.5 ship.

| Seam | This phase | The HCS sandbox door (successor) | The `.mesh` lift (successor) | Windows factors (successor) |
|---|---|---|---|---|
| Upstream client | `Upstream::Pipe` to the OpenSSH agent | the same client (the per-VM door consumes it) | unchanged | unchanged |
| Door driver | the host pipe door feeds the existing driver | a per-VM `HvSocketListener` on `service_guid_for_port(52007)` feeds the SAME driver via `Connection::from_owned_hvsocket`; the typed refusal becomes a four-way admit table | unchanged | the door gains an ask path — gortyn/phase-6's `SelfSeat` entry, already compiled on Windows (`mod approval` is unconditional) |
| Attribution | the listener's (the owner's pair) | the per-VM listener's (the sandbox), as on AVF | unchanged | unchanged |
| Config | no new key | no new key (`serve_agent` + the mount directive already exist) | no new key (`SshDial` already exists) | `[approval]` keys already exist; a Windows runner resolves beside proxd |
| Audit / reasons | none new | none new | none new | none new (the four local-only reasons exist); factor VALUES append (`yubikey_piv` on Windows, `windows_hello` only on H0 GO) |
| Phone | the existing ADDED card | — | — | the `GrantDiff.swift` tripwire forces the copy for a new factor kind |
| `unsafe` | one block in `proxenos-ipc` (decision 4's server check, P8-7a); *2026-10-16: the security review's fixes add more, all in `proxenos-ipc` (decision 14's amendment)* | none expected (HvSocket bind exists in `proxenos-hcs`) | none | ACL reads → `proxenos-ipc` |
| Session | the seat runs in the interactive session (8.0 G2) | helper-mediated if a per-user bind fails [Q4] | — | the prompt in the interactive session, never session 0 |

Nothing in the walk needs a changed wire, key, record or verdict path. The one
place the successor needs a NEW decision is the four-way admit table for the
HCS tier (gortyn/phase-3 P3-30e's precedent), which this phase leaves exactly
where phase-3 left it.

A Linux seat, walked: nothing changes. A macOS seat: nothing changes. saga
(the `windows` lane, a session-0 S4U test-mesh seat): compiles and tests
every arm; serves nothing (no key, no `serve_agent`); the agent pipe is
machine-wide, but an S4U session-0 seat may lack the DPAPI context the
agent needs to serve that user's keys (not measured for S4U. 8.0's G2 saw an
Interactive task and a network logon both served at OpenSSH's default level
(`ssh-keygen`). At the level proxd ships, `SECURITY_ANONYMOUS`, 8.1 measured
the Interactive task listing and signing, and a network logon listing but NOT
signing — at any level.), which the runbook states as a limitation. A
pre-login Windows seat — a task run whether the user is logged on or not, S4U,
or a service (the ARSO / boot-time-seat follow-up) — must RE-MEASURE the agent
dial's QoS for that logon type before relying on it; raising the level is a
one-constant change.

## Milestones and gates

**Branch model** (the gortyn/phase-6 model, run as parallel waves;
`docs/parallel-batch-protocol.md`):
- One integration branch, **`gortyn/phase-8`**, created by the
  release-readiness coordinator from fetched `origin/main`, remote-ref
  first; its PR to `main` opened as a DRAFT immediately after the first
  sub-PR produces a diff, so every push runs every lane — the `windows` lane
  on saga is the verdict for `cfg(unix)` leaks; a green macOS or Linux gate
  proves nothing here.
- Concurrent sessions each work in their own worktree and branch and land
  by READY sub-PR into the integration branch as MERGE commits — never
  squash or rebase (records pin heads); no stacked PRs. The bar on a
  sub-PR: `scripts/gate.sh fast` + `scripts/gate.sh win` (the pre-push hook
  runs it), and the real Linux gate on a devbox when the testing skill
  requires it.
- The integration branch takes `main` by merge; the gortyn/phase-7 helper
  resolution (`main.rs:224-236`) and T9's daemon hygiene meet 8.1/8.2's
  module gates in `main.rs` — small textual merges; the hygiene lands last.
- `main` moves ONCE, at 8.5 (the next minor).
- Labels `gortyn/8.x`; evidence in `results/M8.x.jsonl`, each record
  collected ONLY on a head every lane has already accepted (push → green →
  collect → commit the record → push; the template's second rule) — the
  mjolnir live checks included, since a fix after them moves the head.
- Every kickoff is written from the OLD session with a handoff slot
  (`.claude/kickoff-gortyn-8.x.md`) and carries its items' Warrant lines.

| Milestone | Size | Scope | Gates / items |
|---|---|---|---|
| **8.0 mjolnir bring-up** | S, attended ½ day | cargo-nextest; the seat's session; the OpenSSH `ssh-agent` service Automatic + the phase-8 key; 0082's second local account and the pipe-open refusal; 0154 measured; the 8.4 before-state recorded; the Defender decision | G1–G5 below; P8-1…P8-5; `M8.0.jsonl` (clause 1) |
| **8.1 the named-pipe upstream client** | M, inert | the `agent` split; `Upstream`; the bounded `ERROR_PIPE_BUSY` retry; the probe and diagnostic on a pipe path; the upstream server check (P8-7a); the pipe-server rig; the key's pipe value | P8-6…P8-11; saga green; one live probe on mjolnir; `M8.1.jsonl` |
| **8.2 serve `proxenos/agent/1` on Windows** | M, live behind `serve_agent` | the table flip; `mesh_agent` on Windows; the serve site; the live-requester WARN | P8-12…P8-16; saga green; live: the ALPN offered, a peer refused `no_matching_grant`; `M8.2.jsonl` |
| **8.3 the host pipe door + `enable --identity-agent`** | M, live behind `ssh_agent_forward_seat` | the twin's name; the SDDL bind + attribution; the forward-seat flip; the Windows `enable` path (existence check, measured form, flip text) | P8-17…P8-22; saga green; live: stock `ssh-add -l` through the door reaches the peer (its answer as it stands, P8-22), a refused request puts zero frames on the wire; `M8.3.jsonl` |
| **8.4 the :22 carve-out** | M, OP (admin edit, attended) | Windows defaults; `serve_ssh` on mjolnir; the runbook's Windows section + the dead-man twin; the scanner's Windows leg; the alias flip; the flip itself | P8-23…P8-27; the gate scan passes with mjolnir classified; `M8.4.jsonl` |
| **8.5 review gate → L3 → close** | M, attended | the code-complete security review (8.1–8.4); the records minted (decision 11); L3 on the real fleet; the next minor; the as-built texts | P8-28…P8-30; `phase-8-code-security-review.md`; `M8.5.jsonl` + `M8.5-real-fleet.md`; `tools/release/verify-close.sh <version>` exits 0 |

Integration touch points: 8.1 and 8.2 both edit `main.rs:20-45`
(whichever merges second takes the other's gate); 8.3 edits `enable.rs` and
`config.rs` beside 8.2's flip (disjoint functions); 8.4 is docs, tooling and
two defaults (disjoint). gortyn/phase-7 owns `ask.rs` and `approval/*` until
it merges to `main`; this phase touches neither.

### 8.0 — the bring-up gates (mjolnir, attended)

Read 2026-10-12 on mjolnir (`tools/fleet/win-pwsh`, read-only): proxd
`0.29.0` in session 1 under task `proxenos-seat` (principal `Dustin`,
Interactive, Limited); OpenSSH-for-Windows 9.5p2 (the inbox build);
`ssh-agent` service Stopped and **Disabled**; `cargo nextest` absent; rustc
1.96.0; Windows build 26300 (Pro); the full Hyper-V role disabled,
`VirtualMachinePlatform` enabled, `vmcompute` running, no `vmms` (the HCS
backend ran here on exactly this); local accounts: `Dustin` only enabled; no
Defender exclusions, tamper protection on; sshd on `0.0.0.0:22` and
`[::]:22`, no `ListenAddress`, the inbound rule on the Private profile.

- **G1 nextest runs there.** `cargo nextest run -p proxenos-daemon -p
  proxenos-ssh -p proxenos-ipc` on the box, the Windows pins passing by name
  (the gortyn/4.5 list). Decides: whether 8.1–8.3's live checks can run a
  test binary on the seat, or only the release binary.
- **G2 the seat's session sees the keys.** `ssh-agent` set Automatic and
  started; a NEW ed25519 key generated on mjolnir for this phase (never a
  copy of a Bitwarden-held key), `ssh-add`ed; `ssh-add -l` from the seat's
  OWN session (a process started by the `proxenos-seat` task, not the SSH
  session that drives the box) lists it. Decides: the session-0 risk is
  real or not for this seat; whether `SSH_AUTH_SOCK` is set in the task's
  environment or the key must be named explicitly (decision 5).
- **G3 0082's clause executes.** A second local account provisioned; from
  it (`schtasks` as that user, `win-custody-probe.ps1`'s shape) an open of
  the running daemon's host pipe is REFUSED by the OS (access denied), and
  the same attempt from `Dustin` succeeds. Closes `future/0082`'s one
  unexecuted clause (the DACL proven by observation, not by construction).
- **G4 0154 measured.** The host sleeps ≥ 5 minutes with proxd running;
  on wake, `host_resumed` appears in `proxd.log` or does not. Either way the
  fact is recorded in `future/0154` (Declined, or Open with the measured
  gap); the fix is the Warrant's question.
- **G5 the before-state.** `sshd_config`'s listen lines (none), the
  firewall rule, `Get-NetTCPConnection -LocalPort 22`, the Defender
  exclusion state and the OpenSSH version recorded verbatim into the
  transcript — 8.4's rollback reference. The Defender `target\` exclusion
  (saga's measured first-launch cost) is the operator's call, recorded.

### Numbered normative items

**The close-text rule** (the phase-5/6 rule): one obligation per number; each
observable from a test or a transcript; none closes without a per-item
close-text line (what shipped, the deviation, the pinning test *proved to
discriminate*); numbers are stable, splits take letters, new obligations
append. Every "Pin" is an intent; its shape is the build session's.

**8.0 — the bring-up**

- **P8-1 nextest on the live seat.** G1. Pin: the transcript names the
  run and the by-name pins.
- **P8-2 the agent service and the phase-8 key.** G2; the key's
  fingerprint recorded (it is decision 11's binding). Pin: `ssh-add -l`
  from a task-spawned process.
- **P8-3 0082's clause.** G3. Pin: the refused open from the second
  account, the admitted open from the owner, both in the transcript;
  `future/0082` → Resolved.
- **P8-4 0154 measured.** G4. Pin: the dated note in `future/0154`.
- **P8-5 the before-state.** G5. Pin: the transcript section 8.4 cites.

*Close texts (2026-10-13, gortyn/8.0 — the bring-up, on mjolnir with the
operator at the console; G1's tree `e0aaeea6` (main after #607, CI runs
38331290248 / merge group 38327655163); the record `results/M8.0.jsonl`, the
transcript `results/transcripts/M8.0-mjolnir.txt`):*

- **P8-1 — nextest on the live seat: MET.** `cargo-nextest 0.9.148` installed
  under the operator's account (1.3 min, `~\.cargo\bin`, not `C:\tools`);
  in a detached worktree at `e0aaeea6`, the five crates (the kickoff's three
  plus `proxenos-mesh` and `proxenos-sandbox`, so all nine gortyn/4.5 pins
  run) built in 1.6 min and ran 612 tests: 612 passed, 1 skipped (the
  opt-in `regenerate_agent_wire_vectors`), non-elevated, with the CI
  windows lane's env. The nine gortyn/4.5 Windows pins and
  `host_pipe_dacl_names_only_the_daemon_user_and_system` PASSED by name;
  the DACL pin's assertion is shown executing (`--success-output
  immediate` prints `D:P(A;;FA;;;SY)(A;;FA;;;<Dustin's SID>)`), not
  early-returned. Deviation: two crates added to the kickoff's list; a
  first run from an elevated window is kept as a data point, not the
  verdict. Decides: 8.1–8.3's live checks may run test binaries on the seat.
- **P8-2 — the agent service and the phase-8 key: MET.** `ssh-agent` set
  Automatic and started FIRST (Stopped/Disabled before); the key generated
  at the console in the interactive session, `ssh-add`ed, the private file
  deleted (Q1); fingerprint `SHA256:d7j0Du43eiRN9B/6z2ziTCPjL3v/rgH5P8jFPuUEOAs`
  (decision 11's binding; sent to the coordinator the same day for W3's
  signing 2, Q6b). A one-shot task with the seat's principal (Dustin,
  Interactive, Limited; the seat's `conhost --headless` launch) ran in
  session 1 and listed it; `SSH_AUTH_SOCK` is UNSET there (decision 5:
  proxd names `\\.\pipe\openssh-ssh-agent` explicitly). Control beyond the
  pin: an agent SIGNATURE (`ssh-keygen -Y sign`, verified) from that task
  AND from a key-auth SSH logon (session 0) — listing reads only the clear
  `pub`, a signature needs the protected blob. Measured corrections: the
  store is `HKCU\Software\OpenSSH\Agent\Keys` (not `HKLM`), ACL SYSTEM +
  Administrators; it persisted across the operator's restart (§Custody,
  dated). Not measured: an S4U logon; a logon with no interactive session
  of the same user.
- **P8-3 — 0082's clause: MET.** A standard account `proxenos-probe` opened
  `\\.\pipe\proxenos` (the running daemon's) and got `ERROR_ACCESS_DENIED`
  (5); `Dustin` opened the same pipe (0). The probe's controls discriminate:
  the same account opened `\\.\pipe\openssh-ssh-agent` (0 — it CAN open a
  pipe) and got `ERROR_FILE_NOT_FOUND` (2) on an absent name (absence is
  not read as refusal). Deviation: the `schtasks` shape could not run —
  Users lack `SeBatchLogonRight` on this box (measured) — so the plan's
  fallback `runas` (interactive logon) ran; the principal is what is under
  test. `future/0082` → Resolved. The account is kept for 8.3's re-run and
  removed at 8.5's close.
- **P8-4 — 0154 measured: the detector is BLIND on both states this box
  has; a `QueryUnbiasedInterruptTime` reading would catch one of them.**
  Modern Standby (the only standby here; no S3) for 390.6 s (Kernel-Power
  506 → 507): wall, `QueryPerformanceCounter` (std's `Instant`),
  `QueryUnbiasedInterruptTime` and `GetTickCount64` advanced 482.226 /
  482.229 / 482.226 / 482.234 s — all four count it. Hibernate (S4,
  `shutdown /h`, 403.7 s by Power-Troubleshooter 1, same proxd process):
  wall 486.839 s, QPC 490.072 s, tick64 486.828 s, but unbiased only
  91.392 s — it EXCLUDES hibernate (a ~395 s gap). No `host_resumed` in
  either; proxd was frozen across both and its peers timed out and
  reconnected unattributed. `future/0154` stays Open with both dated
  measurements. **Ruled (operator, 2026-10-13): DEFER;** the wrapper is
  kept as a named PARTIAL option (it would attribute hibernate, not Modern
  Standby); Modern Standby needs a different mechanism, not designed here.
- **P8-5 — the before-state: MET.** Recorded verbatim in the transcript's G5
  section (what 8.4 restores to): `sshd_config` sha256 `F5AD291C…B0C96EFF`
  with only the commented `#Port 22` / `#AddressFamily any` /
  `#ListenAddress 0.0.0.0` / `#ListenAddress ::` (L9–12); sshd
  Running/Automatic; rule `OpenSSH-Server-In-TCP` enabled, inbound allow,
  Private, TCP 22, any/any, `sshd.exe`, the only TCP-22 rule; listeners
  `0.0.0.0:22` and `[::]:22`; Ethernet Private; `OpenSSH_for_Windows_9.5p2`;
  the seat task's principal Dustin/Interactive/Limited; Defender: no
  exclusions. The Defender decision (operator, 2026-10-12): a folder
  exclusion on the G1 worktree's `target\` only, added after G5 (the one
  8.0 delta); Smart App Control was already OFF.

**8.1 — the named-pipe upstream client (inert)**

- **P8-6 the `agent` split.** The upstream client, `read_frame`, the
  verdict path and `forward`'s driver build on Windows; the Unix socket
  listeners and `host_door`'s Unix bind stay `cfg(unix)`. No behaviour
  change on Unix. Pin: the `windows` lane compiles the shared module and
  runs its table tests (today they run on macOS and Linux only,
  `agent.rs:96-100`, `:1256`).
- **P8-7 `Upstream::Pipe`.** Both `round_trip`s (`agent.rs:819`,
  `mesh_agent.rs:789`) and `probe_upstream` dial a `NamedPipeClient` when
  the path is a pipe path (`\\.\pipe\` prefix, case-insensitive on the
  `\\.\` and `\\?\` forms); the once-connected stream is terminal on any
  broken exchange, as today (`agent.rs:835-838`); the key-holding seat's
  slot-before-dial order (`mesh_agent.rs:798-812`) is kept. The
  `security_qos_flags` level is the measured one (decision 4), set at ONE
  place both dials share. Pin: a tokio pipe-server rig round-trips an
  identities request through each dial; the level is a named constant a
  table reads.
- **P8-7a the upstream server check (ruled 2026-10-12, review Q-1).**
  After a successful `open` and before the first frame, both dials and the
  probe verify the server: `GetNamedPipeServerProcessId` → that process's
  token user, or the pipe object's owner from the client handle (8.1
  measures which NPFS answers for a client handle), must be `LocalSystem`
  or the daemon's own SID; otherwise the handle is closed unread, the
  request answers `upstream_unavailable`, and the daemon WARNs once per
  startup naming the SID it found. The check lives in `proxenos-ipc` as a
  safe fn over one `// SAFETY:` block, pure where it can be (the
  SID-comparison half takes the SIDs as values and is table-tested on every
  lane). Pin: the rig's pipe server is the test's own SID → admitted; the
  comparison fn with a foreign SID → refused; and because a rig cannot run
  a server as another account, the dial takes its admitted set as a VALUE:
  the rig hands it a set that excludes the test's own SID, so its counting
  pipe server stands in for the squatter and must count zero frames — a
  splice that skips the check before the first frame turns that assertion
  red (the `discriminate` suite).
- **P8-8 `ERROR_PIPE_BUSY` is bounded.** Retried with a short sleep only
  until `UPSTREAM_PROBE_DEADLINE`; past it the probe reports unreachable
  and a request answers `upstream_unavailable`. Pin: a rig with one busy
  instance → the deadline's error; a splice that retries unbounded turns
  the test red (the discriminate suite).
- **P8-9 the probe diagnostic on a pipe path.** `report_upstream_probe`
  renders the pipe path and the source like a socket path; the "no answer
  within" wording unchanged. Pin: a table row per path kind.
- **P8-10 the lane proof.** The `windows` lane runs P8-6…P8-9's tests; a
  live probe on mjolnir against the real agent pipe succeeds (`M8.1`).
- **P8-11 the key takes the pipe value.** `ssh_agent_socket` /
  `--ssh-agent-socket` / `PROXENOS_SSH_AGENT_SOCKET` / `SSH_AUTH_SOCK` accept
  a pipe path on Windows; on Unix a pipe-shaped value is refused at startup
  with the existing "not a socket" text. Pin: the config table (both
  platforms passed in).

*Close texts (2026-10-13, gortyn/8.1 — the named-pipe upstream client, inert;
PR #620 into `gortyn/phase-8`; the recorded live legs ran at `a16a66bc` (CI
run 38488264858, every lane green); reviewed by `/review medium
fable` (run 38465446982, 7 findings), its one delta (run 38470202569, 5
findings) and a narrowed review of the qos change (run 38487197347, 6
findings), no MAJOR; the record `results/M8.1.jsonl`, the transcript
`results/transcripts/M8.1-mjolnir.txt`):*

- **P8-6 — the `agent` split: MET, with a stated narrowing.** `mod agent`
  compiles on every platform: the one capability site, the row writer,
  `read_frame`, `open_door`, the upstream client and the probe, `forward`'s
  driver, `host_door`'s selector and `notice`. Gated inside it, `cfg(unix)`:
  the Unix listeners, `host_door`'s bind, the sandbox sink, AND the per-sandbox
  LOCAL door's ask-driving half (`serve`/`drive`/`open`, the `approvals` /
  `sheets` fields). Deviation: decision 3 named only the listeners. The local
  door drives gortyn/phase-6's ask, whose modules (`grants::signing::ask`,
  `approval::{sheet,runner,enrollment}`) are `cfg(unix)` and phase-7's to
  change (§Integration); un-gating them was measured (24 errors into
  `approval/*`) and not done. The grant verdict itself (`grants::signing`)
  already compiled everywhere. On Windows the module carries
  `cfg_attr(windows, allow(dead_code))` until 8.2/8.3 add its callers. No
  Unix behaviour change (the macOS/Linux lanes). Pin: the `windows` lane
  compiles the module and runs `host_door_tests`, `notice_tests` and the new
  upstream tables (CI 38471927380, a run of the 8.1 review rounds; it exists,
  but `M8.1.jsonl` does not carry it, whose recorded run is 38488264858 —
  the gortyn/phase-8 code security review, W55); a scrape-coverage guard
  (`the_scrape_covers_every_source_the_door_is_made_of`) went red when
  `upstream.rs` appeared beside the door — it is scraped now.
- **P8-7 — `Upstream::Pipe`: MET.** `enum Upstream { Unix(UnixStream) |
  Pipe(NamedPipeClient) }` (one arm per platform), dialled by ONE
  `agent::upstream::dial` that both `round_trip`s (`AgentBroker`,
  `mesh_agent`) and `probe_upstream` call. Unix = the `UnixStream::connect` it
  replaced. A once-connected stream stays terminal on a broken exchange;
  `mesh_agent`'s slot-before-dial order is unchanged (it stays
  `cfg(all(unix, mesh))` until 8.2). The qos level is ONE constant,
  `proxenos_ipc::UPSTREAM_PIPE_QOS` = `SECURITY_SQOS_PRESENT |
  SECURITY_ANONYMOUS`, pinned at compile time (proved: IDENTIFICATION fails
  the Windows build). Pin: the
  Windows rig round-trips an identities request through the pipe dial
  (`an_identities_request_round_trips_through_the_pipe_dial`). Measured live
  (decision 4's question; mjolnir, 2026-10-13/14): from the seat's own shape
  (leg B: Dustin, Interactive, Limited, session 1) the agent LISTED and
  SIGNED with the phase-8 key at ANONYMOUS, IDENTIFICATION and
  IMPERSONATION alike (at 72261c0e, 4fcd3a68 and a16a66bc); from a NETWORK
  logon (leg A: the SSH session, elevated, session 0) it listed at all three
  and refused to SIGN (`SSH_AGENT_FAILURE`) at all three. Deviation, ruled by
  the operator: the level was LOWERED from tokio's IDENTIFICATION default to
  ANONYMOUS (least privilege, measured sufficient for the seat). An
  SSH-launched (network-logon) proxd cannot sign at any level and is not a
  supported seat (recorded in the PRD, no future item; gortyn/8.0's
  `ssh-keygen -Y sign` did sign from such a session — what differs is not the
  level, and is not known).
- **P8-7a — the upstream server check: MET.** After a successful open and
  before the first frame, the dial reads the pipe object's OWNER through the
  client handle (`proxenos_ipc::pipe_owner_sid`: `GetSecurityInfo`, ONE
  `// SAFETY:` block, operator-approved) and admits only LocalSystem or the
  daemon's own SID (`pipe_server_admitted`, platform-neutral, table-tested on
  every lane). A refused server's handle is dropped unread, the request
  answers `upstream_unavailable`, and the daemon WARNs once per process per
  refusal arm (`ServerRefusal::NotAdmitted { owner }` /
  `OwnerUnreadable`, both fail closed — the second added by review D1).
  Measured which NPFS answers for a client handle (the PRD's open choice):
  the owner — `S-1-5-18` on mjolnir's agent pipe (2026-10-13T19:44Z,
  elevated session; re-read by proxd's own dial from both legs, every level) —
  chosen over `GetNamedPipeServerProcessId` → token (review N-1's PID reuse; a
  non-elevated daemon cannot open a LocalSystem token). Pins: the comparison
  table (a foreign SID refused); the explicit-owner Windows rig (the rig's
  server is this account → admitted; a set without it → refused); the
  counting-server rig (`a_server_outside_the_set_counts_zero_frames`);
  **proved to discriminate**: the skipped-check splice turns
  `a_server_the_set_does_not_name_is_dropped_unread` red (panoptest
  discriminate MET at `2a29f26b`, run 20261013-203514Z-41700-000000:
  "a squatter's pipe was handed to the caller"). Live against a GENUINELY
  foreign owner (operator-added leg A2, on all three heads):
  `proxenos-probe` (…-1005, via `runas`) served
  `\\.\pipe\proxenos-8.1-foreign` granting Dustin read/write; the production
  dial refused it as `ServerRefusal::NotAdmitted` naming exactly that SID (the
  SID the server recorded once its pipe existed), before any byte — the
  refusal returns `Err` and no handle escapes (the server's 0-byte count is its
  own record, not the evidence). *(2026-10-16: this is the server check's
  one block; the security review's fixes add more `unsafe` in `proxenos-ipc`,
  W44 and W3, decision 14's amendment.)*
- **P8-8 — `ERROR_PIPE_BUSY` is bounded: MET, with a stated deviation (the
  outer bound is the deadline plus one busy pause).** Only `ERROR_PIPE_BUSY`
  (`proxenos_ipc::ERROR_PIPE_BUSY`, compile-time-asserted against
  windows-sys) is retried, with a 25 ms pause (kickoff Q2's default), until
  `UPSTREAM_PROBE_DEADLINE` (2 s) from the first attempt; then `TimedOut`
  "no answer within 2s: the pipe stayed busy" — the probe reports it
  unreachable, a request answers `upstream_unavailable`; a missing pipe fails
  at once. Pins: the neutral paused-clock test (exactly the deadline, 81
  attempts) and the Windows rig (one instance held → busy until the
  deadline; the raw error measured as 231; 4.1 s for the dial's 2 s + the
  probe's 2 s); **proved to discriminate**: the unbounded-retry splice turns
  `a_pipe_that_stays_busy_fails_at_the_deadline` red (panoptest discriminate
  MET at `2a29f26b`, run 20261013-203453Z-40787-000000: "the busy retry is
  bounded by its deadline: Elapsed"). Deviation (review F4/D5): on Windows
  the probe has no outer timeout of its own. As closed, the dial's busy
  deadline was the ONLY bound, and the open (`CreateFileW`) and owner read
  ran as single synchronous calls that no timer could preempt, so the open
  itself was unbounded. **Bounded since the gortyn/phase-8 code security
  review fix W52:** each attempt's open and owner read run on the blocking
  pool, and the whole dial sits under one timer at the deadline plus one
  busy pause (2 s + 25 ms = 2.025 s; not the deadline itself, which would
  race the busy retry's own last attempt). A stall answers `TimedOut` ("no
  answer within 2s: the pipe's open or owner read did not return"), and a
  late handle is dropped unread on the detached task (pinned by
  `an_open_or_owner_read_that_never_returns_is_bounded`, every lane). Unix
  keeps the 2 s timeout around `connect`.
- **P8-9 — the probe diagnostic on a pipe path: MET.** The startup line
  renders a pipe path with its backslashes literal (`\\.\pipe\openssh-ssh-agent`),
  every other byte escaped as for a socket path, whose rendering is
  unchanged; "no answer within" unchanged; the probe runs on Windows too.
  The WARN's remedy is per OS (review F5/D2): macOS byte-identical, Windows
  names the ssh-agent service, Linux no longer shows the macOS hint
  (pre-existing at `90675f9b`; log-only). Pin: the path-kind table
  (`the_probe_line_renders_each_path_kind_table`). Live (both legs): `INFO agent:
  upstream agent socket source="live probe (gortyn/8.1)"
  path=\\.\pipe\openssh-ssh-agent probe="ok"`.
- **P8-10 — the lane proof: MET.** The `windows` lane runs P8-6…P8-9's tests
  (every rig above PASSED on each head). Live on mjolnir at `a16a66bc`
  (2026-10-14T00:27Z, the record; runs at 72261c0e, 23:25Z — which found the
  network-logon limitation and drove the ANONYMOUS ruling — and at 4fcd3a68,
  00:01Z, are in the transcript): the env-gated
  `live_the_seats_agent_pipe_lists_and_signs_through_the_dial` PASSED from
  the seat's shape with signing REQUIRED at the production level (probe ok,
  owner S-1-5-18, the phase-8 key `SHA256:d7j0…OAs` listed and signed) and
  PASSED from the SSH session in its network-logon-verified `measured` mode;
  the foreign-owner leg PASSED. Deviation: the live test was restructured
  twice (measure every level before judging; the waiver gated on a NETWORK
  token) after the first run's in-loop assert hid a level.
- **P8-11 — the key takes the pipe value: MET, plus one operator-added
  change.** `ssh_agent_socket` / `--ssh-agent-socket` /
  `PROXENOS_SSH_AGENT_SOCKET` / `SSH_AUTH_SOCK` accept `\\.\pipe\…` or
  `\\?\pipe\…` on Windows (kickoff Q1's default: either case, a non-empty
  name with no further `\` or NUL, ≤ 256 UTF-16 units); a configured non-pipe
  value refuses startup naming its source and `\\.\pipe\openssh-ssh-agent`.
  On Unix a pipe-shaped value is relative and refuses with the unchanged text.
  The serve refusal's no-upstream text names the Windows pipe (its Windows
  arm stays 8.2's). Added by the operator (in session): an INHERITED
  `SSH_AUTH_SOCK` that is not a pipe path (Git for Windows' MSYS socket) is
  ignored on Windows (`AgentSocketSource::InheritedNotAPipe`, its startup
  line naming the fix) instead of refusing startup as it did before. Pins:
  `pipe_paths_are_the_two_local_prefixes_and_a_plain_name_table`,
  `the_agent_socket_shape_refuses_startup_per_platform_table` (both arms on
  every lane), `an_inherited_non_pipe_is_never_an_upstream_on_windows`.

**8.2 — serve `proxenos/agent/1` on Windows**

- **P8-12 the serve refusal's Windows arm goes.** `refuse_serve_agent_if_unsatisfiable`
  keeps `on_windows` and the no-upstream arm; the pin is retargeted by
  name. Pin: the table runs `[false, true]` and expects acceptance on both
  with an upstream, refusal on both without.
- **P8-13 `mesh_agent` compiles on Windows.** `cfg(feature = "mesh")`; its
  `round_trip` dials through P8-7's `Upstream` (today a bare `UnixStream`,
  `mesh_agent.rs:808-812`); the no-mesh lane unchanged. Pin: the lane, and
  P8-7's rig driven through the handler's dial.
- **P8-14 the serve site.** The handler is injected on Windows exactly as on
  Unix; `#[cfg(not(unix))] let _ = serve_agent;` removed. Pin: a Windows
  daemon test observes the ALPN offered when `serve_agent = true`.
- **P8-15 the live check.** mjolnir with `serve_agent = true` and the pipe
  upstream offers the tenant; a peer whom no record names is refused
  `no_matching_grant` at open with no upstream contact, recorded on
  mjolnir's chain as a `Requester::Peer` verdict (`grant.denied` with
  `enforcement_point = ssh_signing` and `peer_device_uuid` set; the kinds
  total 60). Pin: `M8.2`.
- **P8-16 `warn_live_requester_rows` on Windows.** The startup WARN per
  installed `ssh-signing` record naming a peer requester, and the "no set
  installed" WARN, render on Windows. Pin: the log line in `M8.2`.

*Close texts (2026-10-14, gortyn/8.2 — serve `proxenos/agent/1` on Windows;
PR #630 into `gortyn/phase-8`; the live check ran the Branch-bundles build of
`9352bea5` (CI run 38511304655, every lane green; bundle run 38516535864);
reviewed by `/review medium fable` (run 38503513021, 6 findings) and its one
delta (run 38509377227, 6 findings), no MAJOR; the record `results/M8.2.jsonl`,
the transcript `results/transcripts/M8.2-mjolnir.txt`):*

- **P8-12 — the serve refusal's Windows arm goes: MET.**
  `refuse_serve_agent_if_unsatisfiable` keeps the no-upstream bail and the
  platform parameter (`_on_windows`, which no arm reads; its doc says an arm
  that reads it must add a call-site pin). The pin is retargeted by name:
  `serve_agent_refuses_startup_without_an_upstream_and_on_windows` →
  `serve_agent_refuses_startup_without_an_upstream_on_both_platforms`. It runs
  `[false, true]`: accepted with an upstream on both, refused without on both,
  the remedy naming both keys and `\\.\pipe\openssh-ssh-agent`. Splicing the
  old Windows bail back turns it red. By the operator's F3 ruling the
  `main.rs` platform scrape (`main_tells_the_serve_agent_refusal_the_real_platform`)
  was removed: no arm reads the value, so it proved nothing.
  *(2026-10-16, gortyn/phase-8 code security review W46: the splice re-ran
  through panoptest's `discriminate` suite at `1430897c`; its run id is in
  [`results/M8.x-pins.md` §P8-12](results/M8.x-pins.md#p8-12).)*
- **P8-13 — `mesh_agent` compiles on Windows: MET, with a stated narrowing.**
  `mod mesh_agent` is `cfg(feature = "mesh")`; the no-mesh lane is unchanged
  (its clippy is clean). Its `round_trip` already dialled 8.1's `Upstream`. The
  suite runs on the `windows` lane against a pipe upstream served by the test
  process (`FakeAgentListener`: instances OWNED by the process via the dev-only
  `proxenos-ipc/test-seams` helper, so the PRODUCTION dial, 8.1's owner check
  included, admits them; a backlog of 2, 16 for the pending-sign pin). The
  shutdown drain (`agent_work` close + wait before `store.close()`) was
  `cfg(unix)` and is now unconditional, pinned on every default-feature lane by
  a `main.rs` scrape whose splices (listed in the record) each went red. Narrowing: the G5 rig and
  the two `measure` opt-ins stay `cfg(unix)`; they spawn OpenSSH's own
  `ssh-agent` per test on a Unix socket, and the Windows agent is one
  machine-wide service. `mod agent`'s Windows dead-code allowance stays until
  8.3 (about 30 dead items measured with it removed). Pin: the `windows` lane,
  2509 passed (job 115680262127), the mesh_agent suite and G6 included.
  *(2026-10-16, gortyn/phase-8 code security review W46: the scrape's splices,
  the record's and those its commits name, with the three green controls,
  re-ran through panoptest's `discriminate` suite at `1430897c`; run ids in
  [`results/M8.x-pins.md` §P8-13](results/M8.x-pins.md#p8-13).)*
- **P8-14 — the serve site: MET, with a stated deviation.** The serve site is
  `cfg(feature = "mesh")` and `#[cfg(not(unix))] let _ = serve_agent;` is gone;
  the handler is injected on Windows exactly as on Unix. Deviation: the PRD's
  pin is "a Windows daemon test observes the ALPN offered"; the serve site
  lives in `async main` and no hermetic test drives it. Its rig twin
  `the_tenant_is_offered_and_refuses_an_unnamed_peer_before_any_upstream_contact`
  (G6, every lane, PASSED on `windows`) runs a real `MeshSupervisor` with the
  real handler over the platform upstream: the ALPN is offered, an unnamed peer
  is refused `no_matching_grant` with a `grant.denied` on the seat's chain and
  zero upstream connections. With `agent_handler = None` spliced in, the dial
  fails ("peer doesn't support any known protocol"). The production serve site
  is proved by P8-15. *(2026-10-16, gortyn/phase-8 code security review W46:
  the rig splice re-ran through panoptest's `discriminate` suite at
  `1430897c`; its run id is in
  [`results/M8.x-pins.md` §P8-14](results/M8.x-pins.md#p8-14).)*
- **P8-15 — the live check: MET, with stated deviations.** On mjolnir, the
  8.2 proxd (the Branch-bundles build of `9352bea5`) ran with `serve_agent =
  true` and `ssh_agent_socket = '\\.\pipe\openssh-ssh-agent'` and offered the
  tenant. mac-dev (`47a22b92…`), whom no record names, opened
  `proxenos/agent/1` from a sandbox (`ssh-add -l`). It was refused
  `no_matching_grant` at open, with no upstream contact: mjolnir's chain holds
  ONE `grant.denied{no_matching_grant, ssh-signing, ssh_signing, advisory
  false, peer_device_uuid 47a22b92…, presenting_endpoint_id 7f48a6fe…}` and no
  `agent.request` or `agent.connection_closed` row (a refusal at open writes the
  denial alone). mac-dev's chain records `agent.request{refused,
  no_matching_grant, dialed}`. Control: the same open against the seat's 0.29.0
  build minutes earlier was refused `peer_unreachable`, because that build does
  not offer the tenant. The kinds total 60. Deviations, by operator ruling (the
  seat untouched): the check ran on a COPY of the seat's state (`state.db`
  included, taken after the seat stopped; same identity, epoch 29, grant set
  seq 11) under a one-shot Interactive task with `--backend memory`, not the
  seat's own process; the seat's binary, config, store and Credential Manager
  were never written, and the seat ran again on 0.29.0 afterwards. The 8.2
  build healed the COPY's CRLF migration checksums (#541's one-way step). A
  first attempt failed safe: the elevated SSH robocopy left the copy's
  `transport.key` owned by `BUILTIN\Administrators`, and proxd refused the key;
  the copy now keeps owner and ACLs. Correction to the kickoff: `ssh_agent_socket`
  is a TOP-LEVEL `config.toml` key, not a `[mesh]` one.
- **P8-16 — `warn_live_requester_rows` on Windows: MET.** Live, the copy's
  startup rendered the "no set installed" WARN at the serve site (`serve_agent is
  set but NO grant set is installed: the requester rows this seat is about to
  serve are unknown`), then on `grant_set_installed seq=11 records=7` the
  install-time line `serve_agent: no installed ssh-signing record names a peer
  requester, so no peer can be served yet` (INFO). No record names a peer, so
  the per-record WARN had nothing to render live. Its Windows rendering is
  pinned by the install-time log tests, now `cfg(feature = "mesh")`, which
  PASSED on the `windows` lane
  (`serving_warns_when_peer_grants_first_land_and_change` and its siblings).

**8.3 — the host pipe door and `enable --identity-agent`**

- **P8-17 the twin's name.** ONE derivation from the daemon's pipe name
  (`\\.\pipe\proxenos` → `\\.\pipe\proxenos-agent`, `agent_door_socket_path`'s
  rule, `listener.rs:781`); the owner-authority listener list
  (`runtime_dir_listeners`, `listener.rs:803`) names it on Windows. Pin:
  the list's real-daemon enumeration test, Windows arm (enumerating
  `\\.\pipe\` for the `proxenos*` names a live `proxd` leaves).
- **P8-18 the bind and the attribution.** `bind_pipe_scoped` with the R39
  SDDL and the first-instance flag; a failed bind (a squatted or
  already-taken name) REFUSES STARTUP; `read_named_pipe_client` on accept;
  an unreadable credential drops the client; the forwarding door's
  per-request check (tag 28 + `AgentForward{[seat]}`) unchanged; rows name
  the owner, empty `sandbox_id`, no slot. Pin: the DACL read back off the
  live pipe object (the `windows_seam` precedent), a rig that pre-creates
  the twin's name and sees the daemon refuse, and the door's existing
  authority tests on the Windows lane.
- **P8-19 the forward-seat refusal's Windows arm goes.** Table flip, both
  arms still run; the canonical-uuid, self-seat and `[mesh]`-required
  refusals unchanged; `refuse_upstream_if_door` (`config.rs`, dead code on
  Windows today) gains the pipe twin — an `ssh_agent_socket` naming the
  door's own pipe refuses at startup, compared case-insensitively on the
  `\\.\` and `\\?\` forms. Pin: the table, with the pipe-shaped rows.
- **P8-20 `enable --identity-agent` on Windows.** The pipe must EXIST,
  checked without connecting (decision 8's candidate, measured); the
  written form is the measured one; a self-targeted seat still refuses
  before any write. The check is exists-only (no owner half, decision 8);
  the text `enable` prints names the pipe it will point ssh at. Pin: the
  quoting-form tests gain the pipe form; a connect in the existence check
  turns a rig test red (a pipe server that counts opens); the existence
  check's absent/present table.
- **P8-21 the flip text and the stale-include warning.** The Windows arm of
  `identity_agent_flip` and `stale_include_warning`'s `door && on_windows`
  exclusion go; the texts no longer say "the host agent door is Unix-only".
  Pin: the table.
- **P8-22 the live check (the LOCAL half; review Q-4's default, accepted
  2026-10-12).** On mjolnir with `ssh_agent_forward_seat` set to a serving
  peer, stock `ssh-add -l` against the door reaches the peer and shows the
  peer's answer as it stands — `no_matching_grant` until decision 11 (c)
  is installed; a request the owner's pair does not cover puts zero frames
  on the wire (the peer's chain shows no row). Neither needs a record. The
  covered-keys listing through the door is L3's criterion (3). Pin: `M8.3`.

*Close texts (2026-10-15, gortyn/8.3 — the host pipe door and `enable
--identity-agent`; PR #648 into `gortyn/phase-8`; the live check ran the
Branch-bundles build of `f1f0713e` (CI run 38670062619, every lane green;
windows job 116210923709, 2576 passed; bundle run 38672823530); reviewed by
`/review medium` (run 38648748655, 8 findings), its delta (run 38652416059, 8
findings, one MAJOR: D3) and the narrowed round D3 earned (run 38668502986, 9
findings); the record `results/M8.3.jsonl`, the transcript
`results/transcripts/M8.3-mjolnir.txt`):*

- **P8-17 — the twin's name: MET, with a stated narrowing.**
  `proxenos_ipc::agent_door_pipe_name` is the ONE derivation:
  `agent_door_socket_path`'s rule as pipe arithmetic (`\\.\pipe\proxenos` →
  `\\.\pipe\proxenos-agent`, either prefix, case kept). It returns `None` for
  a twin past the 256-unit limit, for a path that is not a local pipe, and
  (review D4) for a name Win32's open would rewrite (a `/`, a trailing dot or
  space), so proxd's early check, its bind and `enable` all name one pipe.
  `runtime_dir_listeners` picks its arm by the path's shape, so on Windows the
  owner-authority list is the pipe and its twin. Pins (every lane):
  `the_door_pipe_is_the_daemon_pipes_agent_twin_table` and
  `the_listener_list_names_the_pipe_and_its_twin_or_the_socket_and_its_sibling`.
  Spliced suffix (`-agent` → `-agnt`): both tables red. List's pipe arm
  removed (the base's socket-only rule): the list table red. D4's check
  removed: the twin table red (`30ede17e`). The real-daemon enumeration's
  Windows arm,
  `host_door_pipe_e2e::the_pipe_door_binds_as_the_daemon_pipes_twin_and_refuses_unarmed`
  (windows + mesh), finds that proxd's pipes under the test's stem (every
  name derived from its test pipe name) are exactly that list; it PASSED on
  the `windows` lane. It is narrower than the Unix twin, which enumerates
  every socket in the runtime dir: a future proxd pipe at a FIXED name, not
  derived from the pipe name, would escape it (none exists today; corrected
  by the gortyn/phase-8 code security review, W48).
  Narrowing: the e2e runs proxd on a test-only pipe name
  (`PROXENOS_TEST_PIPE_NAME`, read only under `proxenos-ipc`'s `test-seams`
  feature, which only a dev-dependency enables), because saga's resident
  test-mesh seat holds `\\.\pipe\proxenos`. By the operator's Q-D ruling
  ("keep what 8.3 built", relayed by the coordinator and confirmed in session),
  saga's seat and every production proxd keep `\\.\pipe\proxenos`, with no
  shipped flag and no change to decision 14.
  Live (C5): with the 8.3 copy up, `\\.\pipe\` listed `openssh-ssh-agent`,
  `proxenos` and `proxenos-agent`; at D, with the copy gone, the 0.29.0 seat
  held `proxenos` and no door.
  *(2026-10-16, gortyn/phase-8 code security review W46: the three splices
  re-ran through panoptest's `discriminate-package` suite at `1430897c`; run
  ids in [`results/M8.x-pins.md` §P8-17](results/M8.x-pins.md#p8-17).)*

- **P8-18 — the bind and the attribution: MET, with stated deviations and an
  observed narrowing.** The
  door binds through `Listener::bind_pipe`, the host pipe's own call. Its DACL
  is therefore R39's owner + `LocalSystem` by construction, and that call
  already requests the first instance (`FILE_FLAG_FIRST_PIPE_INSTANCE`), so
  the kickoff's check finds nothing to fix. Deviation: the PRD names
  `bind_pipe_scoped(twin, R39 SDDL)`; one call means no second SDDL string to
  drift (`the_pipe_door_binds_through_the_host_pipes_own_call` names
  `bind_pipe` and refuses `bind_pipe_scoped`). A taken name REFUSES STARTUP,
  early (before the store opens) and at the bind:
  `a_door_pipe_another_process_holds_refuses_early_and_at_the_bind`, with its
  control `a_free_door_pipe_binds_and_then_reads_as_held` (windows). Despite
  its name, that test's holder is a pipe the TEST's own process creates, in
  its own account. That is equivalent for what it asserts (the early check
  is a name listing, and the first-instance bind fails on any existing
  instance); the cross-ACCOUNT squat stays `future/0262`'s (review W54).
  `Listener::accept_raw_pipe` attributes every client inside `proxenos-ipc`
  (pid, and the SID read under impersonation) and returns
  `RawPipeClient::{Attributed, Unattributed}`; after review D3 (MAJOR), a
  pipe-path `PeerInfo` carries a SID by type. The door refuses an unreadable
  credential as `Unattributed`, naming the cause; the IPC pipe still drops
  it. The gate, by the operator's Q-B ruling ("Yes, restrict it."): proxd's
  own process is refused first, whatever its identity (the D7 ruling, as on
  Unix); then no SID is unattributed; then strict SID equality, so
  `LocalSystem`, which the DACL admits, is refused, as root is on Unix. The
  per-request check is unchanged: the same `HostDoor` driver, tag 28 +
  `AgentForward{[seat]}`. `host_door_pipe_e2e`: an owner's client gets
  `SSH_AGENT_FAILURE` and writes one `agent.request{capability_denied,
  dialed}` row naming the peer, with an empty `sandbox_id`, and the chain is
  valid. (The door is unarmed there, so no upstream open happens; the
  absent slot is pinned on the armed rig,
  `forward_tests::the_owner_armed_pair_serves_and_its_rows_name_the_owner_with_no_sandbox`,
  review W54.) Pins:
  - The DACL read back off the live pipe object,
    `windows_seam::agent_door_pipe_dacl_names_only_the_daemon_user_and_system`
    (armed by `PROXENOS_RUN_WINDOWS_IPC_TESTS=1`; the lane's `check_count 5`
    fails if a `windows_seam` case skips).
  - The `mod pipe` rig rows (windows). The owner reaches the queue. Another
    account, proxd's own process, proxd's anonymous dial and an anonymous
    client never do, and each asserts its exact refusal tally by kind
    (review N5).
  - `the_pipe_client_refusal_order_table` (every lane), spliced three ways:
    SID-first (`e2743a7c`), pid-first (`30ede17e`), and back to D7's rule
    (`500d5266`). Each turns it red.

  Kickoff correction: pipe names are machine-global, and session 0 opens the
  session-1 seat's pipe (M8.0 §G3 leg (a)). The DACL and the SID gate are the
  boundary. Live (C6): the 0082 probe from the second account,
  `proxenos-probe`, at mjolnir's console in session 1, got Win32 5
  (`ERROR_ACCESS_DENIED`) at the door and at the IPC pipe, 0 at
  `openssh-ssh-agent` (the account can open a pipe) and 2 for a missing name;
  the owner's leg (C6o, session 0) got 0 / 0 / 0 / 2. Observed narrowing,
  filed as `docs/future/0263` by the operator's ruling: the owner's probe
  opens without `SECURITY_SQOS_PRESENT` and closes without writing, and the
  door refused it as unattributed, Win32 1368 ("Unable to impersonate using a
  named pipe until data has been read from that pipe"). The identity is read
  at accept, before any byte, and a client that opens without QoS is
  attributable only once it has written (assumed: Windows' default dynamic
  tracking), so it is refused whenever its first write lands after that
  read. It fails closed, both live `ssh-add` opens were attributed, and the
  IPC pipe has read identities the same way since R39.
  *(2026-10-16, gortyn/phase-8 code security review W46: the order table's
  three splices, the warnings table's three (the record's) and the early
  check's text splice (`e2743a7c`'s F4) re-ran through panoptest's
  `discriminate` suite at `1430897c`; run ids in
  [`results/M8.x-pins.md` §P8-18](results/M8.x-pins.md#p8-18). The `mod pipe`
  rig rows and the DACL read-back are the `windows` lane's and carry no
  splice.)*

- **P8-19 — the forward-seat refusal's Windows arm goes: MET, with a stated
  deviation.** Deviation (review W56): the plan's "table flip, both arms
  still run" did not hold; the function takes no platform at all, and the
  both-platforms table is replaced by a platform-free row the `windows` lane
  also runs (an arm that needs the platform again takes the parameter back
  with a pin that `main` passes the real one).
  `refuse_forward_seat_if_unsatisfiable` loses `on_windows` and its bail. The
  canonical-uuid and `[mesh]`-required refusals are unchanged, and the
  self-seat refusal (`refuse_forward_seat_if_local`) now runs in both
  platforms' door blocks (the `main.rs` scrape
  `the_local_seat_check_precedes_the_bind_in_main` pins the order in each).
  `refuse_upstream_if_door` gains the pipe arm. Names are compared as
  `CreateFileW` opens them (`std::path::absolute` on Windows, review m2,
  `697d2bd7`), case-insensitively, on either prefix. Pins (every lane):
  - `forward_seat_refuses_startup_when_unsatisfiable`, whose accepting row
    the `windows` lane runs. With the base's Windows bail spliced back (as it
    fires on Windows): red.
  - `an_upstream_naming_the_door_pipe_refuses_startup_table` (9 rows). Its
    pipe arm spliced to never refuse: red. Spliced to a case-sensitive
    comparison: red.
  - `the_door_pipe_refusal_agrees_with_what_the_os_opens` (windows) measures
    all 10 Win32 rewrite premises against a real open.

  `main_tells_the_forward_seat_refusal_the_real_platform` is retired with the
  arm it pinned (8.2's F3 shape). Live (B): the 8.3 copy started with
  `ssh_agent_forward_seat` set and opened the door, ready in 1 s, with the
  WARN `the host agent door is OPEN …` naming the seat and
  `pipe=\\.\pipe\proxenos-agent`.
  *(2026-10-16, gortyn/phase-8 code security review W46: the three splices
  re-ran through panoptest's `discriminate` suite at `1430897c`; run ids in
  [`results/M8.x-pins.md` §P8-19](results/M8.x-pins.md#p8-19).)*

- **P8-20 — `enable --identity-agent` on Windows: MET, with a stated
  deviation.** Measured first (M0, on mjolnir, OpenSSH_for_Windows_9.5p2,
  read-only):
  - The config parser folds `\\` to `\`, even inside quotes. The pipe's own
    spelling therefore fails, bare, double- or single-quoted (Win32 error 3).
  - `//./pipe/…` parses verbatim and connects, quoted or bare.

  `enable` writes `IdentityAgent "//./pipe/<name>-agent"`. Deviation: the
  existence check is neither of decision 8's candidates (`WaitNamedPipeW`,
  `CreateFileW` with access 0) but a LISTING of `\\.\pipe\`
  (`proxenos_ipc::pipe_exists`, std `read_dir`, no new `unsafe`). It opens
  nothing and reads a busy pipe as present. A name Win32's open would rewrite
  is refused before any listing: the twin's derivation refuses it, and the
  written form re-applies the same predicate,
  `proxenos_ipc::pipe_name_opens_as_written` (review F2, N3). A seat that
  targets itself never opens a door (P8-19's self-seat refusal), so `enable`
  finds no pipe and refuses before any write. Pins:
  - `the_windows_door_is_the_pipes_twin_checked_by_name_and_written_measured`
    (every lane). Spliced to the old form: red (`e2743a7c`); spliced to the
    unchecked form: red (`f1f0713e`).
  - `identity_agent_on_windows_checks_the_door_pipe_by_name_and_writes_the_measured_form`
    (windows). An absent twin exits 1 before `~/.ssh` exists. A pipe server
    at the twin's name counts ZERO connects across `enable`, and its control
    (one real open counts one) proves the counter counts.
  - `pipe_exists_tests` (windows):
    `the_existence_check_reads_absent_busy_and_a_non_pipe_apart` and
    `the_existence_check_opens_nothing_and_a_client_open_is_counted` (zero
    opens from the check, one from a client: the counter's control).
  - `the_measured_pipe_form_passes_enables_validation_on_windows`.

  Deviation (review W49): the planned splice, a CONNECTING existence check
  observed turning a rig red, never ran. The evidence substituted for it is
  the counting rigs' own control (one real open counts one, so a zero count
  across `enable` is a real zero) and the primitive itself: `pipe_exists` is
  a std `read_dir` listing, so a connecting regression would have to replace
  it. Discrimination is argued, not observed.

  Live (C4): `enable --identity-agent` into a scratch HOME exited 0, said it
  points `*.mesh` hosts at `//./pipe/proxenos-agent`, and wrote
  `IdentityAgent "//./pipe/proxenos-agent"` in both blocks; `ssh -G` resolved
  `identityagent //./pipe/proxenos-agent`, and the account's own
  `~\.ssh\config` was absent before and after.
  *(2026-10-16, gortyn/phase-8 code security review W46: the two splices of
  the every-lane table re-ran through panoptest's `discriminate` suite at
  `1430897c`; run ids in
  [`results/M8.x-pins.md` §P8-20](results/M8.x-pins.md#p8-20). W49's
  deviation above stands.)*
  *(2026-10-22, gortyn/8.5 L3 arm (3): a second stated deviation, beside
  W49's. Through this include, a Windows `ssh.exe` to a `.mesh` seat never
  exits after its session ends; the session itself works
  ([`owed/phase-8/04`](owed/phase-8/04-windows-ssh-through-the-dial-bridge-never-exits.md),
  a Follow-up by operator ruling 2026-10-22).)*
  *(2026-10-29, owed/gortyn/phase-8/04: a spike found the hang in
  Win32-OpenSSH's own client. ssh.exe hangs with no dial and no
  ProxyCommand, against a real OpenSSH sshd too, when its stdout is a pipe
  and the output is short; a part for the dial on the ProxyCommand path is
  not excluded. With stdout a file, a short command through the dial exited
  0 against a loopback test target (the mesh path of this arm was not
  re-run, and its stdout shape was not recorded). Outputs of 256 KiB and
  more stall even to a file, and Win32-OpenSSH 10.4p1 behaves the same.
  The item is promoted to
  [`future/0322`](../../future/0322-windows-ssh-exe-never-exits-when-its-stdout-is-a-pipe.md)
  (operator rulings, 2026-10-29).)*

- **P8-21 — the flip text and the stale-include warning: MET.**
  `identity_agent_flip`, `replaced_notice` and `stale_include_warning` lose
  their Windows arms; no text says "the host agent door is Unix-only". The
  include TEMPLATE is byte-unchanged, since recognition rebuilds a file byte
  for byte. Pins (every lane):
  - `the_identity_agent_flip_names_each_direction_and_never_cries_wolf`, with
    both door forms. The old Windows arm spliced back for the pipe form: red.
  - `dial_warns_once_about_a_stale_include_and_proceeds` (cli). The exclusion
    spliced back as it fired on Windows (no `--identity-agent` for a door):
    red.
  - `the_replaced_notice_names_the_old_flags_and_advises_the_door_flag`.

  *(2026-10-16, gortyn/phase-8 code security review W46: the two splices
  re-ran through panoptest's `discriminate` suite at `1430897c`; run ids in
  [`results/M8.x-pins.md` §P8-21](results/M8.x-pins.md#p8-21).)*

- **P8-22 — the live check (the LOCAL half): MET, with stated deviations.**
  On mjolnir, the Branch-bundles build of `f1f0713e` ran with
  `ssh_agent_forward_seat` set to mac-dev (`47a22b92…`), whose dogfood proxd
  served `proxenos/agent/1` for the window only (its restart timed by the
  coordinator, then reverted). mac-dev's installed set names no peer
  requester, so its answer as it stands is `no_matching_grant`.
  - A request the owner's pair did not cover (C1, before the arm): stock
    `ssh-add -l` with `SSH_AUTH_SOCK=\\.\pipe\proxenos-agent` was refused
    (`agent refused operation`), and the copy logged the unarmed door's arm
    command. The copy's chain holds ONE `agent.request{refused,
    capability_denied, dialed, message_type 11}` naming the peer, with the
    owner as actor and an empty `sandbox_id`, then its
    `agent.connection_closed`. mac-dev's chain holds no `agent.*` and no
    `grant.denied` row: zero frames on the wire.
  - After the arm (C2: `agent_forward` and `agent_brokering` issued), the same
    `ssh-add -l` (C3) reached the peer and showed its answer, a refusal. The
    copy's chain holds `agent.request{refused, no_matching_grant, dialed}`
    carrying the arm's `forward_capability` and `presence_capability`, then
    `connection_closed{mesh_closed}`. mac-dev's chain holds ONE
    `grant.denied{no_matching_grant, ssh-signing, ssh_signing, advisory
    false}` naming mjolnir (`605462cd…`) and its endpoint (`dbff293c…`), and
    no `agent.request`. Of mac-dev's 352 rows over the window, it is the only
    one that names mjolnir.
  - The kickoff's re-run of the 0082 probe against THIS pipe, from the second
    account, was refused (P8-18's C6), and `enable --identity-agent` wrote the
    measured form (P8-20's C4).

  Deviations, by the operator's rulings (M8.2's shape): the check ran on a
  COPY of the seat's state under a one-shot Interactive task with `--backend
  memory`; the seat's binary, config, store and Credential Manager were never
  written, and the seat ran again on 0.29.0 afterwards. The copy healed its
  CRLF migration checksums (#541's one-way step), and the arm's pair lived
  only in the copy. The covered-keys listing stays L3's criterion (3).

*Also in this milestone (no numbered item):*
- The shared pipe listener (the host IPC pipe too), by operator ruling:
  - A failed client connect stands the next instance up before dropping the
    failed one (`2aa8c2d7`; a source-order pin, with the old and the swapped
    order each spliced: red). *(2026-10-16, gortyn/phase-8 code security
    review W46: both splices re-ran through panoptest's
    `discriminate-package` suite at `1430897c`; run ids in
    [`results/M8.x-pins.md` §8.3](results/M8.x-pins.md#83--the-shared-pipe-listener-no-numbered-item).)*
    *(Update, 2026-12-23, #1051: that pin,
    `a_failed_connect_stands_the_replacement_up_before_dropping_the_instance`, is
    gone, approved by the operator by name (rr-1051-tests-1). The rule holds and is
    now pinned by running the step:
    `next_pipe_client_tests::the_instance_in_hand_outlives_a_failing_create_table`.)*
  - A cancelled accept returns its instance to the slot (`edcf476b`;
    `a_cancelled_pipe_accept_keeps_the_name_and_hands_its_client_to_the_next`,
    windows, with a control that sees a released name).
  - The remaining gap, a failed create under resource exhaustion, predates
    8.3 and is filed as `docs/future/0262`. *(Update, 2026-12-23, #1051: closed.
    The listener keeps its last instance until the next one stands:
    rr-pipe-name-1.)*
- `mod agent`'s blanket Windows dead-code allowance is gone, and
  `forward_tests` runs on the `windows` lane.

**8.4 — the :22 carve-out (the Windows TARGET)**

- **P8-23 Windows defaults.** `ssh_host_keys_dir` absent = `C:\ProgramData\ssh`
  on Windows; the known_hosts sources gain the Windows pair; the doc
  comments (`config.rs:238-242`, `ssh.rs:97`) and the wiring
  (`main.rs:1764-1767`, `:2430-2443`) say so. Pin: a table over `cfg!`
  passed in; the dialer's first-connect pin material read from
  `C:\ProgramData\ssh` on mjolnir in `M8.4`.
- **P8-24 the Windows target.** `serve_ssh = true` on mjolnir; the
  `ssh-admission` record (decision 11 b) installed; `ssh <mjolnir
  uuid>.mesh` from mac-dev reaches `127.0.0.1:22` through the bridge BEFORE
  the flip (the runbook's rule 2). Pin: `M8.4`.
- **P8-25 the runbook's Windows section.** Preconditions, the bridge proof,
  the flip (`ListenAddress 127.0.0.1` + `::1`, the firewall rule), the
  dead-man twin — the runbook's §5 shape, not a single timer: a scheduled
  task running as SYSTEM (the edit and the service restart need it) with
  TWO triggers, time T+N and "at startup" (a reboot mid-flip cancels a
  one-shot), both restoring the recorded `sshd_config` and the firewall
  rule and restarting sshd, both consulting a per-generation decision file
  so a verified flip survives a late callback; armed BEFORE the flip (rule
  3) — the gate, rollback (§7's shape), and the session-0 limitation. Pin:
  the runbook text + the transcript of its first run, including one
  deliberate firing of each trigger on a throwaway generation.
  *(Decision 9 as amended 2026-10-15: the rule stays enabled, so the flip
  does not touch it and the dead-man neither records nor restores it.)*
  *(2026-10-15: the dead-man's T+N trigger fired on a throwaway generation on
  mjolnir and reverted it on time (`M8.4`). The startup trigger was not
  fired: the flip it was to precede was ruled out (decision 9 as
  re-amended).)*
- **P8-26 the scanner's Windows leg.** An on-node command over `win-pwsh`
  returning the port's LISTEN rows; classified by the Linux rules; any
  inconclusive leg fails closed; `n/a-windows` retired. Pin: the scanner's
  self-test with injected rows (`open`, `loopback`, `error`).
- **P8-27 the flip, attended.** thor's alias flipped first (decision 10);
  the dead-man armed; the edit; `--expect-loopback` from thor passes with
  mjolnir classified; `win-pwsh` still reaches mjolnir through the mesh;
  the dead-man disarmed. Pin: `M8.4` + the scanner's exit 0 twice.
  *(Descoped 2026-10-15 by operator ruling: no flip on Windows, decision 9
  as re-amended. What ran: the bridge proof (P8-24), thor's alias with the
  mesh `ProxyCommand` (decision 10), the self-test on the seat and one
  throwaway generation; the gate scan runs with mjolnir `expect=open`.)*

*Close texts (2026-10-15, gortyn/8.4 — the Windows TARGET; PR #655 into
`gortyn/phase-8` (merge `a290d7e6`; #655's head `6a2b6fe2`, CI run
38712353309, every lane green); reviewed by `/review medium` (fable, run
38706443530, 7 findings), its delta (opus, run 38709420116, 9 findings, one
MAJOR: D4) and the narrowed round D4 earned (run 38710699159, 9 findings);
the live run on the Branch-bundles build of `a290d7e6` (bundle run
38790278497) after decision 11's signing (epoch 30, grant seq 12); the record
`results/M8.4.jsonl`, the transcript `results/transcripts/M8.4-mjolnir.txt`):*

- **P8-23 — the Windows defaults: MET, with a measured qualification
  (`future/0271`), an inert Windows arm (the known_hosts pair has no Windows
  reader, Q-A) and an unobserved red leg (the wiring pin's, on Windows).**
  `default_ssh_host_keys_dir(windows)` answers
  `C:\ProgramData\ssh` on Windows and `/etc/ssh` elsewhere, and `main.rs`
  wires it as `.unwrap_or_else(|| default_ssh_host_keys_dir(cfg!(windows)))`;
  `operator_known_hosts_sources_for(windows, home)` answers
  `%USERPROFILE%\.ssh\known_hosts` then `C:\ProgramData\ssh\ssh_known_hosts`
  on Windows (an empty home ignored); the `config.rs` and `ssh.rs` doc
  comments say so (`d13b67e0`). Pins, `windows_defaults_tests`: the two
  per-platform tables over `cfg!` passed in, a scrape that the default is
  wired with this build's platform, and a live-arm test. Splices: the
  host-keys table's Windows arm swapped, the wiring's constant forced to
  `false`, the system known_hosts file misnamed, the user file dropped: each
  red. The wrapper forced to `false` stays green on macOS by construction; its
  red leg is the windows lane's live-arm test, NOT observed (the lane ran it
  intact, green). Live (`M8.4` §3): with no `ssh_host_keys_dir`, mjolnir's
  seat read `C:\ProgramData\ssh` and mac-dev pinned its three keys from there,
  byte for byte. Qualification, measured: the inbox OpenSSH install lets only
  SYSTEM and Administrators read the `.pub` files, so the unelevated seat's
  first acceptance carried no keys and the dialer refused ("version-skew", a
  misleading text); a read grant to the seat's account fixed it
  (`future/0271`: the installer grant, a readability check, an honest
  refusal). Finding (review Q-A): the known_hosts pair has no Windows reader
  in this release; its consumers are the successor's. The PRD's
  `C:\ProgramData` literal stands (the first `/review`'s F3, not changed: the
  normative text).
  *(2026-10-16, gortyn/phase-8 code security review W46: the four macOS
  splices re-ran through panoptest's `discriminate` suite at `1430897c`; run
  ids in [`results/M8.x-pins.md` §P8-23](results/M8.x-pins.md#p8-23).
  Deviation: the wrapper splice is not discriminated. Its only red leg,
  `windows_defaults_tests::the_live_known_hosts_sources_are_this_platforms_arm`,
  asserts the Windows pair only on the `windows` lane, so no lane observed
  that pin red and no run id is recorded for it.)*

- **P8-24 — the Windows target: MET, with a stated deviation.** mjolnir's
  seat runs the Branch-bundles build of `a290d7e6`, installed as the seat
  binary by operator ruling (the store's one-way CRLF heal logged at first
  open), with `serve_ssh = true` under `[mesh]`. Decision 11's `ssh-admission`
  record (target mjolnir, dialer mac-dev's seat, subject mjolnir's user) is
  installed at seq 12 (`M8.4` §2): observed on mjolnir, and on mac-dev
  relayed by the coordinator, not observed by the builder; the bridge dial
  below is indirect evidence that mac-dev holds it (review W55). From
  mac-dev, `ssh <mjolnir uuid>.mesh hostname` answered `Mjolnir` through the
  bridge at `127.0.0.1:22`, and the seat logged the stream (3,122 bytes up,
  2,973 down, `clean=false` on a session that worked: recorded, not chased;
  structural under OpenSSH, review W33). Deviation:
  the first dial needed P8-23's read grant. "BEFORE the flip": there was no
  flip (P8-27).

- **P8-25 — the runbook's Windows section: PARTLY MET; what is unproven is
  `future/0272`.**
  Runbook §4b and `tools/gortyn-m24/loopback-sshd-windows.ps1` (Windows
  PowerShell 5.1, ASCII): `status`, `deadman`, `arm`, `verify`, `revert`,
  `callback`, `self-test`; ONE SYSTEM task with a T+N and an at-startup
  trigger; one atomic decision file per generation and an `arming-<G>` claim;
  a protected state root; the durable callback verified before `arm`; `sshd
  -t` bounded in its own process. The flip never touches the firewall rule
  (decision 9 as amended), so the dead-man neither records nor restores it
  (`4cf94993`). Self-test on the seat: 49 checks, OK, at sha256
  `e581011e…c702` under Windows PowerShell 5.1.26100, a tripwire making any
  real effect throw. Splices on mjolnir against the pre-review bytes, in three
  sets, each with a green control: 9 red (the ownership claim, a late and a
  stale callback, a verify after rollback; the live, dead and earlier-boot arm
  owner; the arm disabling the rule, the revert ignoring it). One more stayed
  green at first (a dead owner read as alive): a real hole, fixed, then
  re-spliced red (counted above). The two rule splices are moot since
  `4cf94993` removed the rule handling. Met live (`M8.4` §6): the T+N
  trigger. A throwaway generation armed at the console; its callback fired
  one second after its time and logged `REVERTED` (22:17:58Z), with
  `sshd_config` back to G5's sha256 and the task gone. NOT met:
  - The pin's firing of the startup trigger. It never ran on a box: the flip
    it was to precede was ruled out.
  - A discrimination proof for the review rounds' later changes (the orphan
    sweep, the rule handling's removal). No splice ran at the final bytes;
    their only evidence is the self-test's PASS lines, which name them but do
    not prove they discriminate.
  Both are `future/0272`, owed before any Windows seat flips. Deviations: the
  stealth-off step is withdrawn, measured ineffective (`M8.4` §7; decision 9
  as re-amended); the host-key read grant joined the preconditions (P8-23).
  Sweep: the runbook's edited lines are the classified hits: §4b's, and §6's
  two (`expect=open` in use by the 8.4 runs; no posture fix found on mjolnir).
  *(2026-10-16, gortyn/phase-8 code security review W46: deviation. The
  dead-man's splices above were run by hand on mjolnir under Windows
  PowerShell 5.1 and carry no panoptest run id. Their pin,
  `loopback-sshd-windows.ps1 self-test`, runs in no CI lane and no panoptest
  suite and needs a Windows seat, so these splices are not discriminated off
  Windows; the record above is their only evidence, and the later changes
  stay `future/0272`'s.)*

- **P8-26 — the scanner's Windows leg: MET.** The on-node leg runs `win-pwsh
  --batch` with `hostname` and every `Get-NetTCPConnection -State Listen` row
  filtered to the port in PowerShell, CRLF stripped, any other shape an
  `error`; `n/a-windows` is retired; `expect=open` exempts a seat's exposure
  only (an inconclusive leg still fails, the row keeps its real class)
  (`2d40a9e1`, review fixes after). Self-test 91 checks, OK; 7 splices each
  red at the time (CRLF kept, the filter bypassed, `n/a-windows` back, batch
  mode dropped, the exemption leaking, the exemption skipping an inconclusive
  leg, the cmdlet's `-LocalPort`), the control green. Live (`M8.4` §8): the
  gate from thor exited 0 twice, mjolnir and saga classified `wildcard` with
  external `open` and `expect=open`, thor and odin `closed`/`loopback`.
  *(2026-10-16, gortyn/phase-8 code security review W46: the seven splices,
  re-derived where review W50 rewrote the leg, re-ran at `1430897c` through
  panoptest's `m24-selftests` suite, the scanner's self-test, which is not a
  nextest test and so outside the `discriminate` suite's reach; there a
  VIOLATED verdict naming the scanner's FAIL checks is the red. Each went
  red. The check named for `n/a-windows`'s retirement did not catch its
  return. It is now split, and the new check, which requires the gate to
  name the seat's real class, goes red under that splice; the self-test is
  107 checks. The missing-`--fleet-env` case now runs on the fake `ssh` with
  `--batch` (SV7 on W35). Run ids in
  [`results/M8.x-pins.md` §P8-26](results/M8.x-pins.md#p8-26).)*

- **P8-27 — the flip, attended: DESCOPED by operator ruling (decision 9 as
  re-amended).** What ran: the bridge proof (P8-24); thor's alias with the
  mesh `ProxyCommand` (decision 10), measured, then returned to LAN by the
  operator's naming ruling (`mjolnir` LAN, `mjolnir-mesh` the mesh); the
  self-test on the seat; R1, whose `:22` probe from thor timed out while sshd
  was loopback-only; four measurements that mjolnir never refuses on its LAN
  address (`M8.4` §7); the gate with mjolnir `expect=open`, exit 0 twice. Not
  run: a kept edit, `verify`, `--expect-loopback` with mjolnir `loopback`.
  Sweep of the PRD, classified: decision 9, P8-25, P8-29 (4), the Warrant's
  Windows bullet and decision 10 carry dated pointers; the Thesis, the
  milestone row, the evidence plan's 8.4 line, the data inventory's two 8.4
  rows (still true of the procedure R1 used), the Risks' 8.4 bullet (moot),
  the terminal artifacts and the rejected LAN exception stand for the 8.5
  as-built pass.

**8.5 — the review gate, L3 and the close**

- **P8-28 the security review.** Code-complete, 8.1–8.4's integrated diff,
  Fable; findings dispositioned in `phase-8-code-security-review.md`; no
  critical or major open before any peer is served under a real record.
  Pin: the review file's disposition table names the reviewed head, and
  `M8.5.jsonl`'s L3 head is that head or a descendant carrying only its
  fixes.
- **P8-29 L3 on the real fleet** (`M8.5.jsonl` + `M8.5-real-fleet.md`),
  with the records of decision 11 installed: (1) a mac-dev sandbox at `on`
  signs through `proxenos/agent/1` with the phase-8 key held on mjolnir →
  `grant.allowed` on mjolnir's chain with `peer_device_uuid` = mac-dev's
  and `enforcement_point = ssh_signing`; (2) an
  uncovered destination from the same sandbox → `grant.denied
  no_matching_grant` on mjolnir's chain, no upstream contact; (3) `ssh
  <mac-dev or odin-dev uuid>.mesh` from mjolnir, the door first listing
  the peer's covered keys (decision 11 (c)), the signature made at the
  peer through mjolnir's host pipe door; (4) `ssh <mjolnir uuid>.mesh` from
  mac-dev to the loopback sshd, the scanner gate green; (5) every lane
  green on the accepted head, kinds 60, no new tag. Each criterion names its
  clause; the record pins the head. *(2026-10-15, decision 9 as re-amended:
  clause (4) is `ssh <mjolnir uuid>.mesh` from mac-dev to mjolnir's sshd
  through the bridge, and the scanner gate green with mjolnir
  `expect=open`.)*
- **P8-30 the close.** The next minor; the README entry → CLOSED; the
  versioning table row; CLAUDE.md Status + the `mesh.md` headline (the
  phase's subtree headline moves into `.claude/rules/`, `measure.py
  --claude-md` run); the invariants delta landed; the dated amendment notes
  in the phase-3 and phase-4 PRDs; `future/0082` Resolved, `0154` updated;
  `tools/release/verify-close.sh` exits 0.

*Close texts (2026-10-22, gortyn/8.5 — the review gate, L3 on the real
fleet and the close; PR #733 into `gortyn/phase-8`; evidence
`results/M8.5.jsonl` and `results/M8.5-real-fleet.md`).*

- **P8-28 — the security review: MET, with a stated deviation.**
  `phase-8-code-security-review.md`, against the reviewed head `e00a5240`
  (#657's merge; the review is #659): 59 findings, no critical, 1 major (W1), 17 minor, 41 note; the
  GPT-6 Astra round at `e4ca2608` found 7 more. Fixed by #667 (merged as
  `e4ca2608`, head `466f24ef`, CI run `38875348740`) and #676 (`3ae3318c`,
  head `47dd035a`, CI run `38982931899`); the verdict as built is "no
  critical or major open" (recorded 2026-10-22). Pin: L3's head `8d58fade`
  descends from the reviewed head. Deviation: it carries more than the
  review's fixes. Its last first-parent merge, #713 (2026-10-22 UTC, head
  `d76e21ed`, no review round), merged main `7b9a736c` into the phase with
  one conflict resolved in code (`enable.rs`'s `stale_include_warning`, both
  sides' conditions kept, the Windows moved door left unwarned:
  `owed/phase-8/01`), two test-only adaptations (`956a4e14`, `d76e21ed`) and
  docs. Reviewed 2026-10-22 by operator ruling (one read-only Opus pass over
  those three phase-side hunks): clean. The resolution is the union of both
  sides' intents: phase-8's dropped clause was a no-op on Unix and obsolete
  on Windows since 8.3, and on Windows `dial` passes no current door, so the
  result there is the phase-8 parent's. No test assertion was weakened (the
  only test edit is the helper's added `None`). The scrape anchor and the
  in-custody state dir keep their tests' intent.

- **P8-29 — L3 on the real fleet: MET, with stated deviations
  ([`M8.5-real-fleet.md`](results/M8.5-real-fleet.md)).** 2026-10-22, at
  epoch 31 / grant seq 13 (decision 11's records and their 2026-10-22
  additions, [`M8-fleet-ops.md`](results/M8-fleet-ops.md)). mjolnir moved
  first to the head `8d58fade` (bundle run `39847547447`, its archive
  `f6dad070…` and SHA256SUMS verified on mac-dev and on the box), with
  `serve_agent = true`, the pipe upstream and `ssh_agent_forward_seat` =
  mac-dev; mac-dev served its agent for L3 only (operator ruling
  2026-10-22). Clause 1 for (1)–(4):
  - (1) A mac-dev sandbox at `on` (`--agent-forward` mjolnir) signed with
    the phase-8 key at mjolnir: `grant.allowed{ssh-signing-mjolnir-github-1}`
    on mjolnir's chain, `peer_device_uuid` mac-dev, `enforcement_point =
    ssh_signing`, the served row naming the sandbox (`peer_attested_sandbox_id`);
    GitHub answered the deploy key. Deviation: the key was registered on no
    server, so the first run put no sign request on the wire (OpenSSH asks
    the agent to sign only after the server accepts the key); a read-only
    deploy key on `agent-door-scratch` (operator ruling 2026-10-22), removed
    after.
  - (2) `grant.denied{no_matching_grant}` on mjolnir's chain for a sign
    request bound to odin-dev's host key, outside record (a); the served
    row `outcome = refused` in 1,324 µs, against 3,141 and 4,185 µs for the
    signed requests; the sandbox saw "agent refused operation". Deviations:
    the uncovered destination is odin-dev's sshd holding the phase-8 key as
    `restrict,command="/bin/false"` (operator ruling 2026-10-22, removed
    after), reached over the sandbox's `.mesh` branch once its LAN `:22` was
    refused (odin's sshd is loopback-only); the user `dustin` mismatches
    (a)'s `git` as well.
  - (3) From mjolnir, `ssh <odin-dev uuid>.mesh` through the host pipe door
    (armed by `cap arm-agent-forward`): the door listed only (c)'s key;
    mac-dev wrote `grant.allowed{ssh-signing-mac-dev-odin-dev-from-mjolnir-1}`
    with requester mjolnir and signed; odin-dev admitted mjolnir by (d); the
    command's output arrived. Deviation: the Windows `ssh.exe` never exited
    after the session (`owed/phase-8/04`, a Follow-up by operator ruling
    2026-10-22). *(2026-10-29: found in Win32-OpenSSH's client, with a
    dial part on this path not excluded; promoted to
    [`future/0322`](../../future/0322-windows-ssh-exe-never-exits-when-its-stdout-is-a-pipe.md);
    see P8-20's note.)*
  - (4) `ssh <mjolnir uuid>.mesh` from mac-dev answered `Mjolnir`; the gate
    `--expect-loopback` exited 0 twice, mjolnir `wildcard` with external
    `open` and `expect=open`, thor and odin `closed`/`loopback`. Its first
    three runs exited 1 on thor's DNS record (a stale address;
    [`M8.5-real-fleet.md`](results/M8.5-real-fleet.md):144-146 has both
    readings), which the operator corrected; run 1 also read saga's
    on-node leg as `error`
    and run 2 odin's, once each, both read right in runs 3–5 and untraced
    (`owed/phase-8/06`).
  - (5) Clause 2: every lane green on the accepted head, CI run
    `39909915002` on `ce3f96cb` (#733, 16 lanes); kinds 61 (the "60" above
    is stale), no new tag (the phase's proto change is two appended reason
    strings).

  Deviation (operator ruling 2026-10-22): only mjolnir ran the head.
  mac-dev and odin-dev ran `d519ce7` (gortyn/7.5-close, not an ancestor of
  `8d58fade`), unlike M4.6, which fielded every seat at its head. The live
  claims at the head are mjolnir's roles: the key holder's verdict in (1)
  and (2), the dialer and host door in (3), the bridge target in (4). The
  peers' sides of (1)–(3) ran phase-7's code, so phase-8's platform-neutral
  changes are not live-proven on macOS or Linux by L3; on those roles they
  rest on the every-lane tests (5).

- **P8-30 — the close: MET; `verify-close.sh 0.31.0` runs once the bump
  reaches `main`.** *(2026-10-23, the `0.31.0` bump: PARTLY MET until this
  commit, which ships the bump half below; operator ruling, 2026-10-22.)*
  Shipped in the close sub-PR (#733):
  - the phase-8 entry CLOSING (`0.31.0` at the bump) in
    `docs/prds/gortyn/README.md`, with two as-built corrections to its
    planning text (the Windows FFI `unsafe` in `proxenos-ipc`; mjolnir keeps
    LAN `:22`);
  - `.claude/rules/mesh.md` gains the phase's headline (Windows seats in the
    tenant); `measure.py --claude-md` run; the kind count stays 61;
  - the invariants delta: the ALPN entry's "the seat is Unix" replaced, and
    the Windows upstream's server check added to the key-holding seat's
    bullet; the rest landed at 8.1–8.3 (the host door, `enable
    --identity-agent`, the launch-default bullets, `main.rs`'s module
    comments). The prose sweep (`Unix-only`, `never offers`, `neither dial`,
    `cfg(unix)` across `crates/` and `docs/`) is classified in
    `results/M8.5-real-fleet.md` §The close's sweep;
  - dated amendment notes on gortyn/phase-3 decision 8 and gortyn/phase-4
    decision 13 and its three config-table rows;
  - `future/0082` Resolved at 8.0; `future/0154` keeps both measurements
    and is no longer blocking (the fix deferred, operator ruling
    2026-10-13);
  - the phase-touched record pins: each carries a `Re-verified:` line
    (`48329515`, `d76d8a22`, and the close commit's two for the comment
    edit in `codec.rs`, M4.3 and M4.5).

  Shipped in the `0.31.0` bump commit, after the main refresh (#736):
  `0.31.0`, the phase's one minor bump after phase-7's `0.30.0`, with
  `cargo clean`; the README entry flipped to CLOSED (`0.31.0`) in all four
  places; `docs/versioning.md`'s row; CLAUDE.md's Status naming the close;
  the owed README's Closed line; the changelog. P8-30's pin,
  `tools/release/verify-close.sh 0.31.0` exiting 0, runs once the bump
  reaches `main` (it reads the post-merge CI dispatch's three bundles).

  The close triage (operator rulings, 2026-10-22): `owed/phase-8/04` (the
  Windows `ssh.exe` exit hang) is a Follow-up, fixed by the next gortyn
  phase close; `owed/phase-8/01`, `/02`, `/03` and `/05` are promoted to
  `future/0316`–`0319`; `owed/phase-8/06` (two untraced one-off readings
  of the exposure gate's on-node leg, from the #733 review) is promoted to
  `future/0320`. `release-readiness/owed/t9/05` gains L3's Defender
  detection. Rollback note: mjolnir's seat now refuses the `0.29.0` bundle
  (the store's one-way CRLF heal), and its `ssh_agent_forward_seat` line
  comes out at the seat's next update (operator ruling, 2026-10-22).

  *(2026-10-29, operator rulings: `owed/phase-8/04`'s follow-up is cut and
  the item is promoted to
  [`future/0322`](../../future/0322-windows-ssh-exe-never-exits-when-its-stdout-is-a-pipe.md),
  which carries the upstream Win32-OpenSSH report details. This drops the fix and the
  windows-lane test the close triage promised for it: P8-20's stated
  deviation stands, tracked by the future. See P8-20's note.)*

## Evidence plan

The clause each record earns (`docs/plan-template.md` §Evidence; a record
for a claim the gate already expresses is transcription):
- **8.0 → clause 1** (facts no test can state: the seat's session, the
  agent service, 0082's refusal, 0154's measurement, the before-state).
- **8.1 → clause 1** for the one live probe; **clause 3** for its two
  splices (the unbounded retry, P8-8; the skipped server check, P8-7a)
  observed through the `discriminate` suite; the rig tests are the gate.
- **8.2, 8.3 → clause 1** for the live checks; **clause 3** for the
  splices (the connecting existence check, the Windows arm restored)
  observed through the `discriminate` suite; the table flips are
  gate-expressed — no record.
- **8.4 → clause 1** (the flip and the gate scan, attended). The scanner's
  self-test is NOT gate-expressed: nothing in CI runs it. Since the
  gortyn/phase-8 code security review (W50) it runs in panoptest's
  `m24-selftests` suite, the recorded "did it run"; the Windows dead-man's
  self-test needs PowerShell and is hand-run on a seat.
- **8.5 → clause 1** (L3) + **clause 4** (the grant signing that carries
  decision 11's records — W3's signing 2 or the dedicated one, Q6b — its
  own `M8-fleet-ops.md`, which names W3's record when signing 2 carried
  them).
- A measured correction of a stated fact (the `IdentityAgent` form, the
  existence-check primitive, the busy-pipe behaviour, 0154) classifies every
  prose-sweep hit, dated in this PRD.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| Agent frames to the upstream | ssh-agent requests and answers (identities, sign requests, signatures) | proxd → `\\.\pipe\openssh-ssh-agent` | RAM, per request; never persisted | the request |
| `proxenos/agent/1` streams | the gortyn/phase-4 wire, unchanged | peer ↔ mjolnir over the mesh | never | the stream |
| Host pipe door traffic | ssh-agent messages from the owner's stock `ssh` | `ssh` → `\\.\pipe\<daemon>-agent` → the forwarding door → the peer | never | the connection |
| Grant rows | `grant.allowed` / `grant.denied`, `enforcement_point = ssh_signing`, `peer_device_uuid` set; no new kind (60) | mjolnir's chain | `audit_entries` | permanent (hash chain) |
| `agent.*` rows | the two existing kinds, their reason sets | mjolnir's chain | `audit_entries` | permanent |
| Startup WARNs | the live-requester rows; the door's seat and pipe name | proxd → `proxd.log` | the log | the log's rotation |
| 8.4's edit | `ListenAddress` lines | the operator → `C:\ProgramData\ssh\sshd_config` | the file; the recorded before-state | until rollback |
| The dead-man | the recorded before-state and the restore command | the operator → a scheduled task | the task definition | until disarmed |
| The scanner's output | per-seat external probe + on-node LISTEN rows (the raw `ss`/`nmap`/`Get-NetTCPConnection` lines carry addresses) | thor → the stage dir | raw lines: the stage dir only, deleted on exit; names + class: the evidence transcript | raw: the run; names + class: permanent in git |
| The `IdentityAgent` line | the twin's pipe path, for hosts named `*.mesh` | `enable` → the user's ssh config include | `%USERPROFILE%\.ssh\` (the existing include file) | until `enable --force` regenerates it or the operator removes it |
| 8.0's measurements | 0082's refusal, 0154's sleep/wake lines, the before-state | mjolnir → transcript | `results/transcripts/M8.0-*` | permanent in git |
| The grant records | decision 11's records | the phone → the grant set → every seat | the installed set | until omitted |

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| The phase-8 SSH key: generation | mjolnir, `ssh-keygen` by the operator in the interactive session (8.0 G2) | ed25519 private key, a FILE under `%USERPROFILE%\.ssh\` until `ssh-add` | the operator's account |
| The key file after `ssh-add` | deleted (default: the agent's store is the only copy; the fingerprint is the record) — G2 records the choice; a kept file is passphrase-protected | — | — |
| At rest | the OpenSSH `ssh-agent` service's store in the ADDER's hive: `HKCU\Software\OpenSSH\Agent\Keys` (`HKLM\…` absent), one subkey per key named by its fingerprint — `(default)` the protected private blob, `pub` and `comment` in the clear; the key's ACL is owner SYSTEM, SYSTEM + BUILTIN\Administrators FullControl, no entry for the user (MEASURED 8.0, 2026-10-13; the planning hypothesis was `HKLM`, ACLed to the user's SID) | agent-held; persists across a reboot (OBSERVED 8.0: listed after the operator's 07:18Z restart; unlike a Unix agent) | the service (SYSTEM) on a client's request; a local administrator can read the raw values, so the blob's protection rests on DPAPI, not the ACL. MEASURED 8.0: a seat-shaped task (Interactive, Limited, session 1) AND a key-auth SSH logon (network, elevated, session 0) both list AND sign while the same user is also logged on interactively; an S4U logon and a no-interactive-session case are NOT measured |
| Use | `\\.\pipe\openssh-ssh-agent`, per sign request — ONE machine-wide pipe served by SYSTEM, not per session | a signature out; the key never leaves | any process running as the user's SID that can open the pipe, in ANY session — the OpenSSH model; proxd is one such process and holds nothing |
| proxd | never holds the key; forwards frames; the verdict decides whether a request reaches the pipe | — | — |
| The host pipe door | the daemon pipe's `-agent` twin, SDDL owner + SYSTEM | a listener | the owner's processes (R39's DACL; 0082's clause proves another account is refused) |
| Host keys (8.4) | `C:\ProgramData\ssh\ssh_host_*_key.pub` | PUBLIC halves only, read as first-connect pin material | proxd (read); private halves stay sshd's, unread |
| The grant records | the installed set on every seat | root-signed, verified offline | anyone (public) |
| The successor's factor key | gortyn/phase-7's custody (the Smart Card KSP; Hello per H0) | — | §Deferred |

## Approval surface

**8.0–8.5 change no signed format and no human authorization.** The
records mjolnir needs are the existing `ssh-signing` and `ssh-admission`
shapes; the phone renders its existing ADDED cards with its own petnames;
no runtime prompt exists on Windows in this phase (the tenant never prompts;
the local door answers as a `SelfSeat` with no enrolled factor — the
no-factor verifier behaviour gortyn/phase-6 pinned). What the approver sees
when the records are signed is the gortyn/phase-1 diff: subject, seat,
requesters, key fingerprint chunked, window, no budget. A compromised
composer cannot alter what is signed without altering what the approver
sees, by gortyn/1.1's fix (the rendered fields ARE the binding's fields).
The rows on mjolnir's chain are phone-signed authority spent by a verdict,
as on every seat.

The successor's Windows factors DO change what a human authorizes on
Windows and must answer all four questions then: the sheet in the
interactive session (never session 0); the phone's marker and copy for a
new factor kind (the `GrantDiff.swift` tripwire); the text's source
(proxd's own records, one rendering rule); and the composer question.

**Disclosure.** `changelog.d/` fragments in the build PRs that make each
user-visible change, folded at the close; the release notes state the gate
("fleet source builds; ships in a tagged release only once signing exists"):
- a Windows seat can hold keys for the fleet: `[mesh] serve_agent = true`
  with `ssh_agent_socket = '\\.\pipe\openssh-ssh-agent'` (Added);
- `proxenos-ssh enable --identity-agent` and `ssh_agent_forward_seat` on
  Windows (Added);
- Windows host-key and known_hosts defaults; the loopback-sshd runbook's
  Windows section; the exposure scanner classifies Windows seats (Changed);
- no fragment for the PRD itself (docs-only PR).
Also: the operator docs (the runbook, `tools/selfhost/README.md`'s Windows
seat notes), the invariants delta, the dated notes in the phase-3/4 PRDs.

**Evidence.** §Evidence plan above.

## The invariants delta (drafted 2026-10-12; lands at 8.5, final at close)

Anchors cite bullets by their bold headline (line numbers drift).
- **`.claude/rules/mesh.md` §The HOST agent door:** "The door is the IPC
  socket's SIBLING in the runtime directory (ONE derivation)" gains "on
  Windows, the daemon pipe's `-agent` twin, SDDL-scoped like the host pipe
  (owner + SYSTEM); the same single derivation".
- **`invariants.md` launch-defaults config bullets** for `serve_agent` and
  `ssh_agent_forward_seat`: "Windows ⇒ startup refusal" removed; `ssh_agent_socket`
  "a Unix socket path or a Windows named-pipe path".
- **`invariants.md` ALPN registry, the `proxenos/agent/1` entry** ("set
  only when `serve_agent` is configured AND the seat is Unix with a
  resolvable upstream"): "the seat is Unix" goes; the HCS SANDBOX tier's
  typed refusals stay as written in §Sandboxing (the successor phase). The
  sentence "Windows seats neither dial nor serve the tenant" is the
  gortyn/phase-4 PRD's decision 13, not an invariants bullet — it takes the
  dated amendment note below.
- **CLAUDE.md §Sandboxing, SSH-agent brokering:** unchanged (attribution is
  the listener's on every local tier; the pipe door is a listener).
- **`main.rs`'s three module comments** — `:22-25` "Windows has no agent
  transport (the HCS tier refuses the directive typed)", `:28-31` "which is
  also why a Windows seat never offers the tenant", `:35-39` "Unix because a
  Windows seat never offers the tenant" — → "the HCS SANDBOX tier has no
  agent transport yet (the successor phase); the seat's upstream client and
  host door exist on Windows since gortyn/8.1–8.3"; the serve-site comment
  `:1850-1853` likewise. The close runs `scripts/prose-grep.sh` for
  `Unix-only`, `never offers`, `neither dial` and `cfg(unix)` across
  `crates/` and `docs/` and classifies every hit (§Evidence plan).
- **gortyn/phase-3 decision 8, gortyn/phase-4 decision 13 and its config
  table rows:** dated amendment notes pointing here.
- **`.claude/rules/vm-backends.md` §Windows native sandbox:** unchanged (the
  sandbox door is the successor's).
- **`mesh.md` §The HOST agent door, the `enable --identity-agent` bullet**
  (review Q-2, accepted 2026-10-12): "on Windows the check is existence
  only (no non-connecting owner read exists); the daemon's first-instance
  bind and its startup refusal on a failed twin bind are the compensators;
  a squatter of the twin's name while proxd is down sees the owner's
  `.mesh` sign requests and can answer nothing useful".
- **`invariants.md` §grant plane, the key-holding seat's upstream** (review
  Q-1, ruled 2026-10-12): "on Windows the upstream pipe's SERVER is
  verified before the first frame — `LocalSystem` or the daemon's own SID —
  else `upstream_unavailable`; the `unsafe` lives in `proxenos-ipc`
  (decision 4's server check; decision 14's amendment adds the review's W44
  and W3 calls)".

## Considered alternatives (recorded to avoid re-litigation)

- **AF_UNIX on Windows.** Windows 10 1803+ supports `AF_UNIX` sockets, but
  OpenSSH-for-Windows's agent listens on a named pipe, not a socket, so the
  upstream client would still need a pipe; and tokio's Windows `UnixStream`
  is absent. Rejected: it solves neither place the transport is missing.
- **WSL as the agent host.** Run the key-holding seat inside WSL2 with a
  Unix socket. Rejected: a different seat identity on a different kernel;
  the Windows seat stays keyless; the user's keys live in a VM the OpenSSH
  service does not see.
- **A relay process** (a small bridge translating pipe ↔ socket, like
  `npiperelay`). Rejected: a second binary in the custody chain with no
  verdict, an unattributed hop, and a new install step; the pipe client is
  ~100 lines inside the daemon.
- **Helper-mediated HvSocket for the sandbox door now.** Deferred with the
  HCS door itself (the successor; Q4): the sandbox tier is not this phase's
  goal.
- **Keep the Windows refusals and document the asymmetry** (the Warrant's
  cheapest alternative). Rejected for the three goals; kept for the
  successor's items.
- **Merge `gortyn/phase-8` to `main` twice** (the kickoff's Q1
  alternative). Rejected 2026-10-12: a phase moves `main` once; the
  successor is its own phase.
- **An allowance (`human_in_loop`) for mjolnir at W3.** Rejected 2026-10-12
  by the Warrant: dead until a Windows factor exists; and a standing record
  at W3 serves no one before 8.2/8.4.
- **A LAN firewall exception for thor after the carve-out.** Rejected: the
  listener the gate exists to remove.

## Open for the review (the defaults stand unless ruled)

Ruled 2026-10-12: **Q1** (decision 2) and **Q6** (decision 11, the
Warrant). The rest, with their defaults:
- **Q2** the remote drive after 8.4 → decision 10 (the alias flip first).
- **Q3** `IdentityAgent` with a pipe path → decision 8 (measured; the
  honest fallback).
- **Q4** HvSocket without the helper → the successor measures a direct
  per-VM bind; else helper-mediated (0090 folds there).
- **Q5** saga has no Hyper-V → READ 2026-10-12: saga and mjolnir share the
  same floor (`VirtualMachinePlatform` + `vmcompute`, no `vmms`; saga is
  Home, so the full role cannot be enabled); the successor's HCS live leg
  is mjolnir's (saga's runner token excludes Hyper-V Administrators by
  design and its seat runs in session 0).
- **Q7** H0's branches → decision 13.
- **Q8** the pipe door's name → decision 7.
- **Q6b — RULED 2026-10-12 (the operator, in the coordinator's session:
  "good with Q6b's cheaper option"):** if 8.0 has produced mjolnir's key
  before W3's manifest freeze, decision 11's three records ride W3's
  signing 2; otherwise the dedicated signing within a week of 8.2 + 8.4.
  W3 never waits on this phase. 8.0's G2 is therefore the step that
  unlocks the cheaper path, and the key's fingerprint goes to the
  coordinator the day it exists.
- **Q9** `future/0154` if measured blind → the Warrant: measurement recorded,
  fix deferred; building the safe wrapper in `proxenos-ipc` (S) is the
  question put to the operator beside the default.
- **Q10** the upstream key on Windows → decision 5 (no new key, no silent
  default).
- **Q11** 8.4's Windows defaults → P8-23.
- **Q12** the dead-man on Windows → a Task Scheduler twin (P8-25); "no
  dead-man because the operator is at the console" is rejected as a rule
  change for one platform.
- **Q-1…Q-4** (the Fable design review, round 1 — §Review below), all
  settled 2026-10-12: Q-1 RULED "yes, measure then build" (decision 4,
  P8-7a); Q-2's default accepted (exists-only, stated in the invariants
  delta); Q-3's default (quote the ruling; link R4's runbook after it
  merges); Q-4's default (P8-22 is the local half; the listing is L3's
  criterion 3).

## Codex review focus

- The pipe door's security: `FILE_FLAG_FIRST_PIPE_INSTANCE` on the bind
  (already set, `listener.rs:114-120`; the review confirms the twin takes
  the same path), `PIPE_REJECT_REMOTE_CLIENTS` (tokio's `ServerOptions`
  default; assert it stays), the SDDL (owner + SYSTEM, never the default
  DACL), and `read_named_pipe_client`'s `ImpersonateNamedPipeClient` →
  `RevertToSelf` window — bounded by the `ImpersonationGuard` on every
  exit path including panic (`peer.rs:237-262`, a synchronous fn with no
  `await` inside); the review checks no 8.3 code inserts an `await` there.
- The upstream client AS A CLIENT: the `security_qos_flags` level it grants
  the pipe's server (decision 4: measured; `SECURITY_IDENTIFICATION` is
  tokio's default, the inbox agent may need `SECURITY_IMPERSONATION`) [8.1
  measured: it does not from an interactive logon; ANONYMOUS ruled, decision
  4's note]; who
  can hold the name `\\.\pipe\openssh-ssh-agent` when the service is down
  (any local account) and what proxd does before its first frame (P8-7a,
  the server check — ruled);
  the busy-pipe retry bound; a pipe that answers but never completes a
  frame (no door has a read deadline, on either platform, by decision: the
  SSH-agent brokering invariant's "no idle deadline by decision", the
  reason in `agent.rs`'s module doc; reworded by the gortyn/phase-8 code
  security review, W22); pipe-path parsing
  (`\\.\pipe\` vs `\\?\pipe\`, case, trailing bytes); `refuse_upstream_if_door`'s
  pipe twin (P8-19).
- Session 0 vs the interactive session: what a seat started as S4U sees;
  what `enable` writes when the pipe exists in another session.
- The carve-out: the dead-man's failure modes (task not firing after a
  reboot mid-flip; the restore command's own quoting); the firewall rule's
  profile (Private only today — Public and Domain profiles have no rule, so
  a network reclassification is itself a change of exposure).
- 0082's probe: that the second account's refusal is the DACL's, not a
  missing pipe (the probe must distinguish `ERROR_ACCESS_DENIED` from
  `ERROR_FILE_NOT_FOUND`).

## Risks

- **Pipe busy under bursts.** Several sign requests at once hit one agent
  pipe instance; bounded by decision 4 and measured in the rig. Mitigation:
  the per-request dial is serialized per connection already.
- **OpenSSH-for-Windows quoting.** Measured (decision 8); the honest
  fallback is documented, not silent.
- **Session 0.** The agent pipe is one machine-wide SYSTEM-served name; what
  a seat sees is decided by its SID and its DPAPI context, not its session
  — an S4U logon of the user (no password at logon) may hold the SID and
  still fail DPAPI (HYPOTHESIS). Listing reads only the clear `pub` values,
  so a DPAPI failure would show at SIGN, not at list; 8.0's G2 measured
  listing and signing from the task-spawned process (Interactive, session
  1) and from a network logon (session 0), both at OpenSSH's default level.
  At the level proxd ships (`SECURITY_ANONYMOUS`, decision 4), 8.1 measured
  the Interactive task listing AND signing, and the network logon listing
  but NOT signing at any of the three levels: a proxd started from a network
  logon (e.g. launched over SSH) cannot sign through the agent, and is not a
  supported seat. S4U remains untested. A pre-login seat (run whether logged
  on or not, S4U, a service: the ARSO follow-up) must re-measure the agent
  dial's QoS for its logon type before relying on it; raising the level is a
  one-constant change. mjolnir's seat is Interactive in session 1 (read); saga's is
  S4U in session 0 (serves nothing). The runbook states it.
- **The pipe namespace is flat and world-creatable.** Any local account can
  create `\\.\pipe\openssh-ssh-agent` while the service is down (it is
  Stopped/Disabled on mjolnir today) or `\\.\pipe\proxenos-agent` while
  proxd is down; the daemon's own binds refuse a squatted name (decision
  7), but as a CLIENT proxd would connect to a squatter of the upstream
  name and hand it a token at the measured level (decision 4). Mitigations:
  the service Automatic from boot (G2), the first-instance bind, startup
  refusal, and the server check before the first frame (P8-7a; review Q-1,
  ruled 2026-10-12).
- **8.4 cuts the remote path** (`win-pwsh` is LAN `:22`); decision 10 flips
  the alias first and the console is the rollback. A failed flip strands
  nothing: the dead-man restores.
- **The records' signing is a release dependency.** 8.5 (and so REL-7)
  waits for decision 11's dedicated signing; tied to the December renewal
  it would push the first release to mid-December. Mitigation: the
  coordinator schedules the signing within one week of 8.2 + 8.4 landing
  (one file ceremony, ~20 minutes at the phone); the 8.5 kickoff names the
  date as a HANDOFF SLOT; Q6b (ruled) takes the W3 fold-in when 8.0 has the
  key by the manifest freeze.
- **Defender on mjolnir** (no exclusions; tamper protection on): fresh test
  binaries pay saga's measured first-launch cost; 8.0 decides.
- **`main.rs` overlap** with gortyn/phase-7 and T9: small; merges, never
  rebases.
- **The successor's vocabulary pressure**: nothing here appends a factor
  value; the tripwire holds.
- **Inference seat.** mjolnir is also the fleet's `qwen3.8-flash-next-llamacpp`
  seat; 8.0's sleep measurement and 8.4's flip are scheduled in windows the
  coordinator reserves.

## Deferred (named)

The **successor phase after gortyn/phase-8** (after the first public
release; the planning design's "8.5–8.7", now unnumbered until planned),
each item with its own security review:
- **The HCS sandbox agent door**: a per-VM `HvSocketListener` on
  `service_guid_for_port(52007)` into the shared door driver via
  `Connection::from_owned_hvsocket`; the typed refusals
  (`agent_socket_refused_by_platform`, `WINDOWS_AGENT_SOCKET_REFUSAL`)
  become a four-way admit table; a direct per-user bind measured first,
  helper-mediated otherwise; fold `future/0090` (`HelperClient::call`'s
  timeout).
- **The `.mesh` lift** for the HCS tier (`registry_impl.rs:201-226`), on
  8.3's dial.
- **Windows factors**: `approval::{enrollment,runner,sheet}` on Windows
  (owner-SID + DACL checks → `proxenos-ipc`); YubiKey through the Smart
  Card KSP on gortyn/phase-7's `proxenos-factor` (`winscard`); the H0 spike
  on mjolnir (WinRT `KeyCredentialManager` is reported RSA-only; the
  Passport KSP's ECDSA_P256 behind a gesture unverified) → `windows_hello`
  / `hello_user_verified` only on P-256 r‖s over caller bytes; RSA-only →
  its own phase; the sheet in the interactive session; the phone marker.
- `future/0032`'s native-Windows spectrum: untouched.
- `future/0154`'s fix, if 8.0 measures the detector blind (the Warrant).
- A Windows `selfhost` path (today the Windows seat is hand-built,
  `tools/fleet/test-mesh.md`): release-engineering, not this phase.

The honest close line to carry: a Windows seat holds and serves keys and is
a mesh target; its sandboxes still have no agent door and no `.mesh`; no
human approves at a Windows seat.

## Size and sessions

Bottom-up from the anchors (a hypothesis; gortyn/phase-5 measured 2–3× its
estimate on production code and 3× on tests):

| Milestone | `crates/` prod | `crates/` test | docs / tools |
|---|---|---|---|
| 8.1 | ~250–350 (the split, the enum, the retry, the parse) + ~60–100 (the server check, P8-7a) | ~300–450 (the rig, the tables) | ~60 |
| 8.2 | ~40–80 | ~100–150 (retargeted pins, a Windows daemon test) | ~40 |
| 8.3 | ~250–400 (the twin, the bind, `enable`'s Windows path) | ~300–400 | ~80 |
| 8.4 | ~80–120 (defaults, the known_hosts pair) | ~80–120 | runbook ~250, scanner ~100 |
| 8.5 | 0 | 0 | review record, L3 record, close texts ~600 |

~6 builder sessions: 8.0 attended (½ day, mjolnir); 8.1, 8.2, 8.3 one
each (Opus 5.5, saga the lane, one mjolnir check each, remote); 8.4
attended (the flip); 8.5 attended (the records' signing, L3). Plus the Fable
security review and this PRD's design review. Waves per the umbrella: 8.0
→ 8.1 (wave 2); 8.2 + 8.4's docs (wave 3); 8.3 → the review (wave 4); the
dedicated signing within a week of 8.2 + 8.4 (or W3's signing 2, Q6b);
8.5 right after it. The schedule is bounded by the build, never by the
December renewal.

## Terminal artifacts

- **8.0:** `M8.0.jsonl` + `transcripts/M8.0-*` (nextest, the agent service
  and the key's fingerprint, 0082's refusal, 0154's measurement, the
  before-state); `future/0082` → Resolved, `future/0154` updated.
- **8.1:** the split `agent` module; `Upstream`; the rig; `M8.1.jsonl`.
- **8.2:** the table flip; `mesh_agent` on Windows; `M8.2.jsonl`.
- **8.3:** the pipe door; `enable`'s Windows path; the measured form;
  `M8.3.jsonl`.
- **8.4:** the Windows defaults; the runbook's Windows section + the
  dead-man twin; the scanner's leg; `M8.4.jsonl`.
- **8.5:** `phase-8-code-security-review.md`; the fleet-ops record of the
  signing that carries the records; `M8.5.jsonl` + `M8.5-real-fleet.md`;
  the invariants delta; the close texts; the next minor; the README →
  CLOSED.

## Review

*The Fable design review (rounds to CLEAR), the operator's rulings on what
it leaves open, and the operator's Codex rounds. Recorded here as they run,
in the gortyn/phase-6 PRD's shape.*

### Fable design review, round 1 — 2026-10-12 (against the uncommitted working tree after f69aa800+1)

**Verdict: NOT CLEAR** — one item for the operator before the 8.1 kickoff
(Q-1); 15 findings fixed in place; three further questions carry defaults.
Every code anchor was read at `d3fedc74` (the working tree's code is byte-
identical to it): `main.rs` `:22-45`, `:67-68`, `:157`, `:170`, `:224-236`,
`:1764-1767`, `:1854-1871`, `:2430-2443`; `agent.rs` `:95-107`, `:819-841`,
`:848`, `:859-872`, `:1256`; `config.rs` `:238-242`, `:376-405`, `:429-450`,
`:1473`; `enable.rs` `:315-324`, `:499-513`; `proxenos-ssh/main.rs:195`;
`listener.rs` `:528`, `:781`; `peer.rs:208`; `connection.rs:244`;
`service.rs:21`; `hvsocket.rs:87`; `proxenos-sandbox/agent.rs:26`;
`registry_impl.rs:192-226`; `codec.rs:520`; `scan-ssh-exposure.sh:285`;
`Cargo.toml:89`; `self-hosted-ci-runner-windows.md:15-19`; the four
`future/` notes; `results/M4.5.jsonl`; `compose-29.sh`;
`win-custody-probe.ps1`; `GrantDiff.swift`; the runbook's §5/§7/§9; the
README edits in both tracks. All TRUE as cited except where a finding
below says otherwise. The template's seven blocks are present; every
inventory row has a retention; the approval-surface reasoning (no signed
format and no human authorization changes; the successor answers the four
questions) is sound. No append-only set, wire tag, audit kind (60), IPC
error code (8) or seccomp line moves; the host pipe door's authority claim
matches `mesh.md` §The HOST agent door word for word.

**Fixed in place (F-n):**

1. **F-1, major** — the key-holding seat has its OWN upstream dial,
   `mesh_agent.rs:789-823` (`UnixStream::connect(&inner.upstream)`), which
   decision 4 and P8-7 never named; 8.2 cannot compile `mesh_agent` on
   Windows without it. → Decision 4, P8-7, P8-13 name both `round_trip`s
   and keep the slot-before-dial order.
2. **F-2, major** — the Codex-focus bullet "`SECURITY_IDENTIFICATION` only
   — the daemon must not be impersonable" described the daemon as a
   SERVER, which `peer.rs:266-270` already bounds; the open question is the
   daemon as a CLIENT: tokio's `ClientOptions` defaults to
   `SECURITY_IDENTIFICATION`, and the inbox agent impersonates its client
   to resolve per-SID keys and DPAPI, so the level is a MEASUREMENT. →
   Decision 4, P8-7, §Codex review focus; the consequence is Q-1.
3. **F-3, minor** — decision 5 said OpenSSH-for-Windows SETS `SSH_AUTH_SOCK`
   to the pipe; `ssh.exe` falls back to it internally and sets nothing. →
   Labelled a hypothesis G2 reads; the operator's line is the expected
   path either way.
4. **F-4, minor** — decision 7: the first-instance flag is already set
   (`listener.rs:114-120`); a failed twin bind must REFUSE STARTUP (the
   Unix `AddrInUse` rule, `host_door.rs:474-480`); the daemon pipe's name
   is not SID-namespaced (`listener.rs:808-823`) so the twin inherits that
   coexistence residual; the N12 create-time hook has nothing to warn on
   Windows (no bind can name a pipe) — the list entry serves the
   enumeration test. → Decision 7, P8-17, P8-18.
5. **F-5, major** — decision 8's `WaitNamedPipeW` "timeout 0" is
   `NMPWAIT_USE_DEFAULT_WAIT` (the server's default), not "no wait"
   (`NMPWAIT_NOWAIT` = 1); both FFI candidates need `unsafe`, which
   `proxenos-ssh` may not hold (CLAUDE.md: four crates), so they need a
   `proxenos-ipc` wrapper; and the check can establish only EXISTENCE
   without a handle — the Unix owner-and-mode half has no non-connecting
   twin. → Decision 8 names `std::fs::read_dir(r"\\.\pipe\")` as the
   safe default candidate, the FFI fallbacks' home, and the degradation;
   P8-20; Q-2.
6. **F-6, minor** — "a `PeerSeat` requester" names nothing in the tree:
   the grant plane's type is `Requester::Peer` (`verify.rs:25-33`) and the
   rows carry `peer_device_uuid` + `enforcement_point = ssh_signing`
   (`audit_events.proto:856-858`). → P8-15, P8-29, the inventory.
7. **F-7, minor** — the invariants delta attributed "Windows seats neither
   dial nor serve the tenant" to `invariants.md` §grant plane; that
   sentence is the gortyn/phase-4 PRD's decision 13. The invariants text is
   the ALPN registry's `proxenos/agent/1` entry ("AND the seat is Unix")
   plus the two launch-defaults bullets; `main.rs` carries the claim in
   three module comments (`:22-25`, `:28-31`, `:35-39`) and the serve
   site (`:1850-1853`), not one. → The delta; a committed
   `prose-grep.sh` sweep at the close.
8. **F-8, minor** — `refuse_upstream_if_door` (`config.rs`, dead code on
   Windows) has no pipe twin: an `ssh_agent_socket` naming the door's own
   pipe would loop. → P8-19.
9. **F-9, major** — P8-25's dead-man was a single one-shot task; the
   runbook's §5 arms TWO revert paths (a reboot mid-flip cancels a timer)
   under a per-generation decision file, and the edit needs SYSTEM. → P8-25
   (two triggers, SYSTEM, the decision file; the pin fires each trigger).
10. **F-10, nit** — P8-28 had no pin. → The review head ↔ L3 head rule.
11. **F-11, minor** — the scanner row stored raw address lines "permanent
    in git"; the script deletes them on exit and keeps names + class. The
    `IdentityAgent` line `enable` writes was no stream. → Two rows.
12. **F-12, minor** — custody: the agent pipe is ONE machine-wide
    SYSTEM-served name, so "who can reach" is the SID (any session), not
    "the user's session"; the at-rest hypothesis is `HKLM\…\Agent\Keys`
    DPAPI-protected under the impersonated client and persists across
    reboots; the generated key FILE before/after `ssh-add` was no row. →
    The custody table, §Additivity, §Risks (the session-0 mechanism is the
    DPAPI context, G2 measures).
13. **F-13, minor** — the branch model lacked the template's two hard
    session rules (records only on a lane-accepted head; kickoffs from
    the old session with handoff slots). → §Milestones.
14. **F-14, nit** — "the re-root runbook's §7 step 2" has no path and is
    not the phase-1 transition runbook's §7; it is R4's W3 document, not
    on `main` at `d3fedc74`. → Named as such; Q-3.
15. **F-15, minor** — the flat, world-creatable pipe namespace was no
    risk. → §Risks.

**For the operator (Q-n; the default stands unless ruled):**

- **Q-1 (BLOCKING for the 8.1 kickoff) — the upstream pipe's server check.**
  Any local account can create `\\.\pipe\openssh-ssh-agent` while the
  service is down (it is Stopped/Disabled on mjolnir today); proxd, as the
  client, would connect and grant that server its token at decision 4's
  measured level — if the inbox agent needs `SECURITY_IMPERSONATION` to
  serve keys, that is the operator's impersonation token. The Unix side
  does no owner check on `ssh_agent_socket` either, but a
  `$XDG_RUNTIME_DIR` socket sits behind a 0700 directory; the pipe
  namespace has no floor. *Recommended default:* 8.1 verifies the server
  before the first frame — after `open`, `GetNamedPipeServerProcessId` →
  that process's token user (or the pipe object's owner via
  `GetSecurityInfo` on the client handle; measured which NPFS answers) ∈
  {`LocalSystem`, this daemon's SID}; anything else is
  `upstream_unavailable` plus a WARN naming the owner — the same shape as
  the Unix door's "live peer at this path" warning. *Trade:* ~60–100
  lines and ONE `// SAFETY:` block in `proxenos-ipc` (an allowed crate),
  which amends the thesis line to "no new `unsafe` outside `proxenos-ipc`";
  against accepting the residual (service Automatic from boot, first-
  instance semantics on the agent's own name, the WARN at startup) with
  the stakes at DoS + destination disclosure if identification level
  suffices, and at the operator's token if it does not. The measurement
  comes first (G2/8.1); the ruling decides whether 8.1's scope carries the
  check or 0154-style defers it with the measured fact.
- **Q-2 — `enable --identity-agent` on Windows is exists-only.** Without
  a handle the check cannot read the pipe's owner, so "the same standard"
  (`lstat`'s owner + mode) has no non-connecting Windows twin.
  *Recommended default:* accept and SAY so — the invariants delta carries
  "on Windows the check is existence only; the daemon's first-instance
  bind and startup refusal are the compensators; a squatter of the twin's
  name while proxd is down sees the owner's `.mesh` sign requests and can
  answer nothing useful". *Alternative:* `enable` asks the running daemon
  over IPC — rejected by the Unix rule's own lesson (R1: a config or
  daemon read fails open before a restart) unless the operator wants a
  Windows-only exception.
- **Q-3 — name the W3 re-root runbook.** The PRD cites its §7 step 2 but
  the document is R4's and not on `main`; the docs PR that lands this PRD
  should link the file once it merges, or the line should quote the
  ruling without a section number. *Default:* quote the ruling; add the
  link at the first revision after R4 merges.
- **Q-4 — the records' signing against 8.3's live check.** P8-22 ("lists
  the peer's covered keys") needs decision 11 (c) installed, but the
  dedicated signing is scheduled "within a week of 8.2 + 8.4 landing" —
  wave 3 — and 8.3 is wave 4, so the order is unpinned. *Recommended
  default:* P8-22's live clause is the LOCAL half only (the door lists
  through to the peer's `no_matching_grant`, an uncovered request puts
  zero frames on the wire — neither needs a record) and the covered-keys
  listing moves to L3's criterion (3), where the records exist by
  construction; the signing's date stays a handoff slot in the 8.5
  kickoff. *Alternative:* pin the signing before 8.3's live check (one
  more date the coordinator owns).

**Not changed, noted:** the `.mesh` lift, the HCS door and the Windows
factors stay the successor's (Q1/Q6 are rulings; nothing here re-opens
them); the thesis's "no new `unsafe`" stands pending Q-1; 8.0's Defender
decision is the operator's; the `windows_hello` / H0 text is untouched.

### The operator's rulings — 2026-10-12 (round 1)

- **Q-1 RULED: "Yes, measure then build."** 8.1 measures the impersonation
  level the inbox agent needs and ships the server check regardless
  (decision 4 amended; P8-7a added; the thesis and decision 14 now read
  "no new `unsafe` outside `proxenos-ipc`").
- **Q-2 default accepted:** exists-only on Windows, stated with its
  compensators in §The invariants delta.
- **Q-3 default:** the ruling is quoted; R4's runbook is linked at the
  first revision after it merges.
- **Q-4 default accepted:** P8-22 is the local half; the covered-keys
  listing is L3's criterion (3).
- **Q6b RULED** (in the coordinator's session, ~03:35 PDT): the fold-in at
  W3 if 8.0 has the key by the manifest freeze; else the dedicated signing.

Verdict after the rulings: pending round 2 (the delta pass over the
round-1 fixes and these edits).

### Fable design review, round 2 — 2026-10-12 (the delta: the round-1 fixes and the operator's rulings, against HEAD)

**Verdict: CLEAR.** Scope: (1) each round-1 fix F-1..F-15 against the
text — all fifteen landed as the round-1 record describes and read
consistently; (2) the rulings' application — decision 4, P8-7a, decision
14, the thesis line, the two new invariants-delta bullets, P8-22 against
P8-29's criterion (3), Q6b in §Open and the umbrella's §T6 — each present
and consistent, and the delta's two targets exist (`mesh.md` §The HOST
agent door's `enable --identity-agent` bullet; the `invariants.md` §grant
plane key-holding bullet's upstream paragraph, "the key record gates the
upstream"); (3) an end-to-end read. The round-1 fixes' anchors not in the
round-1 read list were read at `d3fedc74`: `mesh_agent.rs:789-823`,
`peer.rs:237-262` + `:266-270`, `listener.rs:114-120` + `:803` +
`:808-823`, `agent/host_door.rs:474-480`, `tests/integration/host_door_e2e.rs:121-129`,
`verify.rs:25-33`, `audit_events.proto:856-858`, `enable.rs:509`,
`config.rs:376-379`, `main.rs:1870-1871` — all TRUE as cited (the two
`host_door*` files sit under `agent/` and `tests/integration/`; the bare
names are kept, as the round-1 record used them). What the rulings left
behind were pre-ruling phrasings in places the rulings commit did not
touch, one pin that could not be observed as written, and two umbrella
lines outside §T6 — fixed in place:

1. **D-1** — the Status header's Q6 line still read "none at W3" with no
   fold-in; it now says "none REQUIRED" and names Q6b.
2. **D-2** — the Warrant's chosen alternative still read "nothing for
   mjolnir on W3's signing 2", contradicting Q6b; now: W3 never WAITS, the
   records ride signing 2 iff the key exists by the freeze, else the
   dedicated signing. Its runbook line reads "none required at W3".
3. **D-3** — decision 7's "no new `unsafe` anywhere" contradicted decision
   4/14 after Q-1; now "no new `unsafe` for the door".
4. **D-4** — decision 11's headline ("ride the first grant signing after
   8.2/8.4 — none at W3") and its tail ("Option for the operator (Q6b)")
   predated the ruling; both now state Q6b as RULED, and the headline no
   longer fixes the carrier after 8.2/8.4.
5. **D-5** — §Additivity's `unsafe` row said "none" for this phase; now the
   one `proxenos-ipc` block.
6. **D-6** — the milestone table: 8.1's scope did not name the server
   check (P8-7a sits inside its P8-6…P8-11 range); 8.3's live column still
   said "stock `ssh` lists keys through the door", the pre-Q-4 P8-22; both
   aligned.
7. **D-7** — P8-7a's third pin was not observable as written: a counting
   server the rig runs is the test's OWN SID, which the check ADMITS, so
   "no frame reached the squatter" could never go red. The pin now says
   how: the dial takes its admitted set as a value and the rig hands it one
   that excludes its own SID; the splice that skips the check turns the
   zero-frame assertion red.
8. **D-8** — the evidence plan put 8.1's unbounded-retry splice under
   8.2/8.3 and had no clause for the new P8-7a splice; 8.1 now carries
   clause 3 for both. 8.5's clause 4 named only the dedicated signing; it
   now names either carrier (Q6b).
9. **D-9** — §Codex review focus cited "(Q-1)" as open; now P8-7a, ruled.
10. **D-10** — §Risks: the pipe-namespace bullet ended "the owner check …
    is the question" and the signing bullet said "Q6b keeps the fold-in
    open"; both now state the rulings.
11. **D-11** — §Size: 8.1's prod estimate gains Q-1's own ~60–100 lines;
    the waves line names W3's signing 2 as the alternative carrier.
12. **D-12** — the umbrella README, OUTSIDE §T6 (§The re-root, and the
    W3 session's "Signing 2" line), still said signing 2 "carries the
    gortyn/phase-8 key-holding allowance" — an allowance decision 11
    rejects and a certainty Q6/Q6b make conditional; both lines now say
    "standing records, iff 8.0 has the key by the manifest freeze".

**Notes (no action):**
- **N-1** — P8-7a offers `GetNamedPipeServerProcessId` → the process's
  token user as one of two candidates; `peer.rs:264` records why the
  daemon's OWN attribution avoids a PID → `OpenProcess` → token walk (PID
  reuse). 8.1's measurement of "which NPFS answers for a client handle"
  should weigh the handle-owner candidate for the same reason; the PRD
  already leaves the choice to the measurement.
- **N-2** — the Status header says "two standing records" (mjolnir's (a)
  and (b)) while §Open's Q6b says "decision 11's three records" ((c) is a
  requester added to a mac-dev record); not a contradiction — (c) rides
  the same signing — left as is.
- **N-3** — the round-1 record's "the thesis's 'no new `unsafe`' stands
  pending Q-1" is the dated round-1 text and stays; the thesis itself is
  amended.
- **N-4** — the "Verdict after the rulings: pending round 2" line above is
  the rulings' dated record; this section is the round it awaited.

## References

- `.claude/kickoff-rr-phase8-prd.md` (the S0 kickoff; gitignored);
  `.claude/plan-release-readiness-2026-10-06.md` §T6.
- [release-readiness PRD](../release-readiness/README.md): §Tracks (T6),
  REL-7, §Rulings taken 2026-10-05, §Defaults (Windows Hello), §T6, §Session
  plan, Appendix B.
- [gortyn README](README.md) §Candidate later phases (the entry this PRD
  replaces); the [phase-3 PRD](phase-3-ssh-agent-brokering.md) decision 8;
  the [phase-4 PRD](phase-4-mesh-agent-forwarding.md) decision 13 and
  `results/M4.5.jsonl`; the [phase-6 PRD](phase-6-touch-approval.md)
  §Additivity; the [loopback-sshd runbook](phase-2-loopback-sshd-runbook.md).
- [ADR 0034](../../decisions/0034-runtime-human-approval.md) decisions 2, 3,
  6, 8, 9, 10; `docs/future/` 0154, 0082, 0090, 0032.
- `.claude/rules/mesh.md`, `.claude/rules/vm-backends.md`;
  `docs/architecture/invariants.md`; `docs/plan-template.md`.
- Code anchors (at `d3fedc74`): `crates/proxenos-daemon/src/main.rs:22-45`,
  `:67-68`, `:157`, `:170`, `:1764-1767`, `:1854-1871`, `:2430-2443`;
  `agent.rs:95-107`, `:819-841`, `:859-870`; `config.rs:238-242`, `:376-405`,
  `:429-450`, `:1473`; `crates/proxenos-ssh/src/enable.rs:315-324`, `:499-513`;
  `crates/proxenos-ssh/src/main.rs:195`; `crates/proxenos-ipc/src/listener.rs:528`,
  `:781`; `peer.rs:208`; `connection.rs:244`; `crates/proxenos-hcs/src/service.rs:21`,
  `hvsocket.rs:87`; `crates/proxenos-sandbox/src/agent.rs:26`,
  `registry_impl.rs:192-226`, `codec.rs:520`; `tools/fleet/scan-ssh-exposure.sh:285`,
  `tools/fleet/win-pwsh`; `docs/build/self-hosted-ci-runner-windows.md:15-19`.
