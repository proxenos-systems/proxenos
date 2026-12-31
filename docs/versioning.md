# Versioning

> **Status:** Active convention. Recast 2026-07-03 — the `0.x` minor is **decoupled
> from any phase index** (supersedes the 2026-07-02 cross-track-ledger reading and
> the v1.0/phase-10 per-milestone patch experiment; both recorded under "One-time
> artifacts" below).
> **Related:** [`docs/naming.md`](naming.md) (generation codenames),
> [`docs/prds/v1.0/pre-1.0-release-readiness.md`](prds/v1.0/pre-1.0-release-readiness.md)
> (the defer-`1.0.0` decision record). CLAUDE.md carries the short rule; this file is
> the full text + the history table.

## The convention

We follow [SemVer](https://semver.org/): the version reflects API stability and
compatibility, not the roadmap generation. The workspace is **pre-1.0 (`0.x`)** — the
public surface (IPC/proto, broker/sandbox APIs) is still changing, which is exactly
what `0.y.z` signals — and every crate inherits the number via
`version.workspace = true`.

Within `0.x`:

- **A phase close bumps the minor, once.** The bump lands in the phase's closing
  commit (the merge to main), whichever track the phase belongs to. The minor is a
  **monotonic progress marker, not a phase index**: `0.14.0` means "one phase closed
  after `0.13.0`," nothing more. The phase↔version map is the table below — never
  arithmetic on the digits.
- **Patches (`0.N.x`) are fixes / docs / housekeeping** between phase closes. Never
  bump per milestone — a workspace bump dirties every crate (a full rebuild), so
  bumps stay rare and land at natural release points.
- Nothing in code reads the digits beyond monotonic ordering: the app updater and the
  Linux daemon-refresh guard need only "newer than"; `tools/selfhost` stamps builds by
  git SHA. A bump therefore has exactly five obligations — stay monotonic, update the
  CLAUDE.md citation in the same commit (see "CI lockstep"), assemble the
  `changelog.d/` fragments into the version's CHANGELOG section in the same commit
  (`node tools/release/changelog.mjs assemble <version> <date>`; `tracker.mjs lint`
  is red until that section exists) and fold the rulings-ledger fragments beside it
  (`node tools/release/rulings-fold.mjs fold`; a bump made on an integration branch
  leaves this fold to the next bump on `main`; `docs/decisions/pending/README.md`),
  leave the closing merge's bundle producers green (below), and, at release time,
  match a `v<version>` git tag.
- **A version rev's close includes its artifacts** (rule added 2026-08-23). The three
  bundle producer chains (`proxd-artifact-linux`, `guest-image-macos` →
  `proxd-artifact-macos`, `guest-image-windows` → `proxd-artifact-windows`) run on
  demand since 2026-10-14 (operator ruling; before it they ran on every merge to
  main): a `workflow_dispatch` of `ci.yml` on `main` runs them, for the commit at
  main's tip. On the merge that carries a version bump, dispatch them
  (`gh workflow run ci.yml --ref main`) while the bump is still main's tip; the close
  is not claimed until that run's three producers are green. GitHub cannot gate the
  merge on post-merge jobs, so the close is CHECKED, not recorded:
  `tools/release/verify-close.sh <version>` finds the bump's merge commit from git and
  its CI dispatch runs (a version closed before 2026-10-14: its push run), and exits 0
  only when one of those runs has all three producers succeeded (a failed or cancelled producer: delete
  that run's artifacts, `docs/build/release.md` §3, then re-run all its jobs,
  `gh run rerun <id>`, which rebuilds the same commit, and not with `--failed`, since
  the bundle jobs refuse sources of an earlier attempt; a
  fix-forward commit is not the bump, so if the bump can no longer be built, the
  operator decides how the version closes). Each `main` commit has its own CI
  concurrency group per event, and a dispatch never cancels another, so neither a
  later merge nor a second dispatch can cancel a bump's producers — a merge did
  before (2026-09-25: merging #396 cancelled 0.27.1's merge run, closed by re-running
  its producers). The point is that, since this rule, every version is built into
  attested bundles on all three platforms before its close is claimed. CI keeps
  them for 3 days. A tagged release keeps the Linux bundle and the two apps, and
  the Windows bundle once `.github/release-windows.txt` says `ship`. It holds no
  separate macOS `proxd` bundle. What it does not hold has no lasting copy.
- **A phase close triages its owed items first** (rule added 2026-10-17): before
  the capstone's evidence collection, `node tools/tracker/tracker.mjs triage
  <track>/<phase>` lists them and the operator rules each fate (Fixed ·
  Follow-up · Accepted · Promoted); the bump commit marks the dir `Closed` at
  the new version beside its row below. `tracker.mjs lint` refuses an item
  still `Owed` in a closed dir, and the next close refuses a Follow-up left
  open (`tools/tracker/README.md` "The close triage").
- **A phase close's docs commit runs `tools/context-footprint/measure.py --claude-md
  --since <the previous close's bump commit>` and moves that phase's subtree headlines
  into its `.claude/rules/` file** (rule added 2026-09-16), reading the per-section
  growth report to find them, so CLAUDE.md sheds a closed subsystem's rules instead of growing.
- **Released bytes are unique per version** (rule added 2026-08-23). Anything
  distributed *as* "the build of version V" — a tagged `release.yml` artifact, or a
  fleet-wide install treated as V's release — is ONE set of bytes; shipping different
  bytes under the same V requires the patch bump first. Ordinary dev bundles are
  exempt by construction: they are identified by git sha
  (`proxd-<os>-<arch>-<sha>.tar.zst`), many shas legitimately share a version between
  closes, and the sha stamp — not the version — is their identity. The branch-bundles
  lane (unattested, sha-identified, opt-in; PR #281) is never a release vehicle.

**`1.0.0` is the first stable public release** — NOT mere feature-completeness
(reached at `0.8.0`). We deliberately stay `0.x` until the first external party we
make an API-stability promise to; cutting earlier freezes the surface for no consumer
(decision + trigger: `docs/prds/v1.0/pre-1.0-release-readiness.md`). **That cut also
ends this entire `0.x` convention**: after `1.0.0`, strict SemVer — breaking → major,
compatible feature → minor, fix → patch.

## Roadmap generations ↔ SemVer

Roadmap generations align with SemVer releases by design, so the two read together:
**v1.0** (generation Α, "argos") ships as **`1.0.0`**; **v1.1** (Lemonade) / **v1.2**
(vLLM) are backwards-compatible additions → **`1.1.0`** / **`1.2.0`**; **byzantion**
(generation Β, mesh) is the next major generation → **`2.0.0`**. The generation
codename names the roadmap generation ([`docs/naming.md`](naming.md)); the SemVer
version is what ships. Dev-time `0.x` numbering is orthogonal to this mapping.

## Why the minor is decoupled

Through v1.0 the minor doubled as a phase ledger — `0.N.0` meant "v1.0/phase-N
closed" — which was self-explanatory while v1.0 was the only product track. Byzantion's
phases restart at 1, but the version cannot go backwards, so an owner call (2026-07-02)
first continued the count cross-track (byzantion/phase-1 → `0.13.0`). That kept the
ledger's mechanics but lost its point: reading `0.13.0` as "byzantion/phase-1" needs a
lookup table either way, and the digits now suggested a meaning they no longer carried.
Recast 2026-07-03: the ledger reading is **retired as of `0.12.0`** (v1.0/phase-12,
the last version where minor = phase number held). From byzantion on, a phase close
takes the next minor and the mapping lives in the table below. The change is
deliberately the reversible direction — it emits the same numbers the ledger would
have; only the documented meaning changed.

## Phase ↔ version table

Append-only; a phase-closing commit adds its row (patch batches extend or add a patch
row). Close detail lives in the phase summaries / PRD as-builts / commit bodies.

| Version | What it marks |
|---|---|
| `0.0.1` | foundation/phases 1–2 close (identity, capabilities) |
| `0.0.2` | foundation/phase-3 close (credentials) |
| `0.0.3` | v1-prelim housekeeping (the foundation → v1.0 boundary) |
| `0.0.4` | doc census / housekeeping |
| `0.1.0` | v1.0/phase-1 close (pool registry) |
| `0.2.0` | v1.0/phase-2 close (oMLX adapter) |
| `0.3.0` | v1.0/phase-3 close (network policy) — stamped at v1.0/4.5; see one-time artifacts |
| `0.4.0` | v1.0/phase-4 close (harness recipes) |
| `0.5.0` | v1.0/phase-5 close (hosted adapters) |
| `0.6.0` | v1.0/phase-6 close (routing engine) |
| `0.7.0` | v1.0/phase-7 close (unified inference endpoint) |
| `0.8.0` | v1.0/phase-8 close (control-plane app + distribution) — v1.0 feature-complete |
| `0.8.1`–`0.8.2` | patches: the 8r cleanup; CI/CD housekeeping |
| `0.9.0` | v1.0/phase-9 close (LM Studio backend) |
| `0.10.1`–`0.10.4` | v1.0/phase-10 (Linux app + AppImage) — per-milestone patches; the retired experiment |
| `0.10.5`–`0.10.8` | patches: Linux-app polish; sandbox-capable selfhost; PR #41 remediation; pre-1.0 release readiness (the defer-`1.0.0` decision) |
| `0.11.0` | v1.0/phase-11 close (Pi + OpenCode harnesses) |
| `0.12.0` | v1.0/phase-12 close (Windows-native HCS sandbox) — last ledger-read version |
| `0.12.1` | patch: post-phase-12 docs de-risk (`future/0031` Path B) |
| `0.13.0` | byzantion/phase-1 close (mesh transport) — the first decoupled minor |
| `0.14.0` | byzantion/phase-2 close (fleet coordination: agora, the base coordinator; the durable-root graduation) |
| `0.15.0` | byzantion/phase-3 close (cross-machine identity & audit: `Requestor::FleetPeer`, the signed capability envelope; the m34 capstone — the fleet at epoch 5) |
| `0.16.0` | byzantion/phase-4 close (fleet-aware routing: cross-node pools P2P, the locality split, `proxenos/inference/1` consumed — the mesh inference data plane; the m44 capstone `results/M4.4.jsonl` PASS) |
| `0.16.1` | patch: post-phase-4 housekeeping — the copyright-holder flip to **Proxenos Systems PBC** (RSPA §2 assignment, executed 2026-06-22), the CI holder-line check, the author-identity + SSH-signing switch |
| `0.17.0` | byzantion/phase-5 close (fleet discovery & the embedded coordinator: mesh-cert format v2 — the authorized-relay ceiling + domain separation; coord serving in proxd under the ZDR guard; the m55 capstone `results/M5.5.jsonl` PASS on all 12) |
| `0.18.0` | byzantion/phase-6 close (fleet UI: the mesh-status read — tag 98; the Fleet pane; the relay-selection editor — `future/0043` §2; ceiling-only ceremony compose; the m65 capstone, macOS + Linux) |
| `0.18.1` | patch: the adversarial-review fix batch — sqlx `Transaction` guards replace the raw `BEGIN IMMEDIATE` idiom (cancellation safety); `AuditLogExt::append_or_log` closes the silent audit-discard tier (23 sites); the app's `http_listen` toggle ports to `toml_edit` (the line-strip idiom corrupted `[mesh]`-bearing configs — daemon-bricking); the IPC decode-error classifier pinned by test; dispatch rustdocs + `DispatchCtx`; the shared `proxenos_types::hex`; `[workspace.lints]`; futures 0047/0048 record the deferred twin-dedup + decomposition refactors |
| `0.19.0` | byzantion/phase-7 close (the Windows seat: the `future/0047` control-host extraction, `future/0036` custody discharged in full, mesh on Windows + the hosted `windows` CI lane, the m74 capstone — Mjolnir a permanent fleet member at epoch 14, both inference directions) |
| `0.19.1` | patch: the vLLM backend (a byzantion-arc feature-bearing patch item, `vllm/M1`–`M4` — the `0.10.5` precedent): `VllmAdapter` (third local engine, first CUDA-class GPU server backend; dual-flavor, `Pinned` always-`Resident`, probe-attached Bearer, the first local adapter on the 401-retry-once path), the `flavor_admits_kind` silent-unroutability fix + guard, the quantization-parse hoist, dated live fixtures (`vllm-2026-07-16/`, LoRA arm verified), and the recorded Odin flagship (in-sandbox Claude Code 2.1.212 → vLLM `/v1/messages` on gpt-oss-120b + the Pi OpenAI arm); kinds stay 51, zero wire change, no new dep |
| `0.20.0` | byzantion/phase-8 close (the Firecracker micro-VM tier: the third VM twin behind the frozen registry, capability-scoped isolation tiers, the seeded harnesses VM-isolated on Linux, the m85 Odin flagship; ADR 0023) |
| `0.21.0` | byzantion/phase-9 close (writable workspace across the board: host-visible writable role mounts on all four backends — Firecracker 9p-over-vsock on the 52003–52006 mux range, HCS Plan9 shares + the VHDX rootdisk (`future/0037` in full, the fat-initramfs arm removed), the audited mount record on both payloads, the `allow_writable_binds` capability axis (9.11); both recorded flagships — Odin `M9.6` + Mjolnir `M9.10`; ADRs 0026/0027) |
| `0.22.0` | byzantion/phase-10 close (billing & subscription: relay entitlement with zero customer identity — the voucher, the AGPL gate + multi-tenant slots, the first `ee/` crate, the StoreKit-in-Root rail; ADR 0028) |
| `0.23.0` | gortyn/phase-1 spike close (the factor-signed grant plane ratified by execution — ADR 0029 Accepted on the measured G1–G5: one shared verify path at the three enforcement points, offline verification inside an empty netns, install-triggered teardown at 3.9 ms via the new sweep wake and inverse-order admission recheck, ledger correctness under race + restart, narrow-only mint refusal; evidence `results/M1.1-d.jsonl`. The closing event is the SPIKE per the ratified Chunk-D roadmap — the phase-1 PRD stays OPEN for the ceremony-v5 phone increment, Chunk E) |
| `0.24.0` | gortyn/phase-1 close (Chunk E, the ceremony-v5 phone increment: v5 decode + replay digest, the signer-owns-seq baseline/engine/GrantDiff with the both-floors restore gate, the approval surface with the words policy, the on-phone re-derived byte-identical Swift grant vectors, the grant-ceremony runbook — then the REAL-fleet ceremony: grant set seq 1 installed fleet-wide at epoch 19, G6's human-mediated baseline evaluated at 17.3 minutes, the M5c restore gate's first real-device firing resolved by its designed reconciliation; zero descopes; per-item close texts in the phase-1 PRD header + §Spike gates; evidence `results/M1.1-d.jsonl` + `results/transcripts/M1.1-e-*`) |
| `0.24.1` | patch: the repo-correctness hardening batch (`docs/prds/repo-correctness-hardening.md` CLOSED — eight PRs off `main`, one bump, the `0.18.1` precedent). The critical: the Firecracker 9p share plane's create-time gate was a `/proc/sys/kernel/osrelease` parse, so a >= 5.19 kernel with Landlock genuinely unavailable served a hostile guest an unconfined 9P2000.L server at daemon-euid — the gate now asks the LSM, the ABI floor is v1 not v2, and the serving thread closes the connection on any non-enforced ruleset. Plus: the fid table bounded on both insert paths with the descriptor budget that makes the ceiling mean anything; the empty-`ports` lattice made to agree with `admits` per protocol; no HTTP client follows a redirect; the sandbox lifecycle cluster (identity-checked kills, complete teardown on every exit path, AVF start serialization, kernel-cmdline literal validation); egress head deadline + concurrency cap; the Windows host pipe SDDL-scoped with real peer SIDs. 38 of 40 audited findings fixed plus six the re-verification sweep added (N1–N6); R23's durable half and N6 deferred by decision, both recorded in the PRD close |
| `0.25.0` | gortyn/phase-2 close (gortyn/2.4, the real-fleet evaluation: two phone-rooted ceremonies — epoch 20 / grant seq 2 with fulla's join and the validity refresh, epoch 21 / seq 3 the steady-state set whose one omission was the revocation gate; four Linux/macOS seats made loopback-only behind the mesh under a two-path dead-man — thor created that way, odin/fulla/frigg flipped; stock ssh/scp/sftp/rsync/VS Code through the bridge in both directions incl. CGNAT, the mid-session flip, a revocation run whose target install and served-close audit appends sit 0.527 ms apart on one chain — install after the wake, close after the teardown; G4(a) RATIFIED ≤ 250 ms, instrument-qualified — with the dialer's exit recorded on its own clock, never differenced, cold/warm dial and interactive RTT on the real pair direct and through fsn1 — sixteen criteria evaluated, thirteen met, three proposed brackets retained unmet as findings, verdict FINDINGS, `docs/prds/gortyn/results/M2.4.jsonl`; the eight collection-time tool fixes, ADR 0031's born-at-v2 answer, the competitive one-pager, `future/0102`). |
| `0.26.0` | gortyn/phase-3 close (gortyn/3.4, the real-fleet close of the sandbox ssh-agent door: the pure protocol core with its fuzz lane and security review (3.1, G2), the Linux daemon door with decision 9's network path — the injected ssh_config stanza and an OpenSSH-faithful derived known_hosts hardened across four independent-review rounds (3.2, G1 on the container tier and the G3 proposal), the AVF and Firecracker tiers on ONE uniform agent port 52007 with the `SshClientFiles` frame and a guest relay arm (3.3, G1 on both VM tiers), then the seq-4 phone-signed ceremony that first carried `ssh-signing` grants — epoch 22 / seq 4 / 9 members — and mac-dev armed `enforce = "on"` as a standing posture; a sandboxed `claude -p` pushed to GitHub through the operator's own Bitwarden-held key on the AVF tier at `on` and through a second key on the container tier at `off`, and an uncovered destination was DENIED with `no_matching_grant` beside its `grant.denied` and no upstream contact — nine criteria, the seven hard ones met, verdict PASS, `docs/prds/gortyn/results/M3.4.jsonl` + `M3.4-real-fleet.md`, 121 transcripts; G3 RATIFIED at `< 5 ms` instrument-qualified, the enforcement verdict's own cost 62 µs; G1 ratified on the fleet for container and AVF, Firecracker left as the M3.3 rig record; `tools/gortyn-m34/` and the `m34-evidence` gate; `future/0116`). |
| `0.27.0` | gortyn/phase-4 close (gortyn/4.6, the real-fleet close of mesh agent forwarding: the `proxenos/agent/1` tenant born gated — the key-holding seat's `ssh-signing` verdict enforced at every posture for a peer, the requester resolved per request from the connection (4.1–4.2, the two-reviewer security round, SR-1, the measured refusal-row budget); tag 29 and the forwarding door on the container and AVF tiers with the two-host G5 baseline (4.3) and the referenced evidence schema + `tools/evidence` (4.3a); the owner-armed HOST door beside the IPC socket and `enable --identity-agent` (4.4); Windows unchanged on mjolnir (4.5); the early fleet-ops window — epoch 23 / seq 5 — then the close on the real fleet: G5 RETAINED at `p95(added − path RTT) ≤ 5 ms` — 5,482 µs at N = 40 warm, instrument-qualified, the path term a per-peer smoothed proxy (`future/0138`); G6 in both orderings for omission (epoch 24 / seq 6) and device detach (epoch 25 / seq 7, one scratch identity tombstoned), the dialer's attributed `2/grant-revoked` and `2/revoked` closes observed before the held upstream released; the first counted budget spent live — twenty signs `counted = true`, the twenty-first `budget_exhausted` relayed with the connection up; the Checkpoint's scheduled N = 40 across both tiers (KEEP; 134 forwarded signs over 4.6, every one scheduled); the joint demo — R roaming Wi-Fi → tether under a live `ssh <frigg's uuid>.mesh` session signed at odin-dev, 1,782 of 1,782 echoed with a longest gap of 1.6 s, both connections surviving on the relay; fourteen criteria, the eight hard ones met, verdict FINDINGS (G5 alone), `docs/prds/gortyn/results/M4.6.jsonl` + `M4.6-real-fleet.md`, 145 transcripts; the all-sixty close-text audit with 142 sub-obligations pinned before the close (`results/M4.6-pins.md`); `tools/gortyn-m46/` and the `m46-evidence` gate; `future/0138`, `future/0139`). |
| `0.27.1` | patch: the Hermes demo's follow-ups (`future/0148` + `future/0144`, one PR). The seeds' egress drops `*.github.com` for exact `registry.npmjs.org` + `github.com` (the glob admitted `ssh.github.com:443`, so a brokered sandbox could ride a seat's GitHub signing grant), measured from the seeds' own installs and delivered by the `default-recipes-exact-github.seeded` reseed; a guest kernel command line past the kernel's measured 2,047 bytes is refused at create instead of booting without its mounts, with the three VM backends' line assembly moved into one cfg-free module. Also carries, as a patch, what landed on `main` since `0.27.0`: the `hermes` recipe and the breaking `--tier separate-kernel` → `virtualized` CLI rename (CHANGELOG) |
| `0.27.2` | patch: iroh 1.0.1 → 1.2.0, vendored with the path-open-spin fix (`future/0121` part A, one PR). A seat that lost its relay — an fsn1 outage, or its own link dropping — could re-queue one path-open per connection per 333 ms retry until proxd owned several cores, flooded one peer with ~30-byte datagrams, timed out every new dial to it and grew to tens of GB (mac-dev 2026-09-18 and 2026-09-28). `third_party/iroh` is pristine 1.2.0 plus ONE patch (dedup the `pending_open_paths` push), pinned `=1.2.0`, held by the drift check and its new lock-source guard; the `#[ignore]`d `relay_outage_does_not_spin` repro discriminates (178 % reverted vs ≤ 4 % patched), run by hand at each re-vendor. Also carries, as a patch, what landed on `main` since `0.27.1`: the seat-sleep visibility (`host_resumed`, the Fleet pane's host-woke row, the `503` for a model served only by an unreachable peer — CHANGELOG), plus selfhost, codesign and offload-tooling fixes (`git log`) |
| `0.28.0` | gortyn/phase-5 close (gortyn/5.4, the real-fleet close of sandbox → mesh SSH: a recipe's `<uuid>.mesh` declaration — canonical-only, `ssh` on port 22, recipe-only, launched only on a seat armed `on`, which pre-issues an `SshDial` for exactly the declared seats, born INERT (5.1); the sandbox's derived `known_hosts` vouches for a seat only from the host's pin store, the operator's lines contributing `@revoked` alone (5.2); the egress proxy's `.mesh` branch hands a CONNECT to the host door's mesh dialer, verifies against the pins and never writes one, four appended `mesh_*` refusal reasons and a per-sandbox cap of 4 concurrent streams, shipped behind a code-complete security review (no critical or major finding) and a Codex round to CLEAR (5.3); the fleet-ops window — epoch 27 / seq 9, the four `ssh-admission` records re-approved as `…-incl-sandboxes-3` and the first two signing records to serve a sandbox; then the close on the real fleet: leg A on AVF (mac-dev `on` → odin-dev) — the allowed login, the undeclared, `root@`, ungranted-user and unpinned refusals each at its own row, the 5th stream refused `mesh_stream_limit` while four were held — and leg B on the container tier (odin-dev, refused at `off`, then armed for a window → frigg allowed, fulla refused `no_matching_grant`); the live peak 1, so the cap of 4 stands; P5-10's normative text at every site; no new wire field, tag, audit kind or format; verdict FINDINGS (decision 12's `$HOME`-alias hypothesis failed; its `-F` form is the documented answer), `docs/prds/gortyn/results/M5.4.jsonl` + `M5.4-real-fleet.md`, 70 transcripts; `tools/gortyn-m54/`; `future/0162`–`0166`). |
| `0.28.1` | patch: the fleet inference connection leak (one PR). Every `proxenos/inference/1` request left its connection open on BOTH seats: the dial leg dropped its handle without closing it, the serving loop waited for a second stream that never came, and iroh's 5 s transport keepalive stopped the QUIC idle timeout from ever reaping it. Measured in the hermes-daily prove-out (S0 D3 and S1a, PR #458): one connection per request on both seats, and after ~450 an otherwise idle mac-dev proxd ran at 12.5–110.7 % CPU and ~100 MB more RSS; a restart cured it. The fix: the requester closes its connection (`inference-done`) on every exit of the request (a drop guard: clean end, refusal, truncation, client cancel, the caller abandoning it before the header or mid-dial), and the serving seat closes a connection left 30 s with no stream in progress (`inference-idle`), starting that clock only once the requester has ended its side of the last stream, so the close cannot cut a response short. An updated serving seat therefore also reaps a 0.28.0 requester's leftovers. The discriminating test is the daemon two-seat rig's release assertion (both seats' inference-connection count back to 0 before teardown, via the test-only `test-registry-count` feature): with the requester's close spliced out, 4 of its 5 sites fail, and the sweep-kill site passes by design (the sweep closes the connection itself). The mesh `inference_lifecycle` table + proptest and the serving-seat reaper test discriminate their own halves. Also `future/0174` (a backend that stalls mid-response holds its request until the client gives up) and a counted held-connection note in `future/0121` |
| `0.28.2` | patch: what landed on `main` since `0.28.1` (nine PRs). Security (#468, found by code review): a guest mount path is refused at create, registration and launch when it holds a `:`, whitespace, a `"`, a control or any non-ASCII character, is not absolute or not in normal form, is `/` or lies at or under `/dev`, `/proc` or `/sys`, or exceeds 4,095 bytes (a tmpfs at `/x:/` had granted Landlock write access to `/`; a space or a 0xA0 byte could add guest kernel command-line tokens); on the VM tiers a literal env value holding a `"` or a 0xA0 byte is refused, and on Firecracker any non-ASCII literal; each refusal a `bad_request` naming the path or entry, never the value. Firecracker in the Linux bundles (#469): CI builds the guest from the same commit and every Linux bundle, branch bundle and the release AppImage's proxd carry it plus the pinned `firecracker` v1.16.2 VMM, so a bundle-installed seat offers the micro-VM tier given read-write `/dev/kvm`. CLI attach (#459): `sandbox attach` mints its own session-bound exec capability, takes a UUID, prefix or name, gains `--tmux[=SESSION]` (tmux and `ncurses-term` in the macOS, base and Firecracker guest images) and an output filter on by default (`--raw-output` opts out); container and Firecracker sandboxes get a writable `/tmp`; attach works on Firecracker (devpts); `/dev/tty` works on both Linux tiers; a container's devpts is capped at 256 ptys. The app's recipe editor offers CPU and memory sizes bounded by the host and warns before a launch that would over-commit its memory (#463, `future/0177`). Also Bun 1.3.14 → 1.4.2 (#470), licensing hygiene (#455), the local-endpoint guide (#464), `future/0188`/`0189` (#472) and a host-door proptest flake fix (#471). No new audit kind, wire tag or format (CHANGELOG) |
| `0.29.0` | gortyn/phase-6 close (gortyn/6.5, the real-fleet close of Touch ID runtime approval on a local Mac — ADR 0034's screenless tier, Accepted at the close: the 6.0 spike on mac-dev, GO — the Swift helper stands, LocalAuthentication does not see a locked session, the domain-state hash is salted by the code identifier; the factor, INERT — a Secure Enclave key behind `.biometryCurrentSet` with no passcode fallback, spawned as the bare helper `proxenos-approval` beside proxd, enrolled for real on mac-dev (6.1); legibility — the agent's key-comment pointer at `on` and the in-guest refusal notice on `SandboxControlFrame` tag 18 (6.2); the surfaces — the phone's human-in-loop copy, `mesh-root allowance new \| reissue` and the REISSUED row (6.3); the verdict vocabulary, INERT — four appended local-only reasons (41 → 45) and tag 28's recipe-declared `deny \| prompt` axis (6.4a); the ask's lifecycle, dark (6.4b), and the live door (6.4c), shipped behind a code-complete security review and a Codex round to CLEAR; then the fleet-ops window — epoch 29 / seq 11 with the certs-only re-mint riding along, the first allowances composed by `allowance new` (finite K_F, unlimited K_U, the 1-use expiring K_X) — and the flagship at `on` on mac-dev (AVF): nine arms, the finite allowance's four counted asks then `budget_exhausted` with no sheet, the uncovered arms refused `no_matching_grant` with no sheet, and arm 6's approval refused `grant_expired` by the post-answer check — an approval creates no authority; all 35 attempts of the day re-derived by `tools/gortyn-m65`; the live SIGTERM drain a limited record by ruling (`live_saturated_occupancy = unproved`); launchd's exit grace measured at 5 s and the plists' `ExitTimeOut` set to 50; no new audit kind (60), IPC oneof tag or grant format; verdict PASS, `docs/prds/gortyn/results/M6.5.jsonl` + `M6.5-real-fleet.md` + `M6-fleet-ops.md`, 165 transcripts; `future/0207`–`0212`) |
| `0.30.0` | gortyn/phase-7 close (gortyn/7.5, the real-fleet close of a YubiKey PIV key as a screenless factor on Linux and macOS — ADR 0034's 2026-10-21 amendment: the 7.0 spike on mac-dev + odin-dev, GO; the vocabulary, INERT — `yubikey_piv`, `pin_touch`, six factor failures, enrollment format 2 with the attestation re-derived (7.1); the Linux helper `proxenos-factor` with askpass/pinentry and a `notify-send` banner, no headless mode (7.2a); the Mac mode in the one Swift helper through CryptoTokenKit, and the packaging that ships `proxenos-factor` in every Linux bundle (7.2b); the ordered selection and fallback only before readiness, `[approval].prefer_factor` (7.3), shipped DARK behind a code-complete security review (no critical or major) and an Astra cross-model round, then flipped `Live` at 7.5; the docs — ADR amendment, invariants delta, runbook (7.4); then the legs on `d519ce7b`: L1 on odin-dev at its desktop (seven arms: the pass, `pin_wrong`, `approval_timeout`, `approval_declined` spent; `session_locked`, `token_absent`, `pin_required` not), L2 on mac-dev (the YubiKey row token-first, Touch ID on `token_absent`, Touch ID with the preference removed, one wrong PIN re-asked in place then declined) and the security review's G-item S7 measured (an orphaned CryptoTokenKit dialog stalls a token-first seat's next ask, unspent); allowances from the shared seq-13 ceremony; no new audit kind (61), IPC tag or grant format; verdict PASS, `docs/prds/gortyn/results/M7.5.jsonl`, transcripts `M7.5-*`; `owed/gortyn/phase-7/01` a Follow-up, `02` → `future/0315`) |
| `0.31.0` | gortyn/phase-8 close (gortyn/8.5, the real-fleet close of Windows fleet-SSH parity — the key-holding Windows seat: the 8.0 bring-up on mjolnir (0082 Resolved, 0154 measured); the named-pipe upstream client to the OpenSSH agent service, inert, with its server check (8.1); `[mesh] serve_agent` on Windows, serving `proxenos/agent/1` (8.2); the host pipe door, the daemon pipe's `-agent` twin, and `enable --identity-agent` writing the form OpenSSH reads (8.3); the Windows TARGET — `C:\ProgramData\ssh` defaults and the exposure scanner's Windows seats, mjolnir keeping LAN `:22` by decision 9 as re-amended (8.4); shipped behind a code-complete security review (no critical or major open, #667) and an Astra cross-model round (#676), and the custody reads of the state, trust and pin files on Windows; then L3 on the real fleet at epoch 31 / seq 13 with mjolnir on the phase head: a mac-dev sandbox signed with mjolnir's key and an uncovered destination was refused there, mjolnir dialed odin-dev through its host pipe door, and mac-dev reached mjolnir's sshd through the bridge with the gate passing; no new audit kind (61), IPC tag or grant format; verdict MET with stated deviations, `docs/prds/gortyn/results/M8.5.jsonl` + `M8.5-real-fleet.md` + `M8-fleet-ops.md`; `owed/gortyn/phase-8/04` a Follow-up, `01`–`03`, `05`, `06` → `future/0316`–`0320`) |
| `0.31.1` | patch: what landed on `main` since `0.31.0` (165 PRs, the release-readiness work before the source release; the CHANGELOG's 84 entries hold the detail). Security: the mesh moves to upstream iroh 1.7.0 with post-quantum key exchange by default; a member is out of the mesh when its certificate lapses; a seat leaves a non-member's relay dial unanswered; revoking egress or an ssh dial capability ends its live connections; egress judges the address a name resolves to; dependency advisories fixed. Upgrade a mesh's seats together: fleet operations move to `proxenos/stoa/1` and agent forwarding to `proxenos/ssh-agent/1` (`serve_agent` → `serve_ssh_agent`). Added: `proxd identity`/`join`/`leave`, the relay snapshot door and per-source caps. Audit kinds 61 → 63 (`mesh.stoa_*`; `mesh.a2a_*` retired). The first fold of the rulings ledger on `main` |

## One-time artifacts

- **v1.0/phase-3 shipped early.** The network-policy code landed during the `0.0.x`
  line, ahead of phases 1–2, under the older patch-per-close scheme. The minor caught
  up as phases closed in order: `0.3.0` is the retroactive marker where the
  already-present code reconciled — stamped at v1.0/4.5, the milestone that closed
  phase-3's last open item (tag-60). Between `0.1.0` and `0.3.0` the version
  understated progress by that one phase — expected, and resolved at `0.3.0` as
  anticipated.
- **The v1.0/phase-10 per-milestone patch experiment (retired).** Phase-10 revved the
  patch per milestone commit (`0.10.1`→`0.10.4`) and closed at its final-milestone
  version rather than `0.N.0`. It was not repeated — phases 11 and 12 closed at
  `0.11.0`/`0.12.0` with no per-milestone bumps — and is formally retired
  (2026-07-03): the rebuild cost of a workspace bump buys nothing per-milestone that
  `git log` doesn't already record. The `0.10.x` history stands.
- **Foundation milestones predate the convention** — they bumped patch-only per phase
  close (`0.0.1`–`0.0.4`); that history stands.
- **The cross-track-ledger reading (2026-07-02, superseded 2026-07-03).** Recorded
  above under "Why the minor is decoupled"; the byzantion phase-1 PRD's decision
  entries carry the supersession note in place.

## `capability_templates.introduced_in_version`

Records the version era a capability template belongs to (the foundation phases-1+2
set carries `"0.0.1"` retroactively; 0.0.2 templates `"0.0.2"`; `SandboxLifecycle`
`"0.0.3"`; `PoolManage` `"0.1.0"`; `RecipeManage` `"0.4.0"`). A phase's templates take
the **owning phase's close version**, hardcoded as per-template constants at authoring
time (`proxenos-capabilities/src/seed.rs`) — a workspace bump never rewrites them.
Forensic-only: nothing branches on the column at runtime.

## CI lockstep (docs currency)

`docs_cite_current_workspace_version` in `proxenos-audit` asserts that CLAUDE.md's
status snapshot cites the literal phrase `workspace version **<CARGO_PKG_VERSION>**` —
a version bump and the CLAUDE.md citation must land in the same commit, or
`cargo test` fails. At release time, `release.yml` derives the `latest.json` download
URLs from the Cargo.toml version and expects a matching `v<version>` git tag.
