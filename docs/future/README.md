# docs/future/

Minor issues, optimizations, and tightenings that are not blocking any planned release but should be tracked so they don't get lost.

## Naming and severity

`NNNN-<slug>.md` where `NNNN` is a zero-padded sequence number.

Each note carries a `Severity:` header (Trivial, Minor, Optimization). Things that would be blocking for v1 or v2 belong in active PRDs (`docs/prds/`), not here.

## Index

| # | Slug | Severity | Blocking |
|---|---|---|---|
| 0001 | `oci-spec-env-zeroization` | Minor | Not blocking any release; addressed by v1.0/prelim-housekeeping if Claude Code can land it cleanly |
| 0002 | `secret-double-copy-dispatch` | Trivial | Not blocking any release; optionally bundled with v1.0/prelim-housekeeping |
| 0003 | `vsock-kernel-precompile` | Optimization | Not blocking any release; only worth doing if guest image is being rebuilt for other reasons |
| 0004 | `audit-sequence-reservation` | Optimization | Not blocking; implement with the v1.0 network-policy / egress-proxy work. The fail-closed deny contract it carried landed early (commit `19f7508`) |
| 0005 | `rootless-linux-cgroups` | Minor | Not blocking any release (prod `proxd` runs privileged); dev/test ergonomics. Proper fix (rootless → systemd user-slice) is its own milestone |
| 0006 | `issuance-authority-bounding` | Minor | Not blocking v1 (ADR 0007 D1 closes the reachable escalation; only the host owner=root holds `CapabilityIssue`). Load-bearing once v2/v3 non-root principals can hold issue authority |
| 0007 | `landlock-abi-ratchet` | Optimization | Not blocking any release; pure defense-in-depth (Landlock is already integrated at ABI V2). Bundle with the next guest-image/kernel bump |
| 0008 | `destroy-during-boot-credential-sandbox-hang` | Minor | Not blocking; test-only (rootless, high parallelism). Production destroys *ready* sandboxes, which works. Mitigated in tests by not destroying a still-booting credential sandbox |
| 0009 | `rootless-concurrent-scope-creation-wedge` | Minor | Not blocking; dev-host test reliability only (CI tests self-skip on unprivileged). Mitigated: the live suites serialize container creation |
| 0010 | `youki-socket-bind-mount-egress` | Moderate | **Resolved (v1.0/3.4).** Hard-link the shared `egress.sock` into the per-sandbox control dir (rides in via the `/run/proxenos` directory bind) + bring the netns `lo` up (grant+drop `CAP_NET_ADMIN`). `DnsAllowList` egress proven live (create + connectable socket + audited deny path) |
| 0011 | `macos-security-probe-parity` | Low | Partially resolved; AVF VM boundary is the primary isolation. In-guest seccomp/landlock parity is a deferred defense-in-depth decision |
| 0012 | `youki-loopback-bring-up` | Optimization | Not blocking; security hardening. Patch youki to bring `lo` up before the cap drop, removing the transient `CAP_NET_ADMIN` grant the v1.0/3.4 egress fix needs. Bundle with the next youki-vendor / guest-image work |
| 0013 | `mitm-deep-audit-mode` | Deferred feature | Not blocking v1.0 (the phase-3 PRD defers MITM to v1.x). v1.0 ships CONNECT-passthrough + **refuses** `mitm_enabled` at sandbox-create (v1.0/3.9 guardrail); this is the engine spec-in-waiting. Revisit on a concrete deep-audit requirement that accepts the no-brokered-credentials tradeoff |
| 0014 | `pool-observability-and-orchestrated-multiplexing` | Deferred feature | Not blocking v1.0; the design seam for phase-1's advisory-liveness fields. Metrics-fed liveness (§1) + orchestrated multiplexing of pinned backends (§2) are v1.x+. |
| 0015 | `recipe-base-image-layering` | Deferred refinement | Not blocking v1.0; v1.0/phase-4 ships option A (Node in the base image). Build-time harness layer (§1, v1.x) once a non-harness sandbox population emerges or the 200 MB base ceiling strains; recipe-time/operator-supplied userland composition (§2, v2+). |
| 0016 | `in-sandbox-plain-http-inference` | Functional limitation | Not blocking v1.0 (v1.0 ships with the limitation, fully diagnosed); phase-7 brokered endpoint is the designed resolution. Component-hosted orchestrators are unaffected (`future/0017`). |
| 0017 | `wasm-component-host` | Deferred feature | Not blocking v1.0; the component-host primitive + `strategos` resident orchestrator are the v2/v3 era. Tags 46–49 reserved untouched. |
| 0018 | `async-long-rpc-status` | Deferred refinement | Not blocking v1.0; `recipe_launch` (4.7) and `calibrate_pool` (6.4) hold a dispatch connection for operator-scale durations — correct for a single-operator CLI. Generic submit/status (or status-stream) pattern, solved once; trigger = the first UI-facing consumer (phase-8 app expected; phase-7 endpoint streaming a possible early arrival). Resolved at v1.0/8.2 (the async-job registry). |
| 0019 | `pty-reattach-after-disconnect` | Deferred feature | Not blocking v1.0 (deliberate scope cut, v1.0/8.1); client disconnect = SIGHUP hangup, no reattach. Trigger = an operator-facing reattach need. |
| 0020 | `stale-socket-steal-liveness` | Low | Not blocking; dev-loop footgun, the common trigger fixed at v1.0/8.4. |
| 0021 | `host-listener-disclosure-and-non-loopback` | Low | Not blocking; the DNS-rebinding-via-browser vector is closed at v1.0/8r (Origin/Host guard). Tracks the non-loopback/TLS + multi-tenant-propagation revisit triggers, and records why a listener-local token is the wrong primitive. |
| 0022 | `cross-host-capability-token` | Deferred feature | Not blocking v1.0/v1.x; v2.0 mesh. The signed Ed25519 envelope (issuing-node + audience) over the grant that makes `Requestor::FleetPeer` non-forgeable. Converts the orphaned phase-2 "verify during Phase 7" checkpoint into a tracked seam (Finding B). |
| 0023 | `endpoint-snapshot-cache-and-dispatch-split` | Low | Not blocking; maintainability (Finding E). The `build_snapshot` 3+N-read generation-counter cache (with the exact writer-invalidation list) and the behavior-preserving `dispatch.rs`/`main()` subsystem split — the latter is where invariants 4.1/4.4 say to thread `Requestor` cleanly. Each its own scoped session. |
| 0024 | `macos-nextest-syspolicyd-thrash` | Low | Not blocking; dev-experience + CI throughput. Mitigated (warm-up in `scripts/warm-macos-test-binaries.sh` + `gate.sh` + the `macos` CI job); root-cause fix (shrink the giant test-binary count) deferred. |
| 0025 | `customize-code-review-plugin-output` | Deferred refinement | Not blocking; the stock auto-review posts (0.8.2 fix, validated on #35). Enhancement — a substantive review comment (surface the discarded step-3 summary + a "checked against" line) and an optionally lower/retargeted confidence bar. In-repo plugin fork recommended; owner intends, not immediate. |
| 0026 | `thinking-models-on-the-endpoint` | Low | Not blocking; output-quality/operability consideration for self-hosted reasoning models. The v1.0 endpoint is unaffected with non-thinking models or structured-reasoning backends; the gap is backend-side. No Proxenos change intended. |
| 0027 | `generic-synthetic-throughput-calibration` | Low | Not blocking; an optimization. LM Studio (v1.0/phase-9) has no bench surface so its `trigger_bench` is `Unsupported` (`PreferFastest` data-free, as for hosted). A fixed-prompt tok/s probe over `/v1/chat/completions` would retrofit LM Studio + every OpenAI-compatible backend with one portable calibrator, riding the existing operator-triggered `calibrate` carve-out. |
| 0028 | `standalone-proxd-distribution` | Deferred feature | Not blocking v1.0/v1.x; the seam (installed-then-bundled resolution) shipped at v1.0/phase-10, the split (a standalone `proxd` release artifact / container image for headless + mesh nodes) is the follow-up. Trigger = an operator request to run `proxd` without the app, or the start of v2.0 mesh work. |
| 0029 | `native-file-picker-xdg-portal` | Minor | Not blocking; out of v1.0/phase-10 scope (no Linux-specific UI change). The Linux folder/file picker is the GTK chooser, not the host-native KDE/portal dialog; client-side `rfd`/`tauri-plugin-dialog` → XDG-portal backend. Trigger = a Linux-app polish pass. |
| 0030 | `terminal-pane-broker-env` | Functional limitation | **Resolved (v1.0/0.10.5, Item 1).** The real cause was interactive `claude`'s hardcoded `api.anthropic.com`/`platform.claude.com` preflight + `ANTHROPIC_API_KEY` gate (both ignore `ANTHROPIC_BASE_URL`), not env-threading. Fix: a dedicated interactive-broker recipe variant (`claude_code_interactive_broker_variant` / `recipe register --interactive`, `ee4cbce`) — inference still routes to a LOCAL pool, plus egress to those two hosts + an `sk-ant-api` key for claude's own auth gate (the one scoped exception to "a brokered recipe takes no credential"). |
| 0031 | `lemonade-backend-integration` | Deferred feature | Not blocking v1.0/v1.x; `BackendKind::Lemonade` is reserved (`proxenos-pools` codec + `types.rs`) with no adapter. Forks into two differently-sized paths pending how Lemonade upstream resolves its Anthropic-endpoint reasoning handling (issue #1370 / PR #1423→#2187). **Build-vs-adopt spike resolved 2026-06-30: stopgap-and-wait; build-pairwise-not-adopt if forced.** Trigger = upstream native `/v1/messages` preserves thinking (vLLM + llama.cpp already do; Lemonade in-flight), or v1.x AMD / Strix Halo demand. |
| 0032 | `windows-native-phase2-deferrals` | Deferred feature | Not blocking; the Phase-1 HCS Linux-UVM backend is spike-validated (GO), graduated via ADR 0013 (Accepted, 2026-06-29), and in build as Phase 12. Tracks the deferred Phase-2 native-Windows spectrum (server silos / Hyper-V-isolated containers / Hyperlight; no-seccomp-analog → VM-default-sooner) and the shared-kernel-silo control channel (named-pipe attribution vs ALPC), plus the Windows-token/Entra identity + VBS/VSM trustlet upgrades. Trigger = a concrete Windows-native (non-Linux) workload. |
| 0033 | `federation-routing-capability-performance` | Deferred feature | Not blocking; the v2 mesh data-plane design — lands as a v2 routing-phase PRD |
| 0034 | `ee-tier-and-scale-storage` | Deferred feature | Not blocking; `ee/`-tier & hosted-scale storage guidance — SQLite-everything correct at current scale |
| 0035 | `seed-escrow-recovery` | Deferred feature | Not blocking v1.0/v1.x/v2.0-launch (ADR 0014: v2 ships hardware-rooted, this is reserved via ADR 0011 depth ≥ 2 + a cache counter/epoch field). The design-complete two-tier seed-escrow recovery mechanism (RR→OC, anchoring/validity, loss/compromise split + destruction-assertion gate, candidate HKDF derivation frozen at first production derivation); built on demonstrated phone-loss-recovery demand. Open item the build must solve: revocation withholding. |
| 0036 | `windows-dpapi-credential-custody` | Deferred feature | A hard gate for the production Windows posture, deferred out of v1.0/phase-12 M12.5b (the privilege split landed; this is its credential half). The per-user-daemon thesis rests on user-scoped DPAPI / Credential-Manager custody, which is unwired (`keyring` has no `windows-native` feature; the Windows daemon runs with `PROXENOS_SKIP_BACKEND_DOCTOR`). Enable + verify per-user custody before offering the native-Windows tier as production. |
| 0037 | `windows-guest-vhdx-rootdisk-host-shares` | Deferred feature | A production-hardening migration deferred out of v1.0/phase-12 M12.6. The fat flagship guest ships as a fat gzip-cpio initramfs (a writable tmpfs root → the recipe's harness writes need no host-share; reuses the proven M12.4 boot), accepting per-UVM RAM (whole-image-resident, no demand-paging / shared host page cache). Migrate to a VHDX rootdisk + a Plan9/virtio-fs host-share device (host-visible workspace mounts + a read-only-root posture) before offering the native-Windows tier at production fleet density. |
| 0038 | `org-key-authority-and-keystore-backends` | Deferred feature | Demand-triggered stub (no speculative build): the organizational key authority (org-custodied root, depth ≥ 2 chains, k-of-n operator quorum; phones demote to operator credentials) + non-phone keystore backends (TPM 2.0, PKCS#11/HSM, FIDO2/PIV) over the ADR 0016 provenance/issuer-chain reservations. Ship gate: quorum-loss recovery + operator-collusion bounds written down. Entry: a Team/Enterprise design partner or repeated phone-root objections. |

## When to add a note here

- A code review surfaces a minor concern that's not worth addressing immediately.
- A design discussion notes a future optimization that should be remembered.
- An existing v1/v2 PRD deliberately defers something — record the deferral here so the deferral itself doesn't get lost.

## When to *not* add a note here

- The issue is blocking a planned release → it goes in a PRD, not here.
- The issue is a security incident → it goes in `SECURITY.md` and the audit log.
- The issue is a build/CI failure → it goes in an issue tracker (GitHub Issues, JIRA, etc.), not here.

This directory is for "small, slow-decay improvements." Not for tactical work.
