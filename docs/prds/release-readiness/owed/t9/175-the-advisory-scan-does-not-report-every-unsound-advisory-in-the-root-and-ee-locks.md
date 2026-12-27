# owed/release-readiness/t9/175 — The advisory scan does not report every unsound advisory in the root and ee/ locks

> **Status:** Fixed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Before 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the lane that built `future/0240`
> **Fixed:** fad2410ad8a91711a055cbbf52bd5fb86b668ced (2026-12-27) — shipped deny.toml::unsound; deviation `glib` needed no accepted risk, and all four `deny.toml` files also set `unmaintained` to "all"; pin none a test is possible, with made-up advisories in a local database as `future/0240` shows, but none is built, so a later edit could take a setting out unseen (rr-operator-advisory-close-1); run none; applies when always

## The gap

RustSec marks a crate "unsound" when safe code can cause undefined behaviour through it. advlane-3 point 3 decided
that the daily lane reports these. `cargo-deny` has a setting for it, `unsound`, whose default covers only the crates a
workspace names itself. The root `deny.toml` and `ee/deny.toml` do not set it, so an unsound crate that comes in through
another crate is not reported. `ee/deny.toml` also lacks `yanked = "deny"`, which the root has.

What it hides today, measured 2026-12-23 with cargo-deny 0.20.2 and `unsound = "all"`: three advisories, four findings.

| Advisory | Lock | How it comes in | Is the unsound code used? | Fix | Recommended |
|---|---|---|---|---|---|
| RUSTSEC-2026-0221, `event-listener` 5.4.1 | root | `sqlx-core` 0.8.6, so in `proxd` | No: it is in `StackSlot`, made by the `listener!` macro; `sqlx-core` uses neither | `cargo update -p event-listener`: 5.4.2, one package changes | fix |
| the same | `ee/` | `sqlx-core` 0.8.6 | No, as above | the same command in `ee/`: 5.4.2; `concurrent-queue` drops out | fix |
| RUSTSEC-2026-0486, `rustix` 1.1.4 | `ee/` | `tempfile`, for tests only | No: it is in the extended-attribute calls, and `tempfile` makes none | `cargo update -p rustix`: 1.1.7 (the root has the fixed 1.1.6); `libc` moves too | fix |
| RUSTSEC-2024-0429, `glib` 0.18.5 | root | Tauri's GTK 3 crates, so only in the Linux desktop app | Not found: a search of the GTK, WebKit, `tao`, `wry`, `muda` and Tauri sources and of the app's own code finds no use of `VariantStrIter` | was none: the fix is in 0.20, and `gtk` 0.18 requires `glib` 0.18 | done, #1114: see Bounds |

## Bounds

- The two configurations that `future/0240` added, for the iOS and macOS libraries, set both.
- The table's fourth column was read in the sources of the locked versions. When this was filed, no build or test had
  run with the updated locks.
- *(Note, 2026-12-27: #1114 moved Tauri to 2.13.1 and with it `glib` to 0.22.11, so RUSTSEC-2024-0429 is fixed and
  there is no risk to accept. Measured on `main` at 5dcf30ac with cargo-deny 0.20.2, advisory-db 3efcfee5 and
  `unsound = "all"`: the root check fails on RUSTSEC-2026-0221 alone.)*
- *(Shown, 2026-12-27, cargo-deny 0.20.2 and 0.22.3, advisory-db 3efcfee5.)* With the new settings all four checks pass
  once the root and `ee/` locks are updated. On `main`'s locks at 5dcf30ac the root check fails on RUSTSEC-2026-0221,
  and `ee/` on that and RUSTSEC-2026-0486; with the `unsound` line taken out both pass. Without `unmaintained`, 0.22.3
  no longer sees two accepted entries of the root, RUSTSEC-2024-0436 and RUSTSEC-2026-0543. With a yanked release put
  into the `ee/` lock, that check passes without its `yanked` line and fails with it.
- *(Limit: cargo-deny leaves out an advisory that has no number yet, so "every" means every numbered one.)*

## Candidate fix

One PR: the two lock updates; then `unsound = "all"` in both files and `yanked = "deny"` in `ee/deny.toml`.
The setting goes in last or together with the rest: alone it turns the lane red.

The same PR brings the root and `ee/` steps of `advisories.yml` level with the two newer ones (both found in the review of
#1050): `ee/` tests that its `deny.toml` exists and names it with `--config`, because without the file the check falls back
to the root's and passes; and the summaries of both say to read the log first when a step reported no finding.

Show that it works: on the root lock from before its update (`event-listener` 5.4.1) the root check is red and names
RUSTSEC-2026-0221; on the updated lock it passes.
