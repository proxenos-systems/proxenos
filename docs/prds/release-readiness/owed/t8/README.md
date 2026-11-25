# owed/release-readiness/t8 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-the-mesh-status-read-does-not-report-a-ceiling-dropped-cert.md)** The mesh-status read does not report a ceiling-dropped cert — Owed · deferred-feature · later-phase.

**[02](./02-the-linux-proxd-user-unit-does-not-order-after-time-sync.md)** The Linux proxd user unit does not order after time sync — Owed · hardening · later-phase.

**[03](./03-a-relay-does-not-heal-a-ceiling-dropped-cert.md)** A relay does not heal a ceiling-dropped cert — Fixed · deferred-feature · later-phase. Fixed: 9a8cb094, 5d971e62, 7afa9b3a, 5f8ebe69, 69117612 (2026-10-21) — the relay heals a ceiling drop through a same-bytes re-evaluate inside its ONE install gate (`AgoraState::gate`, `Intake::Reevaluate`: no bytes in, the installed bytes re-verified at the tick's clock, committed at the unchanged epoch through the shared commit tail), the seat's heal moved into its own gate the same way (`heal_ceiling_drops` retired); both agora tick loops (single-mesh and each hosted slot) run it before their sweep, at the real clock; a relay heal pushes the unchanged epoch so coord connections re-check membership (the one stated seat/relay divergence); deviations: the heal covers a clock that was behind only, for certs minted with `not_before = 0`, and a clock ahead, or a forward step while a heal is pending, drops members as expired, which does not heal (README residual); a refused seat re-evaluate writes one `mesh.snapshot_rejected{source=reevaluate}` row per epoch with the offer's `decode: …`/`verify: …` reason and the epoch-skew guard none; and the plan's byte-compare splice does not go red: the concurrency guards (seat S5 S6 S6b S16, relay R4 R5 R6 R7: the byte compare, the at-heal-epoch check and the pair read's epoch, the verifier's MINOR fix in 5d971e62 among them) are unpinned by design and read by hand (all the operator's rulings of 2026-10-21); pinned by the relay's `store`, `slots`, `run_loop` and `logging` pins and the seat's re-targeted heal pins, every one red under a non-author splice at 5f8ebe69 (37 of 45 splices killed, all 14 listed pins; `results/transcripts/T8-D2b/splices-5f8ebe69.jsonl`): the relay heal disabled (R13), its due check (R1), its latch (R2, R3), its skew guard (R8), a monotone heal (R9, seat S10), the unchanged-epoch push (R10, R11), the equal-epoch offer loosened (R12, seat S15), the detached slot (L1–L3), each tick call removed, commented out or given a constant clock (G1–G8, seat S12, S13, S17–S19), and the journal's bare `source` field (R14).

**[04](./04-a-revoked-over-ceiling-cert-triggers-a-no-op-heal-row.md)** A revoked over-ceiling cert triggers a no-op heal row — Owed · defect · low · second-opinion.

**[05](./05-nothing-in-repo-holds-a-relay-to-its-clock-contract.md)** Nothing in the repo holds a relay to its clock contract — Owed · hardening · second-opinion.

**[06](./06-the-paid-relays-voucher-token-has-no-length-cap-before-decode.md)** The paid relay's voucher token has no length cap before decode — Owed · hardening · second-opinion.

**[07](./07-the-mesh-cert-fuzz-seeds-predate-the-odin-run.md)** The mesh-cert fuzz seeds predate the odin run's coverage — Fixed · hardening · cost. Fixed: PR #792 (2026-10-30) — shipped: the merged corpus as one reproducible `<target>_seed_corpus.zip` per target beside the named seeds, whose replay reproduces the run's final cov/ft on its own build (`results/transcripts/T8.4/t8-07-harvest/odin-harvest.txt`); deviation: `-merge=1` over `cargo fuzz cmin`, archives over loose files (the operator), the seed-pin test unchanged; pins: `fuzz-sh-table`'s archive lines, proved by 11 splices and the filter row by a twelfth at `e3ba32ed`, each VIOLATED, controls `20261031-012328Z-97794-000000` and `20261031-012332Z-99618-000000` MET (`table-splices.jsonl` there)

**[08](./08-a-seat-whose-clock-runs-ahead-may-step-its-tier-expiry-back.md)** a seat whose clock runs ahead may step its relay tier expiry back at each refresh — Owed · defect · low · cost.

**[09](./09-off-lan-mesh-legs-took-the-relay-on-both-networks-measured-2026-11-16.md)** Off-LAN mesh legs took the relay on both networks measured 2026-11-16 — Owed · defect · minor · cost.

**[10](./10-the-relays-quic-address-discovery-listener-has-no-per-source-connection-cap.md)** The relay's QUIC address discovery listener has no per-source connection cap — Owed · defect · minor · later-phase.

**[11](./11-a-seats-address-candidates-reach-a-non-member-through-a-shared-relay.md)** A seat's address candidates reach a non-member that completes a handshake through a shared relay — Owed · defect · moderate · later-phase.

**[12](./12-a-relay-url-with-a-path-no-longer-compares-equal-between-mesh-cert-and-iroh.md)** A relay URL with a path no longer compares equal between mesh-cert and iroh 1.5.0 — Owed · limitation · cost.

<!-- owed/release-readiness/t8/13: unfiled -->

<!-- owed/release-readiness/t8/14: unfiled -->

<!-- owed/release-readiness/t8/15: unfiled -->

**[16](./16-a-relay-first-runs-the-new-acme-renewal-live-with-no-test-reaching-the-ca.md)** A relay first runs tokio-rustls-acme 0.10.0's certificate renewal live, with no test reaching the certificate authority — Owed · hardening · cost.

<!-- owed/release-readiness/t8/17: unfiled -->

<!-- owed/release-readiness/t8/18: unfiled -->

<!-- owed/release-readiness/t8/19: unfiled -->

<!-- owed/release-readiness/t8/20: unfiled -->

<!-- owed/release-readiness/t8/21: unfiled -->

<!-- owed/release-readiness/t8/22: unfiled -->

<!-- owed/release-readiness/t8/23: unfiled -->

<!-- owed/release-readiness/t8/24: unfiled -->

<!-- owed/release-readiness/t8/25: unfiled -->

<!-- owed/release-readiness/t8/26: unfiled -->

<!-- owed/release-readiness/t8/27: unfiled -->

<!-- owed/release-readiness/t8/28: unfiled -->

<!-- owed/release-readiness/t8/29: unfiled -->

<!-- owed/release-readiness/t8/30: unfiled -->

<!-- tracker:index:end -->
