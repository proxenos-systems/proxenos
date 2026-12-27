# owed/release-readiness/t9/180 — The daily advisory check does not report an advisory that has no number yet

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** The first release (operator, 2026-12-27).
> **Filed:** 2026-12-27 — the local review of `t9/175`

## The gap

RustSec can add an advisory to its database before it has a number (`RUSTSEC-0000-0000`). `cargo-deny` leaves such an entry
out and says so only in a debug line, so the daily check reads "advisories ok".

**How long that lasts,** read from the history of advisory-db for the year to 2026-12-27 (commit a2b2d223): 804 entries came
in without a number. Half had it within 11 minutes, 26 waited more than a day, and the longest waited 75 hours. On
2026-12-27 none is left without one.

**It has happened to us:** the entry for `z3` 0.21.1, then in the root lock, came on 2026-12-24 and got its number,
RUSTSEC-2026-0725, on 2026-12-27. Until then the daily check could not show it. The move to `z3` 0.25.1 on the same day
cleared it.

## Bounds

- Once it has a number, the next daily run reports it, if its crate is in the graph that one of the four checks reads.
- A crate outside those graphs stays unreported, with or without a number:
  - `zbus` 4.4.0 (RUSTSEC-2026-0724) stands in the root lock as an optional dependency of `keyring` that we do not turn on.
    It is not built, and the root check passes with that advisory in the database (shown with a2b2d223).
  - `p9`, our vendored copy: `future/0172`. The lock of `spikes/iroh-mesh`: `t9/176`.
- The release workflow checks no advisories, with or without a number.

## Candidate fix

Chosen by the operator (rr-operator-advisory-release-1), in a PR of its own:

- The usual check of all four locks becomes the first job of `release.yml`, and every build waits for it.
- `docs/build/release.md` gets a step by hand for advisories without a number, beside the one for `p9`: `cargo-deny` runs once
  more, offline, on a copy of the database in which each such entry has a made-up number of its own. With one number for
  all of them, `cargo-deny` keeps the first entry and drops the others with only a warning (shown with 0.20.2).
- The daily check stays as it is. A red on a made-up number could not be accepted in writing.
