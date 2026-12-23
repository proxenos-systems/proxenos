# owed/release-readiness/t9/54 — On a macOS exFAT mount without ownership, the owner-only checks pass on every file

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-11-25 — join-j2, from #856's second outside read (its finding 7), on the operator's ruling rr-exfat-custody-1; number assigned by proxenos-cf on 2026-11-17, file added in #856's scoped-review round

## The gap

On a macOS exFAT mount without ownership, the owner-only check that the
state directory's files pass before use passes on every file (#856's second
outside read, its finding 7, as #856's description states it). A state
directory there is taken as owner-only without being shown to be so. What a
second account on the same Mac sees there was not measured.

The number was assigned on 2026-11-17, when the operator ruled this an owed
item (rr-exfat-custody-1), and #856's description has named it since. The
file itself was not added then; #856 adds it here, unchanged in substance.

## What closing it would take

- Measure, on a macOS exFAT mount without ownership, what a second account
  sees: whether it can list and read the state directory's files.
- Then the operator picks: refuse such a state directory, or warn.

No state directory on such a mount is known. Beside it, owed t9/61 states what
a new mesh key does on file systems without hard links, macOS exFAT included.
