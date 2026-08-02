# Repo-wide correctness hardening — PRD

> **Status:** OPEN — authored 2026-08-01 from an adversarial audit run on
> `byzantion/phase-10`. Not scheduled against a phase; the milestones below are
> independently landable and deliberately ordered by blast radius.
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
instructed to kill it. 110 raw findings; this PRD carries the repo-wide subset.
Verification state is recorded per item — `confirmed (read)` means the deciding
code was read directly and the chain reproduced; `converged (N)` means N lenses
that could not see each other landed on the same defect.

The tree was clean going in: `cargo clippy -D warnings` green on the workspace,
the mesh-feature crates, and `ee/`; all test lanes passing (ipc 20, mesh 75,
agora 65, daemon 91, ee 91). Nothing here is a lint or a failing test. Several
items are *actively pinned in the wrong shape* by existing tests, which is called
out where it applies — those tests must change alongside the code, and the
changed test is the regression evidence.

Explicitly **not** in scope: release-engineering items (they have their own
checklist), documented deferrals in `docs/future/`, missing features, and style.

### ⚠️ Verification is uneven — read this before triaging

The run ended by hitting the session usage limit: **154 agents, 99 completed, 55
errored**, and the failures were not distributed evenly. Every failure was a
*refuter*, and almost all of them were the **repo-wide** lenses —
`r-sbx-linux`, `r-sbx-fc-p9`, `r-sbx-avf`, `r-windows`, `r-store`, `r-creds`,
`r-audit`, `r-caps`, `r-endpoint`, `r-routing`, `r-backends`, `r-mesh`,
`r-meshcert`, `r-ipc`, `r-recipes-net`, `r-app`, `r-crosscut`.

Net effect on confidence:

| Bucket | Confirmed | Refuted | Unverified |
|---|---|---|---|
| phase-10 (the separate worklist) | 47 | 8 | few |
| **repo-wide (this PRD)** | **8** | **3** | **most** |

So most findings in this document carry the *finder's* evidence and my own reading
where I did it, but **not** an independent adversarial check. That matters,
because in the phase-10 bucket — which did get verified — the refuters overturned
8 findings, including two I had personally confirmed by reading. A similar
fraction here should be assumed wrong until checked.

Practical guidance: **verify before fixing**, especially M1 (I read `fc_shares`
myself, so that one stands), M4 (a spec decision either way), and M6's
`arcbox-vz` item (flagged in-place as needing confirmation). Re-running just the
verification is cheap relative to the finding pass — the finders are all cached,
so `Workflow({scriptPath, resumeFromRunId})` in the same session replays them for
free and re-runs only the dead refuters.

Two further caveats on the verdicts that *did* land: the safety classifier was
unavailable when reviewing the `r-audit` and `r-creds` refuters, so their output
warrants an extra look; and two refuter agents wrote scratch tests into the tree
despite read-only instructions (captured, run, and reverted — `git status` clean).

## Decision

Fix the defects below. They are ordinary bug fixes against existing normative
text — in almost every case the doc is right and the code is wrong, and the fix
is to make the code match. Three items are genuine spec ambiguities and are
flagged as **decide first**; they must not be "fixed" by picking the convenient
side.

**No new dependencies.** No new IPC tag, no new audit kind, no migration, no new
capability. Two items touch `third_party/p9` (already vendored via
`[patch.crates-io]`) and one touches `third_party/arcbox-vz` (already vendored);
both are existing patch surfaces, so neither is a new divergence.

Normative specs touched: `invariants.md` (the p9/landlock fail-closed claim, the
ADR-0027 symlink-containment claim, the llama.cpp `model_variant_id` rule, the
endpoint byte-for-byte pass-through claim, the Windows "pipe ACL is the access
boundary" claim), ADR 0027, the three-keys-kept-distinct rule (ADR 0011/0015, see
M13), `IdentityStore`'s `uid_or_sid` contract (see M12), and
`docs/prds/v1.0/phase-3-network-policy.md` (self-inconsistent on empty `ports` —
see M4).

### Data inventory — no new data stream

This change collects, stores and transmits nothing new. Two items *remove*
unintended existing flows; they are listed because the flow exists today, not
because the fix creates one.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Anthropic API key on a followed redirect (**removed by M2**) | plaintext `sk-ant-api…` in an `x-api-key` header | daemon → configured backend host → **any host that backend redirects to** | nowhere on our side; unbounded at the third party | today: re-sent once per reconcile pass (30 s default) and once per dispatch, indefinitely. Ended by M2. |
| Prompt body on a 307/308 redirect (**removed by M2**) | full inference request body | daemon → backend → redirect target | nowhere on our side | today: per request. Ended by M2. |
| `model_variant_id` carrying a host filesystem path (**removed by M9**) | Windows username + model directory layout | pools table → endpoint `/v1/models` → app → **every mesh peer** via `cross_node_view` | `pools` table, durable | today: until the pool is removed by a probe. Ended by M9 (basename only); existing rows need a re-probe to be rewritten. |

### Custody table — credential and key custody are in scope (M2, M13)

