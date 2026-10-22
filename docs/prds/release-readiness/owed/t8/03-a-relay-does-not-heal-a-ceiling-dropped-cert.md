# owed/release-readiness/t8/03 — A relay does not heal a ceiling-dropped cert
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Filed:** 2026-10-21 — T8.3 (B2), plan consequence (e), accepted by the operator (rr-t8-b2-1)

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
