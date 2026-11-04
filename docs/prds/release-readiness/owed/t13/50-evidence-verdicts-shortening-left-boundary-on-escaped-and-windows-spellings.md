# owed/release-readiness/t13/50 — `evidence.mjs verdicts`: the shortening's left boundary on escaped and Windows spellings

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-11-04 — #805's local round on its boundary fix (the fixer, `/code-review medium --fix`, findings 2, 3 and 5), filed owed by the arbiter's ruling rr-b20-record-7; number claimed from proxenos-cf

## The gap

`verdicts` shortens a cited run's worktree root to `<worktree>`, and each named home to `~`, in
the run's minified JSON text. #805 gave that shortening a left boundary: no match where a path
character (`[\w.~/-]`) precedes the path. Without it, `--home /home/<x>` turned odin's physical
`/var/home/<x>` into `/var~`, which no refusal saw. The boundary reads the JSON text, not the
decoded strings, and that leaves two edges, plus one shape refused by design:

- **A path right after a JSON escape is refused, not shortened (fail-closed).** In `\n/home/<x>`,
  the escape's letter `n` is a `\w` character, so a home or root that starts an output line is
  left whole, and the run is refused with "still holds the local path". Before the boundary,
  such a run was collected. Measured: none of T13k's 9 cited runs holds `\\[nrt]/(home|Users)`.
  T13k re-collects byte-identical under the boundary.
- **A Windows verbatim path is still shortened into another path (pre-existing).** `\` is not in
  the boundary's set, so with home `C:\Users\<x>`, a run holding `\\?\C:\Users\<x>\y` (the form
  Rust's `canonicalize` returns on Windows) is written as `\\?\~\y`. This is the Windows twin of
  the `/var~` case. No cited run comes from a Windows host yet.
- **A path glued to a flag is refused (by design).** `-I/home/<x>/inc`: the `I` precedes the
  path, so the run is refused. Shortening there would mean guessing where the flag ends.

## Candidate fixes (unverified)

- **(a) The round's own patch** (kept beside #805's report as `fixer-round2.patch`, not
  committed): a lookbehind that admits a `\n`, `\r` or `\t` escape and counts `\` as a path
  character. That is `(?:(?<=\\[nrt])|(?<![\w.~/\\-]))`, plus four self-test cases. Known edge:
  a literal backslash followed by `n` reads as an escape. The arbiter did not take it into #805
  (rule F): it would have been a fourth attempt at this regex inside a fix round.
- **(b) Shorten decoded values, not the text.** Walk the parsed JSON, shorten each string by a
  path-aware prefix check (a separator, or the start of the string, before the path), and
  re-serialize. This removes the escape edge entirely. It costs the "the bytes are panoptest's,
  minified" property that the README's operator-approved wording states, so it needs that
  wording revisited.

*Dated note (2026-11-04, #805, rr-b20-record-8):* the boundary became an allow-list before #805
pushed it. A path is shortened only at the string's start or after whitespace, `=` or a `:` that
does not end a lone drive letter (`(?<=["\s=]|(?<![\s"=:][A-Za-z]):)`), and refused after
anything else (`C:/home/<x>` included). #805's read-only pre-check found that the
deny-list let `/mnt/café/home/<x>` and `/srv/c++/home/<x>` through as `/mnt/café~` and
`/srv/c++~`. Measured at the allow-list (node, against its `at()`):
- **the Windows verbatim path is closed:** `\\?\C:\Users\<x>\y` is left whole and refused, no
  longer shortened to `\\?\~`;
- **the escape case is unchanged:** `\n/home/<x>` is still refused, not shortened (fail-closed);
- **the glued flag is unchanged:** `-I/home/<x>` is still refused, by design.
Shapes the deny-list shortened that the allow-list now refuses, fail-closed by design: a path
after `'`, `,`, `(`, `[` or `;` (a single-quoted `cd '/home/<x>'`, a comma-separated list).
The item stays Owed for the escape case. Candidate (a)'s escape allowance would now go into the
allow-list.