Covers the resolved backend secret on the two paths M2 changes, plus the mesh key
slots M13 concerns. Nothing about custody *changes* — the table records where the
material is today and which step each milestone closes.

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| At rest | OS keyring (`PRODUCTION_SERVICE`) | encrypted by the platform store | the daemon's user |
| Resolution | `Broker::resolve_for_daemon` cache | `Zeroizing` heap buffer | daemon process only |
| Adapter / dispatch borrow | `Option<&Secret>` borrow | plaintext in process memory, redacted `Debug` | daemon process only |
| On the wire to the configured backend | `x-api-key` / `Authorization` header | plaintext over TLS | the operator-configured backend host |
| **On the wire after a redirect (today)** | same header, replayed | plaintext over TLS | **any host the backend names** — this is the step M2 removes |
| Audit | `credential.resolved` | consumer + backend id only, never the secret | anyone with audit read |
| Mesh transport seed (M13) | `<state_dir>/mesh/*.key`, 0600 (owner-only DACL on Windows) | 64 hex chars = a 32-byte Ed25519 seed | the seat's own user |
| Mesh capability seed (M13) | `<state_dir>/mesh/capability.key`, 0600 | same encoding — which is why one can be fed to the other's constructor | the seat's own user |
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
and an advisory alongside M1/M2. M13 tightens what a ceremony request may declare,
so a previously-accepted malformed request will now be refused; the release note
should name that so an operator who hits it knows it is deliberate. Everything else
is invisible to users.

---

## M1 — the 9p filesystem boundary fails open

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

**R2 — ADR-0027 symlink containment is bypassable by chaining two admitted links.**
`third_party/p9/src/server/mod.rs:889-902` · **high**. The containment walk scores
every non-`..` target component as `+1` depth without stat'ing it, so a component
that *is* a previously-planted symlink to an ancestor is scored `+1` while it
really contributes `−1` — a two-level error per hop. `Tsymlink(dir, "p", "..")` is
admitted by design (depth 1 → 0). `Tsymlink(dir, "esc", "p/../secret")` walks
lexically to depth 2, never negative, and is admitted — but resolves outside the
share. Each admitted link is a fresh building block, so k iterations reach `/`.
The operator's own `grep -r`/`tar`/backup over their workspace then follows it.
This is *not* the recorded rename-TOCTOU residual — no rename is involved. The
test suite pins the four escapes it thought of and has no chained case. **Fix:**
stop scoring lexically — resolve under containment (`openat2` with
`RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS` relative to the retained root fd, or a
component-wise `O_PATH|O_NOFOLLOW` walk), keeping the absolute-target and
out-of-root-parent-fid checks as cheap pre-filters. ADR 0027's security claim has
to be restated to whatever the fix actually delivers.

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
create (test with the probe forced false); a chained-symlink escape is refused and
has a regression test; a fid flood is refused with EMFILE past the ceiling.

## M2 — credentialed requests follow redirects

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

**R27 — the coordinator snapshot source has no dedup or rate limit** · **high**:
unbounded remote-driven appends to the audit chain. **R28 —
`stripped_hint_warned` grows without bound** from directory-supplied non-member
peers · **medium**. **R29 — the fleet directory is replaced wholesale by whichever
coordinator answered last** · **medium**.

## M9 — backend adapters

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

**R36 —** the Settings inference-endpoint toggle reads and writes the **default**
state dir, not the connected daemon's (medium). **R37 —** Linux launch-at-login
reports unit-*file* existence as "registered" rather than systemd enablement (low).
**R38 —** a failed connect/refresh leaves `daemon.status` stale, so the UI reads
"connected" with no session (low).

## M12 — the IPC listener's identity and ownership story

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

**R40 — UDS bind unlinks and steals a live daemon's socket.**
`crates/proxenos-ipc/src/listener.rs:137-153` · **high**. The `EADDRINUSE`
recovery unlinks and rebinds on the stated premise that "the caller's daemon-state
lockfile is what makes that safe". The premise is false: the lock is
`<state_dir>/daemon.lock` (state-dir scoped) while `default_socket_path(uid)` is
`${XDG_RUNTIME_DIR}/proxenos-<uid>.sock` and takes no state dir. So a second daemon
with a *different* `--state-dir` acquires a different lock, succeeds, unlinks the
first daemon's **live** socket, and rebinds. Both daemons' `socket-path` discovery
files then name the same path, so every client silently connects to the second
daemon — different store, different sessions, different credentials — with no error
on either side. `Drop` then unconditionally removes the path, leaving the first
daemon running and permanently unreachable with no log line.

This is directly reachable from the repo's own dogfood setup: the selfhost daemon
runs with `--state-dir $SELFHOST_HOME/state` while a dev `proxd` uses the default,
and neither the launchd plist nor the systemd unit sets `XDG_RUNTIME_DIR`/`TMPDIR`.
That only the smoke-test path isolates it is evidence the collision is known but
unhandled on the real path. **Fix:** derive the socket path from the locked
resource (`<state_dir>/daemon.sock`, or a state-dir hash when a short AF_UNIX path
is needed); probe with `connect()` before unlinking and refuse if it answers;
record `(dev, ino)` at bind so `Drop` only removes its own socket.

