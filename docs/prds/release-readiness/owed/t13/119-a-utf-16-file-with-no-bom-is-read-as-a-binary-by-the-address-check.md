# owed/release-readiness/t13/119 — A UTF-16 file with no BOM is read as a binary by the address check

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** fix-optimization
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-12-04 — the source-scrub lane (REL-2's address-lint PR), from its third local review round; number assigned by the orchestrator

## The gap

`scripts/check-private-addresses.py` reads a file as text when it starts with a UTF-32 or UTF-16
byte-order mark or holds no NUL byte; anything else is a true binary. A UTF-16 text file written
without a BOM holds a NUL beside every ASCII character, so it is a true binary: the tree mode reads
only its path, and `--diff` reads its bytes as latin-1, where each address and the private domain
come out split by NULs and match nothing. The private ranges, the denylist and the private domain
all miss what such a file holds. A UTF-16 run inside another binary (a resource string) is missed
the same way.

## Bounds

A file WITH a BOM (PowerShell 5.1's `>` writes one) is read as text in every mode. The gap is a
BOM-less UTF-16 file or a UTF-16 run inside a binary.

## Candidate fixes

- Decode every run of printable-ASCII-plus-NUL pairs (both byte orders) inside a true binary and
  check each run for the denylist and the domain, refusals reported once. The address-lint PR's
  third local round drafted this (two run patterns, hits at line 0) and set it aside: a heuristic
  is not added inside a fix round.
- Or refuse a NUL-holding blob with no BOM whose bytes are mostly ASCII-plus-NUL pairs as
  unchecked text.
