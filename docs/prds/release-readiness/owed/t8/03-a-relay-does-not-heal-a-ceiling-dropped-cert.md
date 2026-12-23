# owed/release-readiness/t8/03 — A relay does not heal a ceiling-dropped cert
> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Filed:** 2026-10-21 — T8.3 (B2), plan consequence (e), accepted by the operator, 2026-10-21
> **Fixed:** 9a8cb094, 5d971e62, 7afa9b3a, 5f8ebe69, 69117612 (2026-10-21) — the relay heals a ceiling drop through a same-bytes re-evaluate inside its ONE install gate (`AgoraState::gate`, `Intake::Reevaluate`: no bytes in, the installed bytes re-verified at the tick's clock, committed at the unchanged epoch through the shared commit tail), the seat's heal moved into its own gate the same way (`heal_ceiling_drops` retired); both agora tick loops (single-mesh and each hosted slot) run it before their sweep, at the real clock; a relay heal pushes the unchanged epoch so coord connections re-check membership (the one stated seat/relay divergence); deviations: the heal covers a clock that was behind only, for certs minted with `not_before = 0`, and a clock ahead, or a forward step while a heal is pending, drops members as expired, which does not heal (README residual); a refused seat re-evaluate writes one `mesh.snapshot_rejected{source=reevaluate}` row per epoch with the offer's `decode: …`/`verify: …` reason and the epoch-skew guard none; and the plan's byte-compare splice does not go red: the concurrency guards (seat S5 S6 S6b S16, relay R4 R5 R6 R7: the byte compare, the at-heal-epoch check and the pair read's epoch, the verifier's MINOR fix in 5d971e62 among them) are unpinned by design and read by hand (all the operator's rulings of 2026-10-21); pinned by the relay's `store`, `slots`, `run_loop` and `logging` pins and the seat's re-targeted heal pins, every one red under a non-author splice at 5f8ebe69 (37 of 45 splices killed, all 14 listed pins; `results/transcripts/T8-D2b/splices-5f8ebe69.jsonl`): the relay heal disabled (R13), its due check (R1), its latch (R2, R3), its skew guard (R8), a monotone heal (R9, seat S10), the unchanged-epoch push (R10, R11), the equal-epoch offer loosened (R12, seat S15), the detached slot (L1–L3), each tick call removed, commented out or given a constant clock (G1–G8, seat S12, S13, S17–S19), and the journal's bare `source` field (R14).
>
> As of #857 (2026-11-16), the T8-D2b transcript's L1 splice no longer applies to
> `MeshSlot::install_by` (its refusal now names `SLOT_DETACHED_REASON`), and the two pins the
> transcript names, `a_pruned_slot_refuses_new_seats_and_new_installs` and
> `the_registry_reevaluate_heals_a_slot_and_skips_a_detached_one`, no longer kill L1's equivalent:
> the slot fence (784e0147) refuses a detached slot under the decision lock with the same reason
> (run 20261116-192619Z-29453-000000: VIOLATED, 2 run, 2 passed). L1 is now killed by
> `a_pruned_slot_refuses_unverifiable_bytes_before_verifying` (run 20261116-192527Z-26586-000000,
> MET, 1 run, 1 failed). The Fixed field above stays true of 5f8ebe69.
>
> As of #1001 (2026-12-21), the pin `both_tick_arms_reevaluate_before_they_sweep` finds the two tick
> arms by new words, because the hosted loop now waits through `tick_or_install`. What it asserts is
> unchanged. The transcript's splices G1 to G8 were cut again and each turns it red at
> 427e78fdd52fdabbc2e1964fbba0064cda2a1a74 (MET, 1 run, 1 failed each): G1 20261222-045712Z-15369-000000,
> G2 20261222-045719Z-18797-000000, G3 20261222-045725Z-22230-000000,
> G4 20261222-045731Z-25445-000000, G5 20261222-045737Z-30144-000000,
> G6 20261222-045747Z-34124-000000, G7 20261222-045756Z-39114-000000,
> G8 20261222-045804Z-43579-000000; control 20261222-045840Z-63393-000000 (VIOLATED, 9 run,
> 9 passed, this pin among them). The Fixed field above stays true of 5f8ebe69.
>
> As of #1026 (2026-12-22), the sentence below that the box clock is synced before agora starts is
> no longer the whole contract. On Linux agora itself asks for that at its start (owed t8/05). While
> the answer is no, it waits, for 5 minutes at most, and then starts anyway with a warning. Where
> the box refuses the question (a service unit's system-call filter, or `ProtectClock=yes`), it
> starts at once with a warning. On macOS and Windows there is no check. So a relay whose clock is
> far ahead can still start, and it then drops every member as expired. That does not heal on its
> own. The README names the two ways back: a restart once the clock is right, or a boot file with a
> greater epoch and a SIGHUP. The Fixed field above stays true of 5f8ebe69.

T8.3's ceiling reaches the agora relay through `verify_cert`
(`crates/proxenos-agora/src/boot.rs`, `verify_snapshot_bytes`). Suppose a
relay's clock runs behind the signer's by more than the 1-day allowance. The
relay then drops that member's cert from the set it installs, and keeps it
dropped until a newer epoch arrives or the relay restarts.

The seat supervisor heals the same case: once its clock would admit the
cert, it re-verifies the same installed bytes
(`snapshot_installed{source=reevaluate}`). The agora's install path does not
do this. The ruling for B2 cited the seat supervisor only.

Bounds: the paid relay's clock is an NTP-served box, so the case needs that
box's time sync to fail. One such case is a boot before time sync: a clock
far behind drops every live cert at the boot install. A seat heals that
from its installed bytes on its first tick with a corrected clock. A relay
is left with an empty set, and every member channel into it is
membership-gated: `serve_conn` closes a non-member
(`crates/proxenos-mesh/src/coord_server.rs`), and a boot-seeded hosted slot
never warms (`crates/proxenos-agora/src/slots.rs`, `is_warming`). So no member
can deliver the next epoch. The relay recovers only by a restart, or by the
deploy channel: a boot file with a greater epoch, then SIGHUP. A SIGHUP of
the same file does nothing: identical bytes are already current. The box
contract that prevents this is stated in `crates/proxenos-agora/README.md`:
the box clock is synced before agora starts. A free relay (T8.6) enforces the same ceiling
through binding rule 2, so the item belongs with T8.6's free mode.

Candidate fix: the seat's shape at the agora's install store. Keep the
ceiling-drop expiries in the installed set (`AuthorizedSet::ceiling_heal_due`
already exposes them). When a drop becomes due, rebuild from the stored
bytes at the same epoch. A rebuild that fails is not retried.
