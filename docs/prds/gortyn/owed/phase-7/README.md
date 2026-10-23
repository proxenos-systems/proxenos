# owed/gortyn/phase-7 — owed items
> **Phase:** Closed
> **Closed-at:** 0.30.0

<!-- tracker:index:begin -->

**[01](./01-the-linux-enroll-does-not-create-the-factors-directory.md)** the Linux `enroll` does not create the factors directory — Fixed · defect · low · cost. Fixed: 1d7271c6 (2026-10-22) — candidate 1 (operator ruling, 2026-10-22): `enroll` makes the directory's parent and then the directory, each by one non-recursive `mkdir` at 0700, just before `check_dir`, which is unchanged; the parent's `mkdir` fails without the state directory, so at most two levels are created and a wrong path still refuses; an existing directory, parent, link or file is untouched; deviation: the bound is by construction rather than the ruled explicit grandparent check, which a splice showed redundant (arbiter ruling, 2026-10-22), and unlike the Mac helper (at write time, every intermediate) the directory is made before the token step, so a failed enroll leaves an empty 0700 directory the next one proceeds over; the runbook's `mkdir`/`chmod` step is gone; pinned by `an_absent_factors_directory_is_created_owner_only` and the three-levels row of `a_directory_proxd_would_not_read_is_refused_first`, red under each splice (no call, `recursive(true)`, mode 0755, no parent `mkdir`).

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
