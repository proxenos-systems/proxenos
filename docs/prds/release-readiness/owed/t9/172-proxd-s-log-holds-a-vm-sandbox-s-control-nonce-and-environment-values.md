# owed/release-readiness/t9/172 — proxd's log holds a VM sandbox's control nonce and environment values

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Before the first build that goes to an outside tester (operator, 2026-12-23; rr-nonce-log-4).
> **Filed:** 2026-12-23 — the mesh-door lane, while planning t13/199's boot lines; confirmed by the arbiter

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
- The store keeps each sandbox's spec, literal values included, in its database row. That is meant, and is no log.
- Transcripts of our own test runs in this repository hold such lines too. Their nonces are spent, and their values are
  the recipes' defaults and a placeholder key.

## Candidate fix

- **In the PR that files this item:** proxd leaves out a console line that contains `proxenos.nonce=` or
  `proxenos.env.`, its own two tokens, and logs that it did (`cmdline.rs`, `loggable`). One check for the three
  backends, which also covers a cut line and an escaped one. A guest that prints one of the tokens itself loses
  that whole line from the log, with anything else that was written on it before the next newline. A value that a guest
  program prints without a token stays.
- **Still owed: Windows.** Its reader has the check and a test; that the test fails without it is not yet shown there.
- **Not taken:** the kernel's `quiet` setting. It hides the two kernel lines and every other boot line with them,
  which t13/199 needs, and it leaves the VMM's line. Nor replacing the exact values: a cut or escaped one is missed.
- **The root:** the values reach the guest in the frame that already carries credentials (`future/0222`, "The option").
  A design change. Neither way cleans logs written before it.
