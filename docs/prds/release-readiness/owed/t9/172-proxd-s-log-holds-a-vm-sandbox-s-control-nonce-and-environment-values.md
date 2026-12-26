# owed/release-readiness/t9/172 — proxd's log holds a VM sandbox's control nonce and environment values

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Before the first build that goes to an outside tester (operator, 2026-12-23; rr-nonce-log-4).
> **Filed:** 2026-12-23 — the mesh-door lane, while planning t13/199's boot lines; confirmed by the arbiter
> **Fixed:** PR #1040 (2026-12-23) — shipped crates/proxenos-sandbox/src/backend/cmdline.rs::loggable; deviation the tests feed each backend's reader a made-up console, the log of a real guest was searched on Linux only, once and before the review, a value that a guest program prints without one of the two tokens is logged as before, a valid foreign byte inside a token hides it, logs written before are not cleaned, and the error text of a failed create is owed t9/173; pin crates/proxenos-sandbox/src/backend/cmdline.rs::a_line_with_the_nonce_or_an_env_value_is_left_out_of_the_log; run 20261223-201006Z-18411-000000 MET 0/1; applies when a sandbox runs on a VM tier (Firecracker, AVF or HCS)

## The gap

On a VM tier, proxd passes a sandbox's literal environment values and its one-time control nonce on the guest kernel's
command line (`crates/proxenos-sandbox/src/backend/cmdline.rs`, `assemble_guest_cmdline`). It also logged each line of
the guest's console at `info`, its default level. The console repeats the command line, so both ended up in proxd's log:

- **Linux (Firecracker): three lines per sandbox.** The VMM logs the request that carries the line, and the guest
  kernel prints it twice. All three were in CI's test logs, the first also in a real proxd's log (T7h, arm F).
- **Windows (HCS): two lines,** from the kernel. Seen under a real proxd that launched a recipe (M9.10).
- **macOS (AVF): none seen.** The guest's console starts 0.13 s into the boot, after the kernel has printed the line.

A recipe's `extra_env` and a create call's literal values are the user's own text. `invariants.md`,
foundation/phase-4 (`phase-4-summary.md`) and byzantion/phase-7 (`phase-7-windows-seat.md`) say that the nonce is never
persisted. That held for proxd's table and its store, but not for its log: under systemd, and in a log file, it was.

## Bounds

- Credentials given by handle never ride the command line. A secret that a user typed as a plain value does.
- The nonce is spent at the guest's first hello. The values stay in the log as long as the log is kept.
- Who can read the log was not measured: on Linux it is the systemd journal, on Windows the place was not looked up.
- t13/02 asks a tester to send us proxd's log. It would have carried these values.
- The kernel cuts its line at about 1,000 characters (M9.10, inside a value). The VMM's line is whole.
- macOS rests on ten boots in four test logs with October's guest kernel. A new one could print more.
- The error text of a failed create is t9/173. The gap was read in the code and in logs of the repository or CI.
- A line that another writer on the same stream breaks in two: its second part has no token and is logged. Not looked for.
- *2026-12-24:* a token with a valid foreign byte in it, other than a carriage return, is missed; such a line is logged if it has no whole token.
- The store keeps each sandbox's spec, literal values included, in its database row. That is meant, and is no log. *2026-12-25: a new row leaves them out (rr-operator-sandbox-rows-1); rows from before keep them.*
- Transcripts of our own test runs in this repository hold such lines too. Their nonces are spent, and their values are
  the recipes' defaults and a placeholder key.

## Candidate fix

- **Shipped in PR #1040:** one check for the three backends (`cmdline.rs`, `loggable`), which also covers a cut line and
  an escaped one. A guest that prints one of the two tokens itself loses that whole line from the log, with anything
  else that was written on it before the next newline. A value that a guest program prints without a token stays.
- **Proved** in one batch at a29cd664, after the review: four controls pass, and each of nine changes makes its test fail.
  The run in `Fixed:` is the check switched off. One more for each reader, its lines logged raw (MET, 0/1): macOS
  `20261223-201028Z-29894-000000`, Firecracker's on native Linux `20261223-201122Z-2096329-000000`, Windows
  `20261223-201331Z-5780-000000`. The PR's description lists all thirteen runs.
- **Not taken:** the kernel's `quiet` setting. It hides the two kernel lines and every other boot line with them,
  which t13/199 needs, and it leaves the VMM's line. Nor replacing the exact values: a cut or escaped one is missed.
- **The root:** the values reach the guest in the frame that already carries credentials (`future/0222`, "The option").
  A design change. Neither way cleans logs written before it.
