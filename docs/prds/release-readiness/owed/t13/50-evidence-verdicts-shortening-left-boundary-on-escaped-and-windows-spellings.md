# owed/release-readiness/t13/50 — `evidence.mjs verdicts`: the shortening's left boundary on escaped and Windows spellings

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-11-04 — #805's local round on its boundary fix (the fixer, `/code-review medium --fix`, findings 2, 3 and 5), filed owed by the arbiter's ruling rr-b20-record-7; number claimed from proxenos-cf
> **Fixed:** PR #805, 4a56fa3c, 4c62063e, bdd50a89, 0329622c and 2af11440 (2026-11-04) — merged adb60fd0; candidate (b): `verdicts` shortens each string's decoded value, a root or home only as the value's whole leading path (at its start, after `panoptest:` or one `--flag=`), and refuses every other occurrence; so the Windows verbatim path and the `/var~` twin are refused, never shortened into another path, and a path spelled with JSON escapes is read decoded. NOT fixed, two accepted fail-closed shapes: a path right after a newline is refused, not shortened (rr-b20-record-9), and a short or generic local home refuses unrelated strings that contain it (rr-b20-record-12). This line supersedes the dated notes' filing as the class record. Pinned by `evidence.mjs --self-test`, proved to discriminate at main 024850cb (record T13s; suite `evidence-self-test`, generic parser, expect pass, so a splice reads VIOLATED; read from the raw log): splice E2 (`498c8a3f2940501b`, the raw token shortened, not the decoded value) `20261118-001226Z-59711-000000` VIOLATED ("still holds the local path"); E3 (`2212bed19ed061e8`, `/var` admitted before `/home/`) `20261118-001228Z-59993-000000` VIOLATED ("a named home inside a longer path was not refused"); E4 (`acd314e8342558e8`, the verbatim prefix admitted before a drive path) `20261118-001229Z-60441-000000` VIOLATED ("a Windows home behind the verbatim prefix was not refused"); each exit 1; control `20261118-001201Z-47178-000000` MET, exit 0.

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

*Dated note (2026-11-04, #805, rr-b20-record-9 (D)):* #805 implements candidate (b) before it
merges. The two allow-list notes above describe text-level boundaries that #805's pre-check
showed can be bypassed: `;C:`, `,C:`, `(C:`, `\nC:` and `\\?\C:/` still became `C:~`, and every
boundary character is legal inside a Unix path. `verdicts` now shortens each string's DECODED value.
A root or home is replaced only where it is the value's whole leading path (the value itself, or
followed by `/` or `\`), at the value's start, after `panoptest:`, or after one `--flag=`. Every
other occurrence is refused. The self-test asserts a refusal for every shape measured in #805: a
newline (JSON's `\n`) before the path, the glued flag, the Windows verbatim path, `/var/home`, a non-ASCII or `+` directory,
a space in a directory name, a Unix `:` directory, and `C:` at a value's start and after `;`, `,`,
`(` and a newline. Two shapes changed relative to #799:
- a path after a space (prose) is now refused, because a space inside a directory name cannot be
  told apart from it;
- a path spelled with JSON's `\/` is now shortened, because it is the same decoded value.
T13k re-collects byte-identical. The item stays filed at low as the class record (the operator,
rr-b20-record-9); its fate is the close triage's.

*Dated note (2026-11-17, rr-owed-verify-fates-1):* the operator decided this item's fate and closed it Fixed; the escape case it stayed Owed for is named in the Fixed line as not fixed, accepted fail-closed.

*Dated note (2026-11-04, #805's delta round, rr-b20-record-12):* the local home is always among the
homes, shortened and checked, even when `--home` names others (rr-b20-record-11). The refusal
behind "checked" is a substring test, so a short or generic local home also refuses unrelated
strings that contain it: with `HOME=/root`, a cited run holding `/srv/rootfs/x` or
`/opt/root/...` is refused, and nothing is written. This fails closed. The workaround is to
collect from a host whose home is distinctive. The arbiter ruled the code and the README's
wording unchanged (rr-b20-record-12 (a)).