**R41 —** `accept_unix` propagates transient `accept(2)` errors while tokio leaves
readiness set, so the daemon accept loop busy-spins · **low**.

**Acceptance:** on Windows, a second local account cannot open the host pipe, and
`uid_or_sid` carries a real SID; on Unix, starting a second daemon with a different
state dir neither steals nor deletes the first's socket.

## M13 — ceremony v3 admits cross-member key-slot unification

`ios/ProxenosRoot/ProxenosRoot/CeremonyRequest.swift:217-239` · **high**.

The decode keeps two independent sets (`endpoints`, `capabilities`) and checks
`capability_pubkey != endpoint_id` only *within* a member. Nothing rejects setting
member A's `capability_pubkey` to member B's `endpoint_id` — and endpoint ids are
public (they ride every snapshot and render in the Fleet pane). All four existing
guards pass, `verify_cert` admits the cert, and the phone's diff screen shows only
`prefix(8)…→prefix(8)…`, so the operator cannot see that the new value is another
member's endpoint.

Consequence: the transport keyfile is 64 hex chars encoding the 32-byte Ed25519
seed, which is exactly the input `CapabilityKey::from_seed` takes. So whoever holds
B's transport secret can mint capability envelopes that `verify_envelope` accepts
as issued by **A**, yielding `Requestor::FleetPeer { device_uuid: "A" }` with A's
grants on every seat. That defeats the "three keys kept distinct" rule (ADR
0011/0015) at the composition layer.

**Fix:** reject any request where a `capability_pubkey` appears in the `endpoints`
set (or vice versa) across the whole member list, not just per-member — and
enforce it authoritatively in `proxenos-mesh-cert` at mint, with the phone check
staying loud pre-validation per the existing discipline. Render enough of the key
on the diff screen (or a named collision warning) that the operator can see it.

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

0. **Re-run the dead refuters first.** `Workflow({scriptPath, resumeFromRunId:
   'wf_a0b70c92-09c'})` in the originating session replays all 33 finders from
   cache and re-runs only the 55 that died, so this costs verification tokens
   only. Do it before sizing anything below — on the phase-10 bucket the same
   pass overturned 8 findings. Acceptance: every item in this PRD carries a
   verdict, and refuted ones move to the section above.
1. **M1 — the p9 boundary.** Acceptance: with the landlock probe forced
   unavailable, a writable `Bind` is refused at create and no unconfined server is
   ever spawned; a chained two-symlink escape is refused, with a regression test
   alongside the existing four; a fid flood is refused past a ceiling. Devbox-run,
   since the privileged path cfg-outs on macOS.
2. **M2 + M2b — credential egress and rotation.** Acceptance: a test backend
   answering 302 to a second host produces no second request from either client
   and the dispatch path returns the 3xx verbatim; and an enroll→rotate→read
   round-trip through the *stored* reference returns the new bytes with no second
   keychain account created.
3. **M3 — panics and caps.** Acceptance: `[]`, `1`, `"x"`, `true` on the mesh
   inference plane each return a typed refusal and the serve loop survives; an
   over-cap body returns a flavor-correct error; an out-of-range `ttl_seconds`
   returns `bad_request`.
4. **M4 — decide, then fix.** Acceptance: a written decision (ADR if it changes
   the lattice's meaning), `is_subset_of` and `admits` agreeing on every case in a
   shared table, both mirror cases asserted, and the PRD's self-contradiction
   resolved in the same commit.
5. **M5 — routing.** Acceptance: a pool reporting NaN/Inf throughput never ranks
   above a finite one, asserted at both ingest and comparator.
6. **M6 — one cross-backend lifecycle test**, then the individual fixes under it.
   Acceptance: for all four backends, post-`destroy` leaves no registered egress
   policy, no live listener, no retained nonce; identity-checked kills everywhere a
   kill exists.
7. **M12 — listener identity.** Acceptance: the Windows pipe is SDDL-scoped and a
   second local account is refused; `uid_or_sid` carries a real SID; a second
   daemon with a different state dir neither steals nor deletes the first's
   socket. The Windows half is Mjolnir-gated (the lane is clippy-only in CI).
8. **M13 — ceremony key slots.** Acceptance: a request unifying one member's
   capability key with another member's endpoint id is refused, on the phone and
   authoritatively at mint, with a fixture pinning the refusal.
9. **M7–M11** as ordinary follow-ups, triaged: fix, or drop if genuinely
   negligible. No "deferred" notes.

## Before submitting — hard-requirement check

- [x] Every data stream the change touches is a row in the data inventory, and
      every row states a retention duration. (Three rows, all flows the change
      *removes*; no new stream.)
- [x] Key material is in scope (M2), and the custody table covers every step
      including the redirect step the change closes.
- [x] The Disclosure line names where each user-visible change is disclosed, and
      says explicitly which items are invisible.
