# owed/release-readiness/t8/02 — The Linux proxd user unit does not order after time sync
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** after 1.0: On a Linux box whose boot clock is more than a day off (no RTC), proxd
> can start before time sync and drop fresh members until the clock corrects, then heal; the item
> lists "accept that the heal covers it" among its fixes (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — T8.3 (B2), operator ruling D-e on N23 (2026-10-18)

The Linux proxd user unit the app writes orders only `After=default.target`
(`app/src-tauri/src/systemd.rs:251`). At boot, proxd can therefore install
its membership snapshot before the system clock has synced. T8.3's ceiling
judges a cert against that clock. The research behind N23 measured one
first-boot clock 7 hours behind, on a fresh Windows install before it had a
network, and cites local-time RTCs (up to 12 h off) and boards without an RTC.
On such a boot the seat drops members whose certs are fresh. It heals once
its clock corrects (D-c), but until then those peers are missing.

Candidate fix: order the unit after time sync. A user unit cannot name
`time-sync.target` directly, because that target lives in the system
manager, so the fix's mechanism is part of the item: for example, a
system-level drop-in, a wait on `timedatectl show -p NTPSynchronized`, or
accepting that the heal covers this case. Whatever is chosen must be
measured on a fresh boot before it is relied on.
