# owed/release-readiness/t13/55 — the AVF boot-line pin holds one remapped field

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None: Nothing. The pin still fails on a wrong constant; only a full boot line
> re-captured from a live guest is missing (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness refusal legibility (future/0214), the AVF leg; filed owed by the arbiter's ruling rr-refusal-legibility-13 (1)(b); number claimed from proxenos-cf

## The gap

`the_macos_vm_line_is_the_one_a_live_guest_booted` (`crates/proxenos-sandbox/src/backend/cmdline.rs`) pins the
AVF guest kernel command line against a line recorded from a live boot on 2026-10-13. future/0214 grew the guest
run-dir tmpfs (`GUEST_RUN_DIR_TMPFS_BYTES`, by the egress refusal notice's two page-rounded copies:
16,793,600 → 16,867,328 B), so the test now maps that one field of the recorded line to the new size, spelled
as a LITERAL (never the constant, so a wrong constant still fails it). A live AVF guest has booted with that
token (the AVF leg's live egress-file test, `gate.sh avf`, 2026-11-04, the batch of panoptest run
`20261104-235117Z-7283-000000`), but no full line has been re-captured from a live boot. With the reason
`mesh_target_stream_limit` (`future/0165`, 2026-12-24) the size is 16,875,520 B, and with the SSH refusal notice's
line per key and reason (future/0214, 2026-12-27) it is 17,408,000 B; the test's literal follows. Live AVF guests
booted with that size on 2026-12-27 (`gate.sh avf`, log `avf-20261227T203453Z-bdfd4a519-76846.log`, kept
outside the repository), again with no full line re-captured.

## Bounds

- The pin still discriminates a wrong constant (the literal mapping).
- What is missing is a full-line witness: every other field is the 2026-10-13 capture's.
- The capturing test (`live_macos_recipe_launch_seeded_claude_code_install`) no longer prints
  `/proc/cmdline`, and it needs `PROXENOS_LIVE_INTERNET_TESTS` (a real-internet harness install).

## Candidate fixes

1. A live AVF test that prints the guest's `/proc/cmdline` for the seeded `claude-code` recipe's spec without
   the real-internet install, so a re-capture needs no internet; then replace the recorded line and drop the
   mapping.
2. Re-capture once under the AVF lock with a temporary print in the existing test (weaker: the print is not in
   the tree).
