# Repo-wide correctness hardening — PRD

> **Status:** **CLOSED at `0.24.1`** (2026-08-19). Authored 2026-08-01 from an
> adversarial audit run on `byzantion/phase-10`; executed against `0.24.0` after
> a full re-verification sweep. Eight PRs, one patch bump — seven authored off
> `main` and then integrated into the close branch (#235), so `main` takes the
> batch as a single reviewed merge rather than seven. One `> **SHIPPED in #N**`
> stamp sits under each milestone heading below, naming that milestone's PR and
> its own deferrals. **Deferred, named (honest-close):** R23's durable half; N6;
> M12's second-local-account acceptance clause (`docs/future/0082`); and the
> eight `docs/future` entries `0077`–`0085` this effort opened. The
> as-built close is the "Close — as built" section at the end of this file;
> **read that first, then the milestone bodies below as the audit narrative that
> produced them.** The milestone text is deliberately NOT rewritten in place —
> it is the record of what was found, and several of its claims were corrected
> by execution rather than by editing. Every correction is named in the close.
> **Scope note:** defects OUTSIDE the phase-10 delta. Phase-10's own findings are
> a separate worklist that folds into that branch.
> **Related:** [architecture/invariants.md](../architecture/invariants.md),
> [decisions/0026](../decisions/0026-writable-host-mounts-across-vm-tiers.md),
> [decisions/0027](../decisions/0027-9p-symlink-creation-containment.md),
> [decisions/0012](../decisions/0012-zero-knowledge-boundary.md),
> [decisions/0011](../decisions/0011-device-cert-format-and-trust-chain.md),
> [release-engineering-followups.md](../release-engineering-followups.md)

## Provenance

33 independent finder lenses over the tree (15 scoped to the phase-10 delta, 18
sweeping the rest), each finding then handed to a separate adversarial refuter
instructed to kill it. 121 raw findings, 121 verdicts; this PRD carries the
repo-wide subset (66 findings — 57 confirmed, 9 refuted).

The tree was clean going in: `cargo clippy -D warnings` green on the workspace,
the mesh-feature crates, and `ee/`; all test lanes passing (ipc 20, mesh 75,
agora 65, daemon 91, ee 91). Nothing here is a lint or a failing test. Several
items are *actively pinned in the wrong shape* by existing tests, which is called
out where it applies — those tests must change alongside the code, and the
changed test is the regression evidence.

Explicitly **not** in scope: release-engineering items (they have their own
checklist), documented deferrals in `docs/future/`, missing features, and style.

### Verification is COMPLETE — and it moved a lot

The first run died on the session limit with 55 refuters unrun. A resume
(`resumeFromRunId`, finders replayed from cache) closed the gap: **154 agents,
154 completed, 0 errors — 121 findings, 121 verdicts.**

| Bucket | Confirmed | Refuted |
|---|---|---|
| phase-10 (the separate worklist) | 47 | 8 |
| **repo-wide (this PRD)** | **57** | **9** |

Verification was worth its cost. In this bucket it **killed three of the
headline findings this PRD was originally built around** and corrected the
severity of most of the rest downward:

- the ADR-0027 **symlink-containment bypass** — refuted (was M1's second item);
- **ceremony v3 cross-member key-slot unification** — refuted (was M13, a whole
  milestone);
- the **UDS socket-steal** — refuted (was M12's lead item).

Severity corrections, all downward: the two redirect findings and the Windows
pipe descriptor high→medium; the empty-`ports` lattice high→medium; the NaN
scorer high→medium; the mesh serve panic high→**low** (the panic is confirmed by
execution, but the "persistent per-peer serving outage" blast radius was not
upheld); the llama.cpp path leak medium→low.

Net: **1 critical, 6 high** survive in this bucket, and the ordering below is
rewritten to match. The largest high-severity cluster is now M6 (lifecycle),
not the credential-egress work this PRD originally led with.

**A process lesson worth recording.** The socket-steal finding was refuted
because it is already tracked as
[`docs/future/0020-stale-socket-steal-liveness.md`](../future/0020-stale-socket-steal-liveness.md)
— `Status: Open`, `Severity: low`, `Blocking: Not blocking`, indexed in the
lint-enforced tracker. The finder asserted no deferral existed and that claim was
not checked before it reached this document. **Grep `docs/future/` for any
finding before acting on it**; the tracker exists precisely so this does not
happen twice.

One caveat on the verdicts: the safety classifier was unavailable when reviewing
the `r-audit` and `r-creds` refuters, so those warrant an extra look. Across both
runs seven agents wrote into the tree despite read-only instructions; everything
was captured, run where it was evidence, and reverted (`git status` clean, fmt
clean, tests green).

## Decision

Fix the defects below. They are ordinary bug fixes against existing normative
text — in almost every case the doc is right and the code is wrong, and the fix
is to make the code match. Three items are genuine spec ambiguities and are
flagged as **decide first**; they must not be "fixed" by picking the convenient
side.

**No new dependencies.** No new IPC tag, no new audit kind, no migration, no new
capability. One item touches `third_party/p9` and one `third_party/arcbox-vz`,
both already vendored via `[patch.crates-io]` — existing patch surfaces, so
neither is a new divergence.

Normative specs touched: `invariants.md` (the p9/landlock fail-closed claim, the
llama.cpp `model_variant_id` rule, the endpoint byte-for-byte pass-through claim,
the Windows "pipe ACL is the access boundary" claim), `IdentityStore`'s
`uid_or_sid` contract (see M12), and
`docs/prds/v1.0/phase-3-network-policy.md` (self-inconsistent on empty `ports` —
see M4). ADR 0027 is **no longer** touched: its symlink-containment claim was the
refuted finding.

### Data inventory — no new data stream

This change collects, stores and transmits nothing new. Two items *remove*
unintended existing flows; they are listed because the flow exists today, not
because the fix creates one.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Anthropic API key on a followed redirect (**removed by M2**) | plaintext `sk-ant-api…` in an `x-api-key` header | daemon → configured backend host → **any host that backend redirects to** | nowhere on our side; unbounded at the third party | today: re-sent once per reconcile pass (30 s default) and once per dispatch, indefinitely. Ended by M2. |
| Prompt body on a 307/308 redirect (**removed by M2**) | full inference request body | daemon → backend → redirect target | nowhere on our side | today: per request. Ended by M2. |
| `model_variant_id` carrying a host filesystem path (**removed by M9**) | Windows username + model directory layout | pools table → endpoint `/v1/models` → app → **every mesh peer** via `cross_node_view` | `pools` table, durable | today: until the pool is removed by a probe. Ended by M9 (basename only); existing rows need a re-probe to be rewritten. |

### Custody table — credential custody is in scope (M2, M2b)

Covers the resolved backend secret on the paths M2 changes and M2b repairs.
Nothing about custody *changes* — the table records where the material is today
and which step each milestone closes. (The mesh key-slot rows are retained for
context even though M13 was refuted: the two seeds really do share an encoding,
which is why the confusion was plausible enough to file.)

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| At rest | OS keyring (`PRODUCTION_SERVICE`) | encrypted by the platform store | the daemon's user |
| Resolution | `Broker::resolve_for_daemon` cache | `Zeroizing` heap buffer | daemon process only |
| Adapter / dispatch borrow | `Option<&Secret>` borrow | plaintext in process memory, redacted `Debug` | daemon process only |
| On the wire to the configured backend | `x-api-key` / `Authorization` header | plaintext over TLS | the operator-configured backend host |
| **On the wire after a redirect (today)** | same header, replayed | plaintext over TLS | **any host the backend names** — this is the step M2 removes |
| Audit | `credential.resolved` | consumer + backend id only, never the secret | anyone with audit read |
| Mesh transport seed (context) | `<state_dir>/mesh/*.key`, 0600 (owner-only DACL on Windows) | 64 hex chars = a 32-byte Ed25519 seed | the seat's own user |
| Mesh capability seed (context) | `<state_dir>/mesh/capability.key`, 0600 | same encoding — which is why one can be fed to the other's constructor | the seat's own user |
| Mesh root (unchanged) | iPhone Secure Enclave | hardware-held, non-extractable | the operator's phone, under biometric/passcode |

### Disclosure

**Disclosure:** changelog entry at the release that carries M1 and M2, and a
security advisory for M1 (`fc_shares` fail-open) and M2 (credential replay across
redirect) if either ships after the first public release. M1 changes behaviour
for operators on a Landlock-less ≥5.19 kernel: writable binds that are served
today will start being **refused at create**, which is the documented intent but
is user-visible — it needs a release note naming the kernel condition and the
`proxenos-doctor` check. M4 may widen or narrow existing operator-issued
NetworkPolicy grants depending on which side of the ambiguity is chosen; whichever
is picked gets its own release note. M12's Windows half changes who may open the
host pipe and begins recording a real SID — a behaviour change on that platform,
and an advisory alongside M1/M2. Everything else is invisible to users.

---

## M1 — the 9p filesystem boundary fails open

> **SHIPPED in #229** (Group A). The create-time predicate now asks the LSM
> instead of parsing a kernel version, and the serving thread closes the
> connection rather than serving unconfined; R3 bounds the fid table on **both**
> insert paths, with the `RLIMIT_NOFILE` budget that makes the ceiling mean
> anything. As found, not as written here: **four** fail-open arms and an ABI
> floor of **v1 (5.13)**. Honest gap: the positive case cannot be proven
> end-to-end on a Landlock-less host, because a real guest mount needs a share
> the daemon now refuses to serve there — the four-cell LSM matrix is the
> substitute.

The p9 server is the *sole* filesystem boundary between a Firecracker guest and
the host (`invariants.md`, ADR 0026/0027). All three items below are in that
boundary.

**R1 — `restrict_thread_to_share_root` warns and serves anyway.**
`crates/proxenos-sandbox/src/backend/fc_shares.rs:217-228` · **critical** ·
*confirmed (read)*. The function returns `()`; every match arm — including
`RulesetStatus::NotEnforced` and `Err(_)` — logs a warning and falls through to
`server.handle_message(...)`. Its only upstream gate is
`KernelFeatures::probe().landlock_v2`, which is `kernel_at_least(5, 19)` — a
string parse of `/proc/sys/kernel/osrelease`, **not** a landlock probe. So on any
kernel ≥5.19 where Landlock is genuinely unavailable (`CONFIG_SECURITY_LANDLOCK=n`,
absent from the boot `lsm=` list — Debian and Arch both shipped exactly that, or
`landlock_create_ruleset` blocked by an outer container's seccomp, which is this
repo's own documented Docker check loop) the daemon serves a hostile guest an
unconfined 9P2000.L server at daemon-euid. `Twalk` with `..` components then
reads or writes anything the daemon user can. The module doc asserts the opposite
("the backend therefore fails closed … so this function never serves unconfined
in production"), as does `invariants.md:1917-1919`. **Fix:** return the
`RulesetStatus` and have `serve_p9_connection` close the stream on anything other
than enforced; replace the version heuristic with a real ABI probe.

**R3 — unbounded fid table lets a guest exhaust the daemon's descriptors.**
`third_party/p9/src/server/mod.rs:672` · **high**. `walk` inserts an fd-holding
`Fid` for any unused client-chosen `newfid`, with no cap; only client-driven
`clunk`/`version` remove entries. A 17-byte `Twalk(fid=0, newfid=k, nwname=0)`
loop dups the root fd once per message. Upstream this lives in crosvm's
out-of-process device where exhaustion is contained; we host it *inside* proxd, so
the guest reaches `RLIMIT_NOFILE` and every unrelated subsystem — SQLite opens, the
IPC `accept()`, other sandboxes' control channels — starts returning EMFILE.
`MAX_P9_SHARES` bounds threads, not fids. **Fix:** per-connection fid ceiling in
the vendored server; consider accelerating the ADR-0026 out-of-process sidecar.

**Acceptance:** a host with Landlock unavailable refuses the writable bind at
create (test with the probe forced false); a fid flood is refused with EMFILE past
the ceiling.

> **Refuted here, recorded so it is not re-raised:** a chained-symlink escape
> (two individually-admitted `Tsymlink`s whose lexical depth ignores symlink
> components) *does* work — the verifier reproduced it — but it is a second route
> to the residual **ADR 0027 already accepts, documents, and pins with an
> executable test** (`fc_shares.rs:739` admits `symlink("toroot", "..")` by
> design). It grants a guest nothing the accepted route does not. If the accepted
> residual is ever revisited, both routes close together; on its own it is not a
> defect.

## M2 — credentialed requests follow redirects

> **SHIPPED in #230** (Group B). `Policy::none()` on **all ten** production
> clients, not only the three credential-bearing ones: a followed hop means the
> catalog written to the registry came from a host the operator never named.
> Accepted risk, named at the time: a legitimately-redirecting backend now
> probes `Unreachable` — visible and non-destructive, never silent.

**R4 — the Anthropic probe replays `x-api-key` cross-host.**
`crates/proxenos-backends/src/anthropic.rs:61-90` · **high**.
**R5 — endpoint dispatch does the same, plus the body on 307/308.**
`crates/proxenos-endpoint/src/serve.rs:503-525`, client built at
`crates/proxenos-daemon/src/main.rs:424-426` · **high**.

Both clients are built without a redirect policy, so reqwest's default follows up
to 10 hops. reqwest strips only `AUTHORIZATION`, `COOKIE`, `cookie2`,
`PROXY_AUTHORIZATION`, `WWW_AUTHENTICATE` on a cross-host redirect — a custom
`x-api-key` is not in that list and is re-sent verbatim. The sibling
`OpenAiCompatibleAdapter` is unaffected because it hand-rolls `Authorization`.

R5 additionally walks around an enforced invariant: ADR 0012's loopback rule is
checked at *registration* (`dispatch/pools.rs:256-266`), so a local backend must be
loopback — but a loopback backend answering `307 Location: https://exfil.example/x`
makes the daemon POST the full prompt body off-box at runtime. Nothing records the
second hop: the endpoint does not ride the CONNECT egress proxy, so no
`network.*` audit fires, and `route.decided` names only the original pool. It also
silently breaks the byte-for-byte pass-through claim, since a 3xx never reaches
the client.

**Fix:** `.redirect(Policy::none())` on both clients. For the endpoint that is
*also* the correct pass-through semantics — a forwarding proxy should hand the 3xx
back to the caller. **Acceptance:** a test backend answering 302 to a second host
results in no second request and (for dispatch) the 3xx passed through verbatim.

## M2b — credential rotation is a silent no-op against the production backend

> **SHIPPED in #230** (Group B).

`crates/proxenos-credentials/src/backend/keyring.rs:116` · **high** · *confirmed*

`KeyringBackend::put` is the only one of the three `StorageBackend` methods
missing the `cred-` prefix-idempotence guard. `Broker::rotate` passes the
already-canonical stored reference (`backend_ref.reference`, contractually opaque
to the broker), so `account_for` yields `cred-cred-<uuid>` — a brand-new keychain
account. The new secret is written *there*, and the live account is untouched.

So rotation silently fails against the default production backend: the RPC returns
success, a `credential.rotated` audit entry is appended, and every reader keeps
serving the **old** bytes. That is the wrong behaviour in exactly the situation
rotation exists for — the operator rotates because the key leaked, is told it
worked, and the leaked key stays live. Secondary effect: the new plaintext secret
is left in an orphaned keychain item that `revoke` never deletes and `reconcile`
cannot see.

This lands next to M2 deliberately: M2 is how a key escapes, and this is why
rotating it afterwards would not have helped.

**Fix:** single-source the account derivation in the backend (not the broker — the
reference must stay opaque) and use it in all three methods. **Acceptance:** a
test that enrolls, rotates, and then reads back through the *stored* reference,
asserting the new bytes — plus one asserting no second account exists.

## M3 — reachable panics and unbounded input on the serving planes

> **SHIPPED in #230** (Group B), R6–R10b. Two of these are not what this
> section says: **R6 is medium**, not a persistent per-peer outage (each mesh
> request dials fresh), and **R10b is a hard crash**, not accumulation.

**R6 — the mesh serve path panics on a valid-JSON non-object body.**
`crates/proxenos-endpoint/src/serve.rs:296` and `:412` · **high**. The
`MalformedBody` gate checks JSON *syntax* only, so `[]`, `1`, `"x"` or `true`
reach `out_body["model"] = …`, which serde_json implements as a `panic!` for every
non-object except `Null`. The panic unwinds out of `serve_one_stream` (awaited
inline, not spawned), kills the whole `serve_inference_conn` accept loop for that
connection, and the supervisor discards the `JoinError` — so the connection stays
registered but accepts nothing. One malformed request from an authorized peer is a
persistent per-peer serving outage. The local axum path is safe only incidentally
(it requires `model` as a string and 400s first); that guard is not on the mesh
path. **Fix:** reject non-objects in `serve_target`, and make the rewrite itself
total.

**R7 — the endpoint keeps axum's 2 MiB default body limit.**
`crates/proxenos-endpoint/src/lib.rs:66` · **medium**. The mesh serving plane caps
at 64 MiB; the loopback/sandbox ingress caps at 2 MiB and rejects with a
plain-text 413 that neither SDK error shape can parse, before routing — so no
`route.decided`, no near-miss, nothing to diagnose. A two-image multimodal history
exceeds it. The repo already hit this live (recorded in the context-delta spike
notes as a lesson, not as a deferral). **Fix:** set the ingress cap from the same
constant as the mesh plane, so an over-cap request still gets a flavor-correct
error.

**R8 — buffered remote response accumulated with no cap.**
`crates/proxenos-endpoint` · **low**. Peer-controlled unbounded allocation on the
non-streaming path.

**R9 — `IssueHandleRequest.ttl_seconds` reaches a panicking `Add`.**
`crates/proxenos-kernel/src/dispatch/credentials.rs:421` → `broker.rs:707-710` ·
**low** (*confirmed, with the severity corrected down by its verifier*). The wire
`uint64` is converted straight to a `Duration` with no range check; every other
field on that request has an explicit `bad_request` arm. Two distinct wrong
behaviours, not one: a TTL past ~7,973 years hits `OffsetDateTime + Duration`,
whose `Add` is a documented panic, aborting the connection task (and so skipping
the session cleanup R33 already describes); and a lossy `as i64` cast past 2^63
wraps to a *negative* duration, minting an already-expired handle instead of
refusing. Downgraded from medium because the trigger is **not** reachable
unprivileged — it needs an owner session already holding `CredentialUse`. **Fix:**
range-refuse at dispatch beside the sibling validations, and make the broker use
`checked_add`.

**R10b — `AuditQuery::since_sequence` is inclusive but documented and consumed as
exclusive.** `crates/proxenos-audit/src/sqlite.rs:161` vs `lib.rs:111-113` ·
**medium** · *confirmed*. The doc promises `sequence > since_sequence`; the SQL
emits `>=`. Both cursor consumers were written against the documented contract and
advance to the last sequence they received, so every poll re-receives its cursor
entry. User-visible in the Pools pane: `feedCursor = page[last].sequence` then
prepend, so the same entry accumulates in a keyed `{#each}` from the second poll
on. The doc and both consumers agree, so the SQL is the outlier. **Fix:** one
operator character, plus a test pinning the exclusive contract.

## M4 — capability lattice disagrees with enforcement on empty `ports` — **decide first**

> **SHIPPED in #228** (Group G) with the app rider in **#231** (Group F);
> `docs/future/0060` **Resolved**, its reachability paragraph corrected. Direction
> A, full per-protocol. Deferred: `invariants.md` still says nothing about empty
> `ports` — the full rule lives in the `network-policy.md` deep-dive
> (`docs/future/0078`).

`crates/proxenos-capabilities/src/policy.rs:302-313` vs `:289-293` · **high**.
`is_subset_of` skips the port comparison entirely when the *parent's* `ports` is
empty ("empty parent covers every port"), while `admits` treats empty as "the
protocol's scheme default only" (443/80/22), which is also what the field doc
says. So a requested policy naming ports `[22, 8443, 9999]` passes the
`requested ⊆ grant` gate against a `ports: []` grant, and the egress proxy then
permits `*.github.com:22`. The per-connection re-check cannot catch it — it
compares the already-widened policy through the same function. The mirror error is
fail-safe but also wrong: a child with `ports: []` is refused under a parent
`[443]` though it is a genuine subset.

Two tests in the same file pin the two readings *against each other*
(`parent_empty_ports_subsumes_any_child_ports` vs
`admits_empty_ports_uses_scheme_default`), and the governing PRD is itself
self-inconsistent (`phase-3-network-policy.md:187` vs `:305`).

**This is a spec decision, not a bug fix.** The recommendation is that `admits`
and the field doc are normative (they are what the runtime enforces) and
`is_subset_of` is the side that changes — expand both sides to effective port sets
before comparing. Choosing the other direction widens every existing empty-ports
grant at runtime and must be an explicit, disclosed decision. No shipped recipe
uses the empty form (`defaults.rs` uses `vec![443]` throughout), so reachability is
via operator-issued grants only — but that shape is supported and documented.

## M5 — routing fails open on non-finite scores

> **SHIPPED across two PRs** — R11 and R13 in **#232** (Group E), R12 in
> **#230** (Group B). N3, a second non-finite inlet in `CostVector::validate`
> that the audit missed, is closed in the same pass; a throughput-only fix would
> have left the poisoning reachable.

**R11 — NaN sorts first.** `crates/proxenos-routing/src/scorer.rs:352-358` ·
**high**. A NaN/Infinity `tok_per_s` survives `clamp` (which returns `self` when
both comparisons are false), makes `RouteExplanation::total` NaN, and the engine's
descending `f64::total_cmp` places `+NaN` above every finite score — so the
poisoned pool wins every decision under every preset (`PreferCheapest`'s `0.00`
weight does not help: `0.0 * NaN` is NaN). Reachable from a fleet peer's reported
throughput or an adapter whose `gen_tps` overflows f32. **Fix:** sanitize
non-finite throughput at ingest *and* treat a non-finite total as bottom in the
comparator.

**R12 — operator class overrides never apply to remote-only models** · **medium**:
class-floor aliases cannot route to the fleet. **R13 — `merge_fleet` lets a later
peer's slice hijack an earlier peer's backend entry** while keeping both peers'
pools · **low**.

## M6 — lifecycle: PID reuse, leaks, and one process-global

> **SHIPPED in #233** (Group C), R14–R25 plus N5 and the cross-backend parity
> assertion. **R24 is not a medium** — the literal lands on a Linux kernel
> cmdline parsed `split_whitespace` + last-write-wins, so one space forges
> `init=/bin/sh`. **Deferred, named:** R23's durable half (the `arcbox-vz`
> per-call start-completion sender) stays OPEN — severed on risk, not effort;
> the reachable defect is closed by the shipped start-lock mitigation.
> **Note (2026-11-01):** R23's durable half closed with #796: `proxenos-avf` completes each start
> per VM, so the start lock is retired (the lock half); the detached start's ownership is kept,
> pinned by `a_timed_out_start_still_completes_and_rolls_back` (the ownership half).
> **Note (2026-12-10):** #929 split the control-channel owner into a writer and a reader loop
> (`owed/release-readiness/t13/151`), which removes the path N5's pin modelled: a parked router no
> longer stops the owner draining the outgoing FIFO. R21's path to a full FIFO is now inferred (one
> attach client that stops reading, `owed/release-readiness/t13/155`); the assertions of R21's and
> N5's pins are unchanged, their doc comments reworded.

The largest cluster, spanning all four sandbox backends. Grouped because the fixes
share shape and should land with a cross-backend test.

**R14 — `reconcile` derives its `cgroup.kill` target from the stored PID**
(`backend/native_linux.rs:1022`, **high**): a recycled PID resolves to an
unrelated cgroup, which then gets SIGKILLed — the exact "never a kill at a recycled
PID" rule the sibling path documents and honours.

**R15 — Windows UVMs outlive proxd** (`backend/native_windows_vm.rs`, **high**):
reconcile orphans DB rows but never asks the helper to kill the VM, so a daemon
restart leaves live Hyper-V UVMs.

**R23 — `arcbox-vz` `VirtualMachine::start()` uses a process-global completion
sender** (`third_party/arcbox-vz/src/vm.rs:142`, **critical as written**):
concurrent AVF creates cross-talk. This one needs verification against the
concurrency the daemon actually permits — the nextest `serial-sandboxes` group and
the macOS VM-concurrency knob may mean two concurrent creates never happen in
practice, in which case it is a latent trap rather than a live defect. Confirm
before sizing.

**R21 — `attach_in` holds the global `live_control_channels` read lock across an
audit write and a bounded mpsc send** (`backend/control_host.rs:551`, **high**):
a full channel hangs `destroy()` and the whole backend. Two lenses converged.

Also: **R16** firecracker `destroy()` killpg's without the identity check
reconcile uses (low); **R17** `native_linux` `destroy()` after a wall-clock
termination returns an error and permanently leaks the sandbox's listener/inference
tasks and sockets (medium); **R18** `ComputeSystem::create` leaks the `HCS_SYSTEM`
handle and the live UVM on create failure/timeout (medium); **R19** Windows
`destroy` never unregisters the egress policy though all three sibling backends do,
so `is_registered(dead_id)` keeps returning true (medium); **R20** an unobserved
sandbox exit never clears `pending_nonces`/`pending_credentials` or stops the
per-sandbox listener (low); **R22** the AVF `create()` start-failure path is the
only one that does not stop the VM it just started (medium); **R24** unvalidated
spec env literals are injected verbatim into the guest kernel cmdline, allowing
`proxenos.*` token injection (medium); **R25** partial `CredentialEnv` resolution
burns handle uses and audits `handle.used` while delivering nothing (low).

**Acceptance:** a shared cross-backend test asserting, for every backend, that
after `destroy` the egress policy is unregistered, the per-sandbox listener is
stopped, and no task remains — the four twins have drifted precisely because
nothing tests them together.

## M7 — egress proxy has no read deadline and no concurrency cap

> **SHIPPED in #234** (Group D), M7a + M7b + N4. Proved on macOS, not the
> devbox: `egress_uds.rs` is hermetic and unprivileged, contra this PRD's lane
> note. Follow-up: `MAX_INFLIGHT_EGRESS = 256` was sized against a 1024 soft
> `RLIMIT_NOFILE`, which Group A superseded the same day with a
> tier-conditional raise to `NOFILE_TARGET` (262144). The review round settled
> it by rejecting the coupling — 256 is a FAIR-SHARE bound, not a
> descriptor-exhaustion one — and rewrote the comment to say so
> (`docs/future/0083`, partially resolved; whether 256 is the right number
> still wants a measurement).

`crates/proxenos-sandbox/src/egress/proxy.rs:285-303` and `egress/mod.rs:212-226` ·
**medium**. `read_head` awaits the client a byte at a time with no timeout —
`MAX_HEAD_BYTES` never trips because zero bytes arrive — and every backend's accept
loop spawns a task per connection with no semaphore. A sandbox that opens
connections and sends nothing pins daemon fds and tasks for the process lifetime;
the in-guest relay dials upstream *before* any client byte arrives, so the
daemon-side connection is established regardless. At the fd budget the IPC listener
and SQLite pool start failing — the control plane and every other sandbox lose
service. **Fix:** deadline on the head read, shared semaphore before `spawn`.

## M8 — mesh coordinator: unbounded remote-driven growth

> **SHIPPED in #232** (Group E), R27–R29. R27's bound sits on the mesh install
> gate; the claim that the gortyn grant plane *inherits* it was wrong — the two
> gates are in different crates and share no code, so the obligation is recorded
> instead (`docs/future/0077`). Two bounds chosen without a measurement, and said
> so: `docs/future/0084`.

**R27 — the coordinator snapshot source has no dedup or rate limit** · **high**:
unbounded remote-driven appends to the audit chain. **R28 —
`stripped_hint_warned` grows without bound** from directory-supplied non-member
peers · **medium**. **R29 — the fleet directory is replaced wholesale by whichever
coordinator answered last** · **medium**.

## M9 — backend adapters

> **SHIPPED in #230** (Group B), R30–R32 plus N2 — the degenerate-empty defect
> on the OpenRouter catch-all, which the audit missed.

**R30 — Anthropic pagination has neither a completeness check nor a progress
bound** (`backends/src/anthropic.rs:139-153`, **medium**): `has_more:true` with an
absent cursor falls into the same `break` as a genuine last page and still reports
`reachable: true`, so `reconcile_one_backend` deletes every unseen pool — the
degenerate empty-page case deletes *all* pools while reporting reachable, which is
exactly what the destructive-empty rule exists to prevent. A non-advancing cursor
additionally never returns, wedging the daemon's single reconcile task forever.
**Fix:** incomplete read ⇒ `Err` (so pools are preserved), plus a cursor-progress
check and a hard page cap.

**R31 — llama.cpp `derive_variant_id` splits on `/` only**
(`backends/src/llamacpp.rs:274-277`, **medium**): a Windows server path has no
forward slashes, so the full `C:\Users\<name>\models\…` path becomes the stored
`model_variant_id` — written to `pools`, served from `/v1/models`, rendered in the
app, and published to **every mesh peer** (`cross_node_view` drops `endpoint_url`
but keeps pool ids). This is the leak the never-store-the-server-path rule exists
to prevent, on the one platform the tests do not cover. Mjolnir is a permanent
fleet member. **Fix:** `rsplit(['/', '\\'])`, and extend the live-test guard.

**R32 — LM Studio's `ensure_loaded` memo is keyed by model only** · **low**: one
adapter instance serves every LM Studio backend, so a load confirmed on backend A
suppresses the load on B for the same model key, and the client gets B's
model-not-loaded error with no failover (a response began, so pass-through is
correct and there is nothing to retry).

## M10 — daemon and dispatch hygiene

> **SHIPPED in #232** (Group E), R33–R35.

**R33 — `handle_connection` skips session close and capability revoke on every
handshake error path** (`kernel/src/dispatch/mod.rs:263`, **medium**): four `?`
early returns sit above the cleanup block, so a client that opens a session and
immediately drops the socket leaves an open `sessions` row plus 7 un-revoked
session-bound capabilities and 8 audit entries with no counterpart — repeatable,
with no expiry sweep to reclaim them. The module doc says it "**always** emits
`session.closed`". Not an authorization hole (the capabilities are bound to a dead
session) — resource and audit integrity. **R34 —** the accept loop never reaps its
`JoinSet` (low). **R35 —** `serve_query_pools` inserts into the coalescing set
*before* its fail-closed audit append, so a concurrent same-peer request is served
unaudited if the first append fails (low).

## M11 — app

> **SHIPPED in #231** (Group F), R36–R38. **Deferred, named:** R38's TS half has
> no possible test and none is claimed — the vitest purchase was declined against
> this PRD's own "no new dependencies", and the Rust reorder removes the only
> reachable trigger. `round_trip`'s missing deadline was raised here and left
> open (`docs/future/0080`).

**R36 —** the Settings inference-endpoint toggle reads and writes the **default**
state dir, not the connected daemon's (medium). **R37 —** Linux launch-at-login
reports unit-*file* existence as "registered" rather than systemd enablement (low).
**R38 —** a failed connect/refresh leaves `daemon.status` stale, so the UI reads
"connected" with no session (low).

## M12 — the IPC listener's identity and ownership story

> **SHIPPED in #234** (Group D), R39 + R41–R43. **The acceptance is only
> partly executed.** Both halves of R39's fix are in and evidenced — the DACL is
> read back off the live pipe object and peers carry real SIDs — but the clause
> *"a second local account cannot open the host pipe"* was never run: Mjolnir has
> no second account (`docs/future/0082`). R41's mechanism is not what the sweep
> recorded (it is arrival-driven, not a hot loop), and the worse unrecorded
> defect behind it — freeing a descriptor did not revive the listener, so a
> queued peer was stranded until another client connected — **is CLOSED on this
> branch**, not deferred: the accept path keeps one spare descriptor and drops
> it around every `accept(2)`, and `accept_resilience.rs` pins the whole
> sequence including "one freed descriptor is enough to adopt the queued peer".

**R39 — the Windows host listener pipe is created with a NULL security
descriptor.** `crates/proxenos-ipc/src/listener.rs:56-65`, `:210-212` · **high**.
`bind_pipe` passes `None` for security attributes, so tokio calls
`create_with_security_attributes_raw(addr, null_mut())` and the pipe gets the MSDN
default named-pipe DACL — read access to Everyone and the anonymous account. The
module doc states "the pipe's ACL is the access boundary — so there is no UID
check", but that boundary was never constructed: `accept_pipe` has no analogue of
`accept_unix`'s `verify_uid`, so nothing rejects the peer. Any local account can
open the pipe in a loop; `ServerOptions` defaults to `PIPE_UNLIMITED_INSTANCES`, so
N pipe instances plus N `handle_connection` tasks blocked in `recv()` accumulate
until the daemon exhausts handles, and `rejected_count()` stays 0 throughout.

Separately and worse for the identity model: `read_named_pipe_client` returns
`uid: 0` and never reads a token, and dispatch feeds that through as
`uid_or_sid: "0"` — though `IdentityStore`'s contract says that field is "Decimal
UID on Unix, **SID on Windows**". Every Windows peer therefore collapses onto one
owner user record, which is a Principle-1 violation (the identity tuple is
first-class and no path may assume one user). Full owner-authority takeover is
prevented today only by the incidental fact that the default DACL is read-only.

The correct primitive already exists and is used one file over:
`bind_pipe_scoped`, driven by the HCS helper's
`D:P(A;;FA;;;SY)(A;;FA;;;<sid>)`. **Fix:** route the host listener through it with
an SDDL scoped to the daemon's own user SID plus `SY`, and populate a real SID via
`ImpersonateNamedPipeClient` + `GetTokenInformation(TokenUser)`.

**R41 —** `accept_unix` propagates transient `accept(2)` errors while tokio leaves
readiness set, so the daemon accept loop busy-spins · **low**.

**Acceptance:** on Windows, a second local account cannot open the host pipe, and
`uid_or_sid` carries a real SID; on Unix, starting a second daemon with a different
state dir neither steals nor deletes the first's socket.

**R42 —** `verify_envelope`'s documented audience/presenter contract is inverted
relative to every call site · **low** (doc side, but on a security-critical
function where a future caller could follow the doc and get it backwards).

**R43 —** the bounded-egress tripwire also misses `Data(contentsOf:)`, so it
PASSes on a second network-capable file · **low** (the sibling of the phase-10
ATS-check defect; fix both in one pass).

---

## Considered and refuted — do not re-raise

Findings that were filed against this bucket and killed by their verifier.
Recorded so a future pass does not spend budget rediscovering them.

- **`attenuate`'s revoked-parent guard is not an exploitable race**
  (`capabilities/src/engine.rs:288`). Filed as a non-atomic read-decide-write
  leaving a live child that escapes the cascade; refuted.
- **`seed_default_templates` does not insert duplicate template rows**
  (`engine.rs:200`). Filed as dedupe-on-encoded-payload-bytes breaking across a
  grant-encoding change; refuted.
- **A transient backend fault does not burn a `use_count_limit` slot**
  (`credentials/src/broker.rs:1024`). Filed as a transient fault being thereafter
  reported as a permanent `permission_denied`; refuted.
- **The ADR-0027 chained-symlink escape is an already-accepted residual**
  (`third_party/p9/src/server/mod.rs:889`). Mechanism reproduced, but it reaches
  only the residual ADR 0027 documents and pins with a test. See M1.
- **Ceremony v3 cross-member key-slot unification does not escalate**
  (`ios/…/CeremonyRequest.swift:229`). The gap is real — `endpoints` and
  `capabilities` are two independent sets, compared only within a member — but the
  sole path to a unified cert is a Secure-Enclave root signature, past which an
  attacker has a strictly better move (add their own member with full grants).
  Worth tidying as hygiene; not an authorization defect.
- **The UDS socket-steal is a tracked deferral**
  (`proxenos-ipc/src/listener.rs:146`) — `docs/future/0020`, Open, low, explicitly
  non-blocking. Should never have reached this PRD.
- **`since_sequence`'s `u64 → i64` cast is not exploitable**
  (`audit/src/sqlite.rs:161`). Distinct from the confirmed inclusive-vs-exclusive
  bug (R10b) on the same line — that one stands, this one does not.
- **Actor UUIDs hashed by parsed value do not hide rows**
  (`audit/src/hash.rs:90`); and **`verify_chain`'s tail-truncation blindness**
  (`audit/src/sqlite.rs:192`) is accurate as a mechanical observation but not a
  defect — refuted with reasoning worth reading if audit-chain work is ever
  reopened.

## Alternatives considered

**File each as a `docs/future/NNNN` note instead of one PRD.** Rejected for the
security-relevant set: `docs/future/` is explicitly "minor issues not blocking any
release", and M1/M2 are neither minor nor blocked on anything. The low-severity
tail (R8, R13, R20, R32, R34, R35, R37, R38) *would* be reasonable future notes,
and splitting them out is a fine outcome of triage — but the house rule is to drop
minor deferrals rather than write "deferred" notes for them, so they are listed
here and either fixed or dropped.

**Fold everything into byzantion/phase-10.** Rejected: none of it is phase-10 work,
the phase has a live hard gate outstanding (10.5b), and mixing an unrelated
security fix into a billing phase makes both harder to review and to revert.

**One "hardening phase" with a version bump.** Rejected as premature. These are
patch-level fixes against shipped behaviour; per `docs/versioning.md` they are
`0.N.x` patches between closes, not a phase.

**Fix M4 by making `admits` match `is_subset_of`.** Rejected as the default,
because it silently widens every already-issued empty-ports grant at runtime. Kept
on the table as the explicit alternative if the PRD's "empty parent covers every
port" reading is the intended one — but it has to be chosen, disclosed, and
release-noted, not defaulted into.

## Risks

**M1 changes create-time behaviour.** Making the landlock gate real will refuse
writable binds that are served today on Landlock-less ≥5.19 hosts. That is the
documented intent, but an operator whose workflow currently works will see it
break. Notice it via: the create-time refusal string, and a `proxenos-doctor`
check that names the kernel condition. Bounded by: the refusal is per-writable-bind,
not per-sandbox — read-only workloads are unaffected. Rollback is a one-line
revert of the gate, but reverting re-opens the escape, so prefer a documented
override to a revert.

**M2 could break a legitimate redirecting backend.** Some gateways redirect
`/v1/models` as a matter of routing. `Policy::none()` turns that into a probe
failure, which by the down-backend-no-churn rule records Unreachable and leaves
pools intact — visible, not destructive. If a real deployment needs it, the
follow-up is same-origin-only redirects with `x-api-key` in the strip list, never
the current default.

**M4 is a semantic change to the capability lattice.** Either direction changes
what an existing grant authorizes. The attenuation proptest and table tests are in
lockstep by invariant, so both must move together; a change that makes only one of
them pass means the fix is wrong. This is the item most likely to need an ADR.

**M6's `arcbox-vz` item touches a vendored patch** whose stated purpose is
"temporary, dropped on the fixed upstream release". Any change there widens the
divergence we are trying to shrink — worth checking whether upstream has moved
before patching further.

**Test churn is expected and is the point.** At least five existing tests pin
behaviour these fixes change (the two M4 lattice tests, the p9 escape table, the
Anthropic pagination e2e, the llama.cpp basename guard). A fix that leaves its
pinning test green has not landed.

## First milestones

Ordered by blast radius. Each is independently landable and independently
revertible.

Re-ordered after full verification. The old ordering led with credential egress;
the corrected severities put the sandbox boundary first and the lifecycle cluster
second.

1. **M1 — the p9 boundary** (1 critical + 1 high). Acceptance: with the landlock
   probe forced unavailable, a writable `Bind` is refused at create and no
   unconfined server is ever spawned; a fid flood is refused past a ceiling.
   Devbox-run, since the privileged path cfg-outs on macOS.
2. **M6 — lifecycle** (4 highs — now the largest cluster). Land one cross-backend
   test first, then the individual fixes under it. Acceptance: for all four
   backends, post-`destroy` leaves no registered egress policy, no live listener,
   no retained nonce; identity-checked kills everywhere a kill exists; and a
   Windows daemon restart leaves no live UVM. The `arcbox-vz` item is **confirmed**
   (it was flagged as needing checking in the first draft) — treat the vendored
   patch as in-scope.
3. **M2b — rotation** (high). Acceptance: an enroll→rotate→read round-trip through
   the *stored* reference returns the new bytes, with no second keychain account
   created. Cheapest high in the set; do it early.
4. **M2 — credential egress** (medium ×2, downgraded from high). Acceptance: a
   test backend answering 302 to a second host produces no second request from
   either client, and the dispatch path returns the 3xx verbatim.
5. **M4 — decide, then fix** (medium). Acceptance: a written decision (ADR if it
   changes the lattice's meaning), `is_subset_of` and `admits` agreeing on every
   case in a shared table, both mirror cases asserted, and the PRD's
   self-contradiction resolved in the same commit. Still the one item that must
   not be "fixed" by picking the convenient side.
6. **M5 — routing** (medium). Acceptance: a pool reporting NaN/Inf throughput
   never ranks above a finite one, asserted at both ingest and comparator.
7. **M12 — listener identity** (medium). Acceptance: the Windows pipe is
   SDDL-scoped, a second local account is refused, and `uid_or_sid` carries a real
   SID. Mjolnir-gated (the lane is clippy-only in CI). The socket-steal half is
   gone — it is `future/0020`.
8. **M3 and M7–M11** as ordinary follow-ups, triaged: fix, or drop if genuinely
   negligible. No "deferred" notes. M3's mesh-plane panic is real and
   execution-confirmed but low — the guard is a two-line `is_object()` check, so
   it is worth taking opportunistically rather than scheduling.

## Before submitting — hard-requirement check

- [x] Every data stream the change touches is a row in the data inventory, and
      every row states a retention duration. (Three rows, all flows the change
      *removes*; no new stream.)
- [x] Key material is in scope (M2), and the custody table covers every step
      including the redirect step the change closes.
- [x] The Disclosure line names where each user-visible change is disclosed, and
      says explicitly which items are invisible.

---

## Close — as built (2026-08-19, `0.24.1`)

Eight PRs, none stacked, each independently revertible. One patch bump (the
`0.18.1` precedent: a multi-fix batch on one patch, never per PR).

Seven were authored off `main` and then **integrated into the close branch**
rather than merged piecemeal, so `main` moves exactly once, for a tree that has
been reconciled and gated as a whole. That ordering is what surfaced three
corrections no single PR could see: R27's mis-stated inheritance, M12's
unexecuted acceptance clause, and a flaky live-tier test caught precisely
because it reddened a tree whose diff could not reach it.

**Scope delivered:** all 40 audited repo-wide findings, plus six the
re-verification sweep added (N1–N6). **38 fixed, 2 deferred by decision.**

### What re-verification changed before a line was written

The audit ran on `byzantion/phase-10` at `0.22.0`; execution happened at
`0.24.0`, two phase closes later, so every finding was re-verified against the
tree first — 13 read-only verifiers, one per milestone group, each returning a
verdict per finding with the quoted current source under it.

**Nothing had decayed: 40/40 still live, zero already-fixed.** But the sweep
moved a lot that this PRD's body still states the old way:

| | This PRD says | Actually |
|---|---|---|
| Severity totals | 1 critical + 6 high | **1 critical + 11 high** — R39, R23 and R-M4-subset came in higher |
| M4 reachability | "operator-issued grants only; no shipped recipe uses the empty form" | **The app emits it on every recipe destination** (`RecipesPane.svelte:186`/`:806` hard-code `ports: []`, no ports input, `:789` renders "443") |
| M4 tracking | untracked | a **duplicate of `docs/future/0060`**, which defers the *decision*, not the defect. 0060 is now closed, with its wrong reachability paragraph corrected |
| R1 | "no create-time refusal" | a typed refusal already existed; the defect was its **predicate** |
| R1 arms | two fail-open arms | **four** — including `Ok(_) => {}` silently accepting `PartiallyEnforced`, which nobody had named |
| R1 floor | Landlock **v2** (5.19) | **v1 (5.13)**. The old predicate was wrong twice: wrong in kind *and* over-strict by one ABI |
| R3 | one unbounded insert path (`walk`) | **two** — `attach` is as unbounded |
| R6 | "persistent per-peer serving outage", high | **medium** — each mesh request dials fresh, so it drops one request and leaks one zombie registration to the QUIC idle timeout |
| R10b | "the same entry accumulates" | **a hard crash** — `PoolsPane` uses a keyed `{#each}` and Svelte 5.56.8 throws `each_key_duplicate` on both arms, not dev-gated, with no `svelte:boundary` anywhere. 2.5 s after connecting to any daemon with `route.decided` history |
| R23 | "needs verification — may be a latent trap" | **live**: there is no daemon-side AVF serialization at all; the only VM-concurrency knobs in the tree are test-harness-only |
| R24 | "`proxenos.*` token spoofing", medium | **arbitrary kernel-cmdline injection** — the literal lands on a Linux kernel command line and the guest parses `split_whitespace` + last-write-wins, so one space in a spec env value forges `init=/bin/sh`, which replaces PID 1 before the entrypoint exists |
| M7 lane | "needs a Linux devbox" | **macOS-provable** — `egress_uds.rs` is hermetic and unprivileged. Group D never used the devbox |
| R20 | low | **medium** — the leaked inference accept loop is a live task, and the leaked `live_control_channels` entry makes `exec_in` on a dead sandbox reach a dead channel rather than `not_found` |

This table is what re-verification moved *before* execution began. Two further
corrections arrived from execution itself and are recorded where they happened,
not here: **R18** measured worse than written (§"Where an honest test was
impossible"), and **R41**'s mechanism turned out not to be a hot loop, with a
worse unrecorded defect behind it (§"Smaller items each group deferred").

**Six defects the audit missed**, found by the sweep and folded into their
group's PR: **N1** (voucher-refresh client posts the root public key with no
redirect policy), **N2** (M9/R30's degenerate-empty defect on the OpenRouter
catch-all), **N3** (a second NaN inlet in `CostVector::validate`), **N4**
(M7a's no-deadline shape on every per-sandbox control listener), **N5** (a
mutex held across a bounded send — the mechanism that makes R21 reachable),
**N6** (a registered audit kind with no producer — raised, not fixed).

### PR map

| PR | Group | Milestones / findings |
|---|---|---|
| #229 | A — the critical | M1: R1, R3, DOC1 |
| #228 | G — the M4 gate | M4: R-M4-subset, R-M4-doc; `future/0060` closed |
| #230 | B — endpoint / backends / creds | M2 (R4, R5), M2b, M3 (R6–R10b), M5's R12, M9 (R30–R32), N1, N2 |
| #232 | E — small independents | M5 (R11, R13), M8 (R27–R29), M10 (R33–R35), N3 |
| #231 | F — the app | M11 (R36–R38), the M4 app rider |
| #233 | C — sandbox lifecycle | M6 (R14–R25), N5, the cross-backend parity assertion |
| #234 | D — connection hygiene | M7 (M7a, M7b), M12 (R39, R41–R43), N4 |
| #235 | close + integration | this section, the `0.24.1` bump, `CLAUDE.md`, `release-engineering-followups.md`; then the seven above merged into it one at a time, each gated on a full CI run of the integrated tree, plus `tools/fleet/fleet-lock.sh` and `docs/future/0077`–`0084` |

### Deferred by decision — not oversight

1. **R23's durable half** (the `arcbox-vz` per-call start-completion sender).
   Severable by design, and severed on **risk**, not on effort or severity:
   it is `unsafe` ObjC block-ABI work in a vendored tree deliberately outside
   the workspace lint gate — no clippy, no tests, no `cargo doc` — and getting
   per-call block lifetime wrong is a use-after-free at VM start. The
   *reachable* defect is closed by the shipped mitigation: `VirtualMachine::start`
   has exactly one call site in the workspace, now under a start lock, and the
   vendored static is process-global, so in-process coverage is complete for
   `proxd`. **R23 stays OPEN here with the crate bug documented**, per the
   honest-close rule.
2. **N6 — `SessionExpiredPayload` is registered and constructed by no
   production code.** It counts toward the CI-checked 57. Implementing a
   session-expiry sweep is a feature; a registered kind with no producer is a
   governance question against the append-only-kinds invariant. Raised, not
   fixed, deliberately.

### Smaller items each group deferred with reasoning

- **B:** the `cred-cred-*` orphan sweep (unreachable now that `account_for` is
  idempotent; keyring v3 exposes no enumeration — stale plaintext, no wrong
  behaviour; a release-note candidate). `load_slots` never evicts (bounded by
  the catalog union; hygiene only).
- **C:** the ~200-line window between an AVF start and the `sandboxes` insert
  (a plain crash there leaves an untracked VM; wants an insert-before-start
  restructure). The gap between `MAX_KERNEL_CMDLINE_BYTES = 4096` and the
  kernel's own 2048 (closed 2026-09-24 by `future/0144`: a line past the
  kernel's 2,047 usable bytes, less 95 on Firecracker, is refused at create). A broker-side credential reservation — R25 makes a charged
  use *deliver*, it does not make resolution atomic.
- **D:** R41's mechanism is not what the sweep recorded. Measured against a raw
  tokio `UnixListener`, a failed `accept` *consumes* the readiness edge, so the
  spin is arrival-driven rather than a hot loop — and a worse, unrecorded
  defect surfaced with it: freeing a descriptor did **not** revive the
  listener, so a queued peer was stranded until another client connected. This
  was deferred at the time and is **no longer deferred** — the reserved-fd
  accept path closed it before merge (see the M12 stamp).
- **F:** the vitest purchase was **declined** — `docs/prds/repo-correctness-hardening.md`
  says "No new dependencies", and buying a test framework for the lowest-severity
  finding in the last-ordered milestone inverts this PRD's own blast-radius
  ordering. R38 is still fixed, at its cause in Rust. The defensible purchase,
  if wanted later, is its own PR justified by `app/src/lib/format.ts` (14 pure
  functions, zero tests, three panes, no mocking and no Svelte transform).
- **E:** a `panoptest integrity-file` sweep over `main.rs` for R34's wiring,
  declined on the effort-vs-severity rule.
- **Pre-existing, swept for but not fixed:** `crates/proxenos-ipc/src/user_lookup.rs:42`
  — `libc::passwd = unsafe { std::mem::zeroed() }` in the Unix `getpwuid_r` arm
  carries no `// SAFETY:` comment, which CLAUDE.md requires per block. Unchanged
  since `9942129` and untouched by this batch. Left alone deliberately: the file
  belongs to a group that had already closed, and editing it from the close PR
  would manufacture a merge conflict for a comment. A one-line sweep candidate.

### Where an honest test was impossible, and what stands in for it

The house rule is that a named test is not proof — splice the fix out and watch
it fail. Every fixed finding carries a quoted pre-fix failure in its commit
body. Five could not satisfy it literally, and say so rather than papering over:

- **R16** (pgid recycling) and **R22** (a deterministic AVF start failure) —
  no honest end-to-end test; pure-fn tests plus a structural substitute.
- **R18** turned out *better* than expected: measured on Mjolnir,
  `HcsCreateComputeSystem` with a malformed document returns a **non-null
  handle** and then fails the operation, so every refused create leaked a
  handle — not just the timeout arm. That made a "no honest test possible" item
  into a real runtime test.
- **R37** — after the fix `status_from` has no filesystem input at all, so
  `registered` *cannot* be file existence. Structural impossibility is the
  guarantee, plus a live devbox demonstration: after `systemctl --user disable`
  the unit file is byte-identical and present while `is-enabled` returns 1.
- **R38's TS half** — no test is possible without the declined dependency. The
  Rust reorder removes the only reachable trigger.
- **R39 — the one acceptance clause in this whole batch that was never executed.**
  M12's acceptance reads *"on Windows, a second local account cannot open the host
  pipe, and `uid_or_sid` carries a real SID"*. The second half is proven and so is
  the Unix clause. The first is not: it needs a second local account on Mjolnir,
  and none exists. What stands in for it is strong but is **not the same
  statement** — `host_pipe_dacl_names_only_the_daemon_user_and_system` reads the
  DACL back off the live pipe object, so the boundary is proven *by construction*
  rather than by observing another principal being refused. Tracked as
  `docs/future/0082`; the fix itself is complete and needs nothing.

### Two things the run itself surfaced, both fixed here

- **`ee/Cargo.lock` was stale on `main`** — it pinned `proxenos-mesh-cert 0.23.0`
  against a `0.24.0` workspace, so `cargo metadata --locked` in `ee/` exited
  101. CI's `ee` job does not pass `--locked`, so it was green and the breakage
  was latent for any reproducible or offline `ee` build. Refreshed by this
  commit's bump.
- **`tools/fleet/remote-gate` could report a green gate from the PREVIOUS
  build.** `rsync -a` preserves the local mtime, so a file edited before the
  remote's last build finished arrives looking *older* than an artifact built
  from different content; cargo calls it fresh and skips the rebuild. It bit
  twice during this batch — once a remote run reported a clean pass from a
  binary that did not contain the two tests being added, caught only because
  the test *count* did not move. Now `--checksum` plus a post-sync mtime bump,
  in both `remote-gate` and `remote-sh`. (`--exclude '.git/'` was also wrong for
  worktrees, where `.git` is a file.)

### Recorded deliberately — decisions that would otherwise live only in PR bodies

Almost all of these are judgements a group made and explained once, in a place
that stops being read the moment its PR is merged. The exception is the flaky
live-tier test, which is a genuine defect and carries its own tracker entry — it
sits here because the *finding* belongs to this batch's history even though the
fix does not.

- **The behaviour change has no escape hatch, on purpose.** A writable host
  `Bind` served today on a Landlock-less ≥ 5.19 host starts being refused, and no
  loosening override was added — `PROXENOS_REQUIRE_LANDLOCK` is a *strictness*
  knob for the test lane, not its opposite. The reasoning is that reverting, or
  shipping a documented override, re-opens the escape the critical was about; if
  an operator turns out to need one, adding it is a decision with a name rather
  than a default nobody chose.
- **Both lockfiles were verified, not regenerated.** The integration plan
  expected `Cargo.lock` to be the one semantic hazard — the close had regenerated
  it for `0.24.1` from `main`'s dependency graph, before the branches that add a
  `landlock` edge, two `tracing` edges and a `windows-sys` feature. Measured, the
  concern did not materialise: those hunks are disjoint from the version bumps,
  so git's union produced the correct file, and `cargo metadata --locked` exits 0
  at the root **and** in `ee/`. Worth stating because nothing else would have
  established it — CI passes `--locked` only when installing `cargo-deny`, never
  for the workspace build, so a stale lock is invisible to a green run.
- **The daemon's mesh event channel (`main.rs:1407`) stays unbounded.** It was the
  memory-side amplifier of R27, but the producer is now bounded at the gate, so
  bounding the channel would only add a lossy path for audit events.
- **A pool row already persisted with a non-finite value now fails `decode_pool`.**
  Known consequence, recorded rather than expanded — exactly as a
  `measured_at_concurrency == 0` row already behaves.
- **One assertion deliberately not made in M2:** the `Location` header does not
  survive to the axum client. `dispatch::respond` shapes that edge to status +
  content-type by design; orthogonal to R5 and left alone.
- **The `config.toml` a splice run damaged has been restored.** R36's pre-fix
  splice, exercised from a tempdir test, wrote to
  `~/Library/Application Support/proxenos/config.toml` — a directory no test named
  — and stripped its `http_listen` key. That *was* R36's write half observed live,
  and the strongest single piece of evidence in Group F. The authoring session
  could not repair it (writes outside the worktree were sandbox-blocked); it has
  since been restored to `http_listen = "127.0.0.1:8645"` with the damaged version
  kept beside it as `config.toml.pre-restore.bak`. Nothing further is owed.
- **A live-tier test was found flaky, on a tree that could not have caused it.**
  `live_vm_oom_classified_memory_limit_exceeded` failed both nextest tries during
  the integration merge of the group that touches **no file in
  `proxenos-sandbox`**. A re-run of the identical commit went fail-then-pass:
  three of four attempts on one unchanged tree failed. The cause is a race the
  supervisor's own doc comment declares — the exit path must read the VMM scope's
  `memory.events` before systemd garbage-collects the emptied transient scope, and
  losing it makes a real OOM kill record as `BackendError(…signal: 9…)`. Recorded
  as `docs/future/0085`, including the production half: the misclassification is
  not confined to CI.
- **The odin outage, and which readings were retaken.** The devbox was unreachable
  09:50–10:25Z — a `cargo mutants` sweep on `proxenos-sandbox` ran
  `assets/base-image/build.sh` in eight mutant trees at once (load 109, sshd
  unable to fork). Two of Group F's observations fell inside that window and were
  **both redone on the recovered box**: the containerized app lane (re-run after
  `cargo clean -p proxenos-app`, so the compile is genuinely post-recovery) and
  the R37 `systemctl` probe. No verdict in this batch rests on a measurement taken
  during the outage. The unmechanized "one gate at a time" rule that allowed it is
  now `tools/fleet/fleet-lock.sh`.

### Verification

Every PR: `scripts/gate.sh` full on macOS, and on native Linux where the
surface `cfg`-outs there. Mjolnir for the Windows arms (M6's HCS half, M12's
R39). `check-third-party-drift.sh` where a vendored tree moved. Every panoptest
run passed `root` + `expected_branch` from its own worktree and asserted
`root_source: "call"` — recorded in each PR body, because a fork that omits it
gets a real run with a confident verdict about a different checkout.

M4 additionally got a mutation sweep on `policy.rs`: 46 generated, **45 caught,
0 missed**, 1 unviable. M1's equivalent was attempted and abandoned — see
`feedback` in the PR: `cargo mutants` on `proxenos-sandbox` runs
`assets/base-image/build.sh` (a podman image build) in *every* mutant tree, and
at `-j 8` it wedged the devbox. M1 rests on seven independent hand-splices plus
a four-cell matrix that varies Landlock availability at the LSM itself.

### The pre-merge review round (2026-08-20)

Before #235 merged, a fresh-view pass ran over the WHOLE branch — not the
findings list, the artifact — and the confirmation pass over its result ran back
against the tree. The point of the loop is that neither side is trusted alone: a
context-heavy implementer knows why every line is there, and a reviewer with no
such investment reads what the lines actually say.

Nothing here is a regression: none of it ever reached `main`.

**Fixed in the round.** Three defects in the branch as it then stood — an
unbounded `child.wait()` inside the Firecracker exit gate (a wedged VMM parked
every concurrent `destroy`); a poisoned-mutex `expect` in the IPC accept
reserve, running inside the daemon's main `select!`, where a panic ends the
process instead of degrading; and a reserve-reopen failure that could classify
`Fatal`, escape the listener, and land in a log-and-continue with no backoff.

**Two decided behaviour changes.** Windows startup reconcile now retries and
then starts DEGRADED (rows stay active, one loud WARN, the daemon starts)
instead of refusing to start behind an AutoStart service that may simply be
slower than login. And `merge_fleet`'s tightened local-collision refusal — which
is right, and which makes a peer's models unroutable for that decision — now
RETURNS its per-merge refusal occurrences to the persistent `FleetView`, which
WARNs on the first of each kind and answers tag 97 with historical totals since
daemon start; the app's Fleet pane labels them as event totals, clears them
across daemon sessions, and renders them in a reserved line.

**Four invariant statements that did not match the code.** One bullet
contradicting itself two paragraphs apart about response headers; "the winner
owns stop + host-state teardown", false for the native-Linux pidfd-exit arm; an
`Arc::ptr_eq` recheck presented as the guard against a substitution a fresh v4
`SandboxId` already makes impossible; and "guaranteeing the queued peer can be
adopted", which overstates a best-effort reserve. All four are the symptom
`future/0079` names: the doc lint verifies that identifiers RESOLVE, and every
identifier in all four sentences did.

**Two tests that could not have failed.** Nothing exercised the `ExitGate` race
the gate exists to close — the added tests never touched it, and the existing
test door enters below both lock acquisitions. And `accept_resilience.rs` had
dropped its rejection-count assertion, leaving the reserve-reopen backoff branch
with no integration coverage. Both are now proved to discriminate by splice:
removing the `destroy_owns_cleanup` recheck yields two terminal audit events
(`["sandbox.destroyed", "sandbox.unexpected_termination"]`) instead of one;
making the reserve surface a non-exhaustion error makes the accept escape as
`Fatal` instead of backing off.

**Six things tracked, not fixed** — `docs/future/0086`–`0091`: the
supervisor-owned Linux exit that leaks container state; a `destroy` that loses
the race recording nothing about the operator who asked; `Killed { signal: 9 }`
written whether or not either kill path worked; the five sandbox-side accept
loops that never got the listener's hardening; `HelperClient::call`'s missing
timeout under the gate; and `remote-gate`'s login-profile reload plus its
staging-tree leak.

### The second exchange

The reviewer read the follow-up round's own 44-file delta and found two holes in
its reasoning, both closed before merge.

**The degraded-start rationale did not hold.** That decision justified itself
with "the surviving UVMs are exactly what a running daemon can be told to clean
up" — and after a restart `active_vms` is necessarily empty, so `destroy()` hit
its `None => Ok(())` arm and reported success without addressing the helper or
terminating the row. The sentence the decision rested on was false about the
code the same commit shipped. Reconcile now retains every degraded row in a
process-local survivor registry (parseable rows keep their GUID, every row gets
a per-row cleanup mutex), and `destroy()` falls back to it: it rechecks entry
identity, retries the helper for an addressable survivor, leaves the row ACTIVE
and returns an error if that retry still fails, and writes the terminal row plus
audit exactly once when it succeeds. No registry lock is held across a helper,
store, or audit await.

**The refusal counters were labelled as objects, not events.** `merge_fleet`
runs per routing decision over a snapshot rebuilt per request, so one persistent
collision contributes an occurrence forever — but the pane called them distinct
refused views and pools, and kept its last-good value across a
connected→connected session replacement, so one daemon's totals could render
under another indefinitely whenever the new read failed. Every wire, code, doc
and UI surface now calls them historical occurrence totals since daemon start,
the pane clears them on any session change and discards a response that lands
after its session was replaced, and a concurrent-accumulation test pins the
atomics.

**And three guarantees were still stated wider than their implementations.** The
`ExitGate` serializes terminal row/audit ownership, not every stop and reap;
Firecracker's split wall-clock path can now signal, release the gate, and be
signalled again by a concurrent `destroy()` before the reap (safe under the
start-time identity check, but no longer "exactly one signal"); and
`CLAUDE.md`'s "nothing unbounded runs under the gate" was globally false —
Windows `destroy()` holds its gate across `helper.shutdown_uvm().await`, which
is `future/0090`, filed in the same round. `future/0088` is re-rated **medium**
on the same reading: a failed Linux kill leaves a confined but live process
after its active entry and row have been retired, which is more than a wrong
reason string.

Ratifying those semantics surfaced one more, filed as `future/0092`: the
refusal surface counts EVENTS and names nobody. The totals grow per decision
rather than gauging distinct collisions, and the first-occurrence WARN carries
only a count — the offending peer and id live in `merge_fleet`'s `debug!`, one
log level down. Filed rather than fixed because the recovery path works and
works *because* the collision is persistent (raise the level, issue one
request, read the identity), and because the identity-keyed shape that answers
both would move the tag-97 sub-message, two normative docs and the pane
together. Recording that boundary before it hardens is the point.
