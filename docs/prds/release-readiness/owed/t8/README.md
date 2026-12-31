# owed/release-readiness/t8 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-the-mesh-status-read-does-not-report-a-ceiling-dropped-cert.md)** The mesh-status read does not report a ceiling-dropped cert — Owed · deferred-feature · later-phase.

**[02](./02-the-linux-proxd-user-unit-does-not-order-after-time-sync.md)** The Linux proxd user unit does not order after time sync — Owed · hardening · later-phase.

**[03](./03-a-relay-does-not-heal-a-ceiling-dropped-cert.md)** A relay does not heal a ceiling-dropped cert — Fixed · deferred-feature · later-phase. Fixed: 9a8cb094, 5d971e62, 7afa9b3a, 5f8ebe69, 69117612 (2026-10-21) — the relay heals a ceiling drop through a same-bytes re-evaluate inside its ONE install gate (`AgoraState::gate`, `Intake::Reevaluate`: no bytes in, the installed bytes re-verified at the tick's clock, committed at the unchanged epoch through the shared commit tail), the seat's heal moved into its own gate the same way (`heal_ceiling_drops` retired); both agora tick loops (single-mesh and each hosted slot) run it before their sweep, at the real clock; a relay heal pushes the unchanged epoch so coord connections re-check membership (the one stated seat/relay divergence); deviations: the heal covers a clock that was behind only, for certs minted with `not_before = 0`, and a clock ahead, or a forward step while a heal is pending, drops members as expired, which does not heal (README residual); a refused seat re-evaluate writes one `mesh.snapshot_rejected{source=reevaluate}` row per epoch with the offer's `decode: …`/`verify: …` reason and the epoch-skew guard none; and the plan's byte-compare splice does not go red: the concurrency guards (seat S5 S6 S6b S16, relay R4 R5 R6 R7: the byte compare, the at-heal-epoch check and the pair read's epoch, the verifier's MINOR fix in 5d971e62 among them) are unpinned by design and read by hand (all the operator's rulings of 2026-10-21); pinned by the relay's `store`, `slots`, `run_loop` and `logging` pins and the seat's re-targeted heal pins, every one red under a non-author splice at 5f8ebe69 (37 of 45 splices killed, all 14 listed pins; `results/transcripts/T8-D2b/splices-5f8ebe69.jsonl`): the relay heal disabled (R13), its due check (R1), its latch (R2, R3), its skew guard (R8), a monotone heal (R9, seat S10), the unchanged-epoch push (R10, R11), the equal-epoch offer loosened (R12, seat S15), the detached slot (L1–L3), each tick call removed, commented out or given a constant clock (G1–G8, seat S12, S13, S17–S19), and the journal's bare `source` field (R14).

**[04](./04-a-revoked-over-ceiling-cert-triggers-a-no-op-heal-row.md)** A revoked over-ceiling cert triggers a no-op heal row — Owed · defect · low · second-opinion.

**[05](./05-nothing-in-repo-holds-a-relay-to-its-clock-contract.md)** Nothing in the repo holds a relay to its clock contract — Fixed · hardening · second-opinion. Fixed: PR #1026 (2026-12-22) — shipped crates/proxenos-agora/src/clock.rs::wait_until_synchronised: on Linux agora asks the kernel, before it reads the boot snapshot or binds a port, whether a time service has synchronised the clock, waits for at most 5 minutes with a warning every minute, starts as soon as the clock is synchronised, and else starts anyway with a loud warning (rr-relay-clock-start-1), while a box that refuses the question (a service unit's system-call filter, or ProtectClock=yes) starts at once with a warning; deviation it does not refuse to start, so a relay whose clock is far ahead still starts, after the 5 minutes or at once where the box refuses the question, and drops every member as expired until it is restarted at the right time or gets a boot file with a greater epoch and a SIGHUP, macOS and Windows have no check, a clock that jumps later is not seen, and the clock is not compared with the build's timestamp, which would catch only a clock behind, which heals; pin crates/proxenos-ipc::a_clock_is_synced_below_the_kernels_error_ceiling_only, runs 20261223-033927Z-34261-000000 MET 0/1 and 20261223-033934Z-36541-000000 MET 0/1; pin crates/proxenos-ipc::a_platform_without_the_read_cannot_tell, run 20261223-033937Z-37683-000000 MET 0/1; pin crates/proxenos-ipc::linux_answers_whether_its_clock_is_synced, run 20261223-033828Z-2057208-000000 MET 0/1 on Linux; pin crates/proxenos-agora::a_synchronised_clock_starts_agora_at_once, run 20261223-033940Z-39065-000000 MET 0/1; pin crates/proxenos-agora::agora_starts_at_the_probe_that_finds_the_clock_synchronised, run 20261223-033951Z-43197-000000 MET 0/1; pin crates/proxenos-agora::a_clock_that_never_synchronises_starts_agora_at_the_bound_with_a_warning, runs 20261223-033955Z-45156-000000 MET 0/1 and 20261223-033959Z-47350-000000 MET 0/1 and 20261223-034004Z-49614-000000 MET 0/1; pin crates/proxenos-agora::agora_starts_at_once_with_a_warning_when_the_box_cannot_tell, runs 20261223-034008Z-51945-000000 MET 0/1 and 20261223-034014Z-54306-000000 MET 0/1; pin crates/proxenos-agora::a_failed_probe_after_a_no_does_not_end_the_wait, run 20261223-034338Z-41958-000000 MET 0/1; pin crates/proxenos-agora::only_the_childs_own_codes_are_an_answer, runs 20261223-034020Z-57284-000000 MET 0/1 and 20261223-034026Z-60303-000000 MET 0/1; pin crates/proxenos-agora::a_child_that_does_not_end_is_killed_and_cannot_tell, runs 20261223-034031Z-61165-000000 MET 0/1 and 20261223-034136Z-77853-000000 MET 0/1; pin crates/proxenos-agora::the_shipped_binary_checks_the_clock_between_its_config_and_its_boot_snapshot, runs 20261223-034242Z-92083-000000 MET 0/1 and 20261223-034248Z-95323-000000 MET 0/1; pin crates/proxenos-agora::the_shipped_binary_answers_the_clock_probe_by_its_exit_code, runs 20261223-034251Z-97872-000000 MET 0/1 and 20261223-034254Z-137-000000 MET 0/1, and 20261223-033832Z-2060812-000000 MET 0/1 on Linux; pin crates/proxenos-agora::a_replaced_binary_still_gets_its_answer_about_the_clock, runs 20261223-033835Z-2061542-000000 MET 0/1 and 20261223-033838Z-2062746-000000 MET 0/1 on Linux; pin crates/proxenos-agora::a_reload_during_the_wait_does_not_end_agora_and_a_stop_does, runs 20261223-042106Z-15234-000000 MET 0/1 and 20261223-042111Z-16911-000000 MET 0/1; pin crates/proxenos-agora::a_reload_while_the_boot_snapshot_is_read_does_not_end_agora, runs 20261223-034343Z-45397-000000 MET 0/1 and 20261223-034348Z-48738-000000 MET 0/1; applies when agora starts on Linux

**[06](./06-the-paid-relays-voucher-token-has-no-length-cap-before-decode.md)** The paid relay's voucher token has no length cap before decode — Fixed · hardening · second-opinion. Fixed: PR #948 (2026-12-16) — shipped: `VOUCHER_TOKEN_MAX_LEN`, 4096 characters, checked first in `decode_token` (`crates/proxenos-mesh-cert/src/voucher.rs`), a token over it refused as `Malformed` (db85d57e, rr-voucher-cap-1), and ADR 0028 binding rule 2's bullet naming it (5148e19b); deviation: none; pins, record T9e, at 5e9ed2a5: splice V-S1 (`15759b5c2ac67f84`), no length check: `20261216-191056Z-47330-000000` MET, 4 run / 2 failed (`a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused`, `a_voucher_token_decodes_iff_it_is_within_the_cap`); V-S2 (`0d3cbd4ef04c64f7`), a cap under the widest voucher: `20261216-191148Z-67535-000000` MET, 4 run / 2 failed (`voucher_token_cap_derivation` and the at-the-cap table); V-S9 (`3b00695f962d39c0`), the proptest's helper unfixed (532850d2): `20261216-191220Z-79176-000000` MET, 4 run / 1 failed (the iff proptest); control `20261216-191254Z-95116-000000` VIOLATED, 13 run / 13 passed

**[07](./07-the-mesh-cert-fuzz-seeds-predate-the-odin-run.md)** The mesh-cert fuzz seeds predate the odin run's coverage — Fixed · hardening · cost. Fixed: PR #792 (2026-10-30) — shipped: the merged corpus as one reproducible `<target>_seed_corpus.zip` per target beside the named seeds, whose replay reproduces the run's final cov/ft on its own build (`results/transcripts/T8.4/t8-07-harvest/odin-harvest.txt`); deviation: `-merge=1` over `cargo fuzz cmin`, archives over loose files (the operator), the seed-pin test unchanged; pins: `fuzz-sh-table`'s archive lines, proved by 11 splices and the filter row by a twelfth at `e3ba32ed`, each VIOLATED, controls `20261031-012328Z-97794-000000` and `20261031-012332Z-99618-000000` MET (`table-splices.jsonl` there)

**[08](./08-a-seat-whose-clock-runs-ahead-may-step-its-tier-expiry-back.md)** a seat whose clock runs ahead may step its relay tier expiry back at each refresh — Accepted · defect · low · cost. Accepted: this item, "The trace" (2026-12-30) — the operator's decision, 2026-12-30 (rr-operator-3649): the refresh timer counts elapsed time and never reads the seat's clock, and the service sets the expiry; a seat's timer may run some seconds a day fast or slow, which moves the hour of the refresh; each new voucher still gets its full term from the service's clock

**[09](./09-off-lan-mesh-legs-took-the-relay-on-both-networks-measured-2026-11-16.md)** Off-LAN mesh legs took the relay on both networks measured 2026-11-16 — Owed · defect · minor · cost.

**[10](./10-the-relays-quic-address-discovery-listener-has-no-per-source-connection-cap.md)** The relay's QUIC address discovery listener has no per-source connection cap — Owed · defect · minor · later-phase.

**[11](./11-a-seats-address-candidates-reach-a-non-member-through-a-shared-relay.md)** A seat's address candidates reach a non-member that completes a handshake through a shared relay — Fixed · defect · moderate · later-phase. Fixed: PR #880 (2026-11-26) — shipped: a seat leaves unanswered, with iroh's `ignore` and before the handshake, a dial that a relay attributes to an endpoint id its admission hook refuses (crates/proxenos-ipc/src/transport.rs, `early_admission` over the hook's one membership decision, `refuses_non_member`), so a non-member whose dial a relay attributes to it completes no handshake and is sent no candidate (measured with an in-process relay), while a dial that a relay attributes to an id the hook admits, rightly or not, goes to the handshake and the hook, as a direct dial does; deviation: a direct dial still reaches the hook after registration and is filed as owed t8/13, and a prober on the seat's relay can still tell the seat is online (owed t8/15) (the full list is in record T13u's block); pins: `a_relay_dialer_the_seat_does_not_admit_is_left_unanswered` and `early_admission_leaves_only_a_relay_attributed_non_member_unanswered`, proved by splices S-a (the early check removed), S-c (a poisoned set admits) and S-e (`refuse` for `ignore`) at daaca000, a measurement commit of e414e9e1's tree: `20261126-175353Z-42199-000000`, `20261126-175407Z-56757-000000`, `20261126-175440Z-92459-000000` and `20261126-175444Z-95965-000000` MET, controls `20261126-175505Z-18377-000000` and `20261126-175528Z-47800-000000` VIOLATED (record T13u)

**[12](./12-a-relay-url-with-a-path-no-longer-compares-equal-between-mesh-cert-and-iroh.md)** A relay URL with a path no longer compares equal between mesh-cert and iroh 1.5.0 — Owed · limitation · cost.

**[13](./13-a-seats-address-candidates-reach-a-non-member-that-dials-it-directly.md)** A seat's address candidates reach a non-member that dials it directly — Owed · defect · moderate · later-phase.

**[14](./14-a-removed-seat-sees-its-old-peers-as-timed-out-not-as-refusing-it-over-a-relay.md)** A removed seat sees its old peers as timed out, not as refusing it, over a relay — Owed · defect · minor · later-phase.

**[15](./15-a-prober-on-a-seats-relay-can-still-tell-the-seat-is-online.md)** A prober on a seat's relay can still tell the seat is online — Owed · hardening · later-phase.

**[16](./16-a-relay-first-runs-the-new-acme-renewal-live-with-no-test-reaching-the-ca.md)** A relay first runs tokio-rustls-acme 0.10.0's certificate renewal live, with no test reaching the certificate authority — Owed · hardening · cost.

**[17](./17-a-loopback-only-mesh-bind-leaves-its-ipv6-socket-on-every-interface.md)** A `loopback_only` mesh bind leaves its IPv6 socket on every interface — Owed · defect · minor · later-phase.

**[18](./18-a-new-members-relay-dial-to-a-seat-that-has-not-yet-installed-it-goes-unanswered.md)** A new member's relay dial to a seat that has not yet installed it goes unanswered — Owed · defect · minor · later-phase.

**[19](./19-the-relay-and-the-seats-do-not-use-relay-protocol-v3.md)** The relay and the seats do not use relay protocol v3 — Owed · deferred-feature · minor · later-phase.

**[20](./20-a-hosted-mesh-whose-members-have-all-lapsed-needs-a-relay-restart-to-come-back.md)** A hosted mesh whose members have all lapsed needs a relay restart to come back — Owed · limitation · cost.

**[21](./21-a-mesh-endpoint-bound-to-loopback-still-asks-the-local-router-for-a-port.md)** A mesh endpoint bound to loopback still asks the local router for a port — Owed · defect · minor · second-opinion.

**[22](./22-the-qad-round-trip-test-reads-the-relays-connection-count-too-early.md)** the QAD round-trip test reads the relay's connection count too early — Fixed · defect · minor · later-phase. Fixed: the commit that files this item (2026-12-22) — shipped crates/proxenos-agora/src/relay.rs::the_qad_listener_returns_the_probers_own_address; deviation none; pin proxenos-agora::the_qad_listener_returns_the_probers_own_address; run 20261223-073226Z-60712-000000 MET 0/1; applies when always

<!-- owed/release-readiness/t8/23: unfiled -->

<!-- owed/release-readiness/t8/24: unfiled -->

<!-- owed/release-readiness/t8/25: unfiled -->

<!-- owed/release-readiness/t8/26: unfiled -->

<!-- owed/release-readiness/t8/27: unfiled -->

<!-- owed/release-readiness/t8/28: unfiled -->

<!-- owed/release-readiness/t8/29: unfiled -->

<!-- owed/release-readiness/t8/30: unfiled -->

<!-- owed/release-readiness/t8/31: unfiled -->

<!-- owed/release-readiness/t8/32: unfiled -->

<!-- owed/release-readiness/t8/33: unfiled -->

<!-- owed/release-readiness/t8/34: unfiled -->

<!-- owed/release-readiness/t8/35: unfiled -->

<!-- owed/release-readiness/t8/36: unfiled -->

<!-- owed/release-readiness/t8/37: unfiled -->

<!-- owed/release-readiness/t8/38: unfiled -->

<!-- owed/release-readiness/t8/39: unfiled -->

<!-- owed/release-readiness/t8/40: unfiled -->

<!-- tracker:index:end -->
