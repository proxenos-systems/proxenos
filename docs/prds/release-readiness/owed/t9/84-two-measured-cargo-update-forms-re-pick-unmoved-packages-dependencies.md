# owed/release-readiness/t9/84 — Two measured cargo update forms re-pick unmoved packages' dependencies in the root lock
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-11-24 — the iroh 1.5.0 bump lane, from its lock move (rr-iroh-bump-lock-2)
> **Blocking:** None (the operator's ruling rr-arb97-lock-cycle-blocking-1, 2026-11-24): not a release gate.

With cargo 1.98.0 (797e8a9bc 2026-08-05), two no-op `cargo update` forms were measured on the root
lock. Both changed which already-locked version some unmoved packages depend on, without adding
or removing any package version:

- `cargo update -p iroh --precise <version>` flips 19 packages' dependency picks on each run,
  with period 2: the first run from main's lock flips them, the second puts them back, and so
  on. The 19 are anstyle-query, anstyle-wincon, data-encoding-macro-internal, dirs-sys, errno,
  muda, nu-ansi-term, num_enum_derive, quinn-udp, rustix, rustls-platform-verifier, seize,
  socket2, syn 1.0.109, tempfile, tray-icon, uds_windows, winapi-util and window-vibrancy. Most
  are `windows-sys` picks among versions already locked (0.48.0, 0.59.0, 0.60.2, 0.61.2). The
  others are syn 1 or 2 for data-encoding-macro-internal, and proc-macro-crate 1.3.1 or 2.0.2 for
  num_enum_derive. The same form changed tauri-utils' toml pick once (1.1.2+spec-1.1.0 to
  0.9.12+spec-1.1.0), and it then stayed. Measured six runs from main's lock and three from the
  bumped lock, each result compared with `cmp`. Both spike locks (spikes/iroh-mesh and
  spikes/context-delta) showed the same period-2 flip on their own sets.
- `cargo update -p sqlx --precise 0.8.6` (sqlx is not in iroh's tree), run from main's lock after
  the iroh form's two runs, with tauri-utils' pick already taken, re-picked a different 15 lists,
  each to `windows-sys` 0.61.2. A second run returned 14 of them, but not winapi-util, so
  two runs did not restore the start.

Other forms were not measured. Builds do not change the lock: nextest, clippy and `cargo metadata`
leave it as it is. Why the resolver re-picks is not known. Measured on 2026-11-24 from origin/main
`e3ba77bdddef82036f43ce507232f9036af6a5d7`.

**What a lock change must do until this is fixed:** compare every unmoved package's dependency
list with the base lock, and declare each change in the commit message. For the iroh form,
running it once more puts its 19 back at the base picks; the iroh 1.5.0 move landed that way,
with those 19 lists byte-equal to main's. How to put a moved pick back with another form is not
established.

Open ends:
- A check that fails a lock change touching an unmoved package's dependency list unless the
  change declares it.
- A report to cargo upstream, with a reduced reproduction.
