# owed/release-readiness/t13/47 — `evidence.mjs verdicts` refuses every odin run whose root was given via /home

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user or tester: collecting an odin run's verdict needs `--home
> /home/<x>` named by hand; the refusal fails closed (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — #801 (B20's F2 record), found while collecting the F2 splice runs' verdicts; ruling rr-main-findings-9; number assigned by proxenos-cf

## The gap

On odin (Fedora Atomic), `/home` is a symlink to `/var/home`. A panoptest run started with
`--root /home/dustin/fleet/<tree>` records the two spellings in different fields:

- `context.config_root` holds the physical path, `/var/home/dustin/fleet/<tree>`;
- the command line, `target.argv`, holds the logical one, e.g.
  `panoptest:/home/dustin/fleet/<tree>/.panoptest/runs/<id>/nextest-tool.toml`.

`evidence.mjs verdicts` (#799) shortens the run's own roots (`worktree_root`, `config_root`) to
`<worktree>` and the collecting host's home to `~`. It then refuses any string still holding a
home-shaped path (`HOME_SHAPED`). On the Mac, the collecting home is `/Users/dustin`, so odin's
`/home/dustin/…` in `argv` survives both shortenings, and the run is refused with nothing written.
Every odin run whose root was spelled via `/home` hits this. Found 2026-11-04 on #801's four odin
verifier runs (`20261104-062528Z-857517-000000`, `-062543Z-863271-`, `-062557Z-868761-`, control
`-062651Z-876257-`). Each `meta.json` holds `/home/dustin` in `argv` and `/var/home/dustin` in
`config_root`, and the arbiter confirmed with main's tool that they are refused.

The refusal fails closed: no local path is ever committed. The cost is a verdict that cannot be
carried without a workaround.

## Stopgap

B17 found this stopgap and the arbiter reproduced it (17 of 17 written for T13j, zero
leftovers): run the collector with `HOME` set to odin's logical home, so the `argv` spelling
becomes `~`:

```
HOME=/home/dustin node tools/evidence/evidence.mjs verdicts --record <name> --root "$PWD" --from <dir>
```

It fits only a record whose cited runs are all odin runs. `verdicts` collects every run id the
record's close texts cite at its rev, from the store under `--root` first and `--from` second, and
with `HOME` overridden the collecting host's own home is no longer shortened: a Mac run's path
still trips the refusal (fail-closed).

*Dated note (2026-11-04, release-readiness/T13k, rr-b20-record-5):* `verdicts --home <path>`
(repeatable; default the local home) replaces the `HOME=` override as the disclosed workaround.
It names each home to shorten, so a record citing both Mac and odin runs (T13k, the first one)
is collected in one pass: `--home /Users/dustin --home /home/dustin`. Under the `HOME=` stopgap
such a record could not be written at all. The gap itself is unchanged: an odin run rooted via
`/home` still carries both spellings, and the caller must name the logical one. The candidate
fixes below stand.

## Candidate fixes (unverified)

- **Start odin runs from the physical path.** Give panoptest `--root /var/home/…` (or `cd` into it
  first), so `argv` and `config_root` share one spelling. The testing skill and the verifier briefs
  would say so. This fixes new runs only; the existing ones still need the stopgap.
- **Shorten the canonical form too.** In `verdicts`, also replace each root's other spelling: the
  `realpath` when the collector can resolve it, or the `/home` ↔ `/var/home` pair named in the
  metadata. Then add a self-test case for a run whose `argv` and `config_root` differ only by that
  prefix. This covers existing runs, but teaches the tool one OS's layout.
