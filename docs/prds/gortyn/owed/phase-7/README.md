# owed/gortyn/phase-7 — owed items
> **Phase:** Closed
> **Closed-at:** 0.30.0

<!-- tracker:index:begin -->

**[01](./01-the-linux-enroll-does-not-create-the-factors-directory.md)** the Linux `enroll` does not create the factors directory — Fixed · defect · low · cost. Fixed: #735 — a2639a49 and its review round (2026-10-22) — proxd on Linux makes `<state_dir>/approval/factors` at startup (the Mac helper makes it itself, unchanged), just after `Store::open` (which makes the state directory) and before the approval startup line, as its own euid at the one path it reads: `approval/` then `factors/`, each by one non-recursive `mkdir` at 0700, anything already there left as it is, any other failure a WARN with the path as a field and never a refusal, and the state directory never made there; `enroll` is unchanged and creates nothing; the runbook keeps a `mkdir` of both levels only for a seat where the directory is still missing after proxd has started; deviation: candidate 1 (`enroll` creates the directory) withdrawn after #734's review, which found it created mistyped paths, left root-owned directories after `sudo`, and broke P7-8's "nothing on disk while the PIN is asked" (operator ruling, 2026-10-22: candidate (B), creation where the path is derived); pinned by `startup_makes_the_factors_directory_owner_only_and_warns_when_it_cannot`, red under each splice (no `approval/` `mkdir`, mode 0600, the error swallowed, `recursive(true)`; mode 0777 too, under a umask that lets group or other bits through, 022 included), and by `main_makes_the_factors_directory_after_the_store_opens` (the call `cfg(target_os = "linux")`, after `Store::open`, before the startup line), red with the call deleted or moved above `Store::open`.

**[02](./02-an-orphaned-cryptotokenkit-dialog-stalls-a-token-first-mac-seat.md)** an orphaned CryptoTokenKit dialog stalls a token-first Mac seat's next ask — Promoted · defect · low · cost. Promoted-to: future/0315

<!-- owed/gortyn/phase-7/03: unfiled -->

<!-- owed/gortyn/phase-7/04: unfiled -->

<!-- owed/gortyn/phase-7/05: unfiled -->

<!-- owed/gortyn/phase-7/06: unfiled -->

<!-- owed/gortyn/phase-7/07: unfiled -->

<!-- owed/gortyn/phase-7/08: unfiled -->

<!-- owed/gortyn/phase-7/09: unfiled -->

<!-- owed/gortyn/phase-7/10: unfiled -->

<!-- owed/gortyn/phase-7/11: unfiled -->

<!-- owed/gortyn/phase-7/12: unfiled -->

<!-- owed/gortyn/phase-7/13: unfiled -->

<!-- owed/gortyn/phase-7/14: unfiled -->

<!-- owed/gortyn/phase-7/15: unfiled -->

<!-- owed/gortyn/phase-7/16: unfiled -->

<!-- owed/gortyn/phase-7/17: unfiled -->

<!-- owed/gortyn/phase-7/18: unfiled -->

<!-- owed/gortyn/phase-7/19: unfiled -->

<!-- owed/gortyn/phase-7/20: unfiled -->

<!-- tracker:index:end -->
