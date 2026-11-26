# T9c: provenance of the figures owed t9/52 states

Run in the main checkout on 2026-11-17 (mac-dev), against origin/main 1b6d51ec, whose
`tools/review/report.py` is the unfixed checker (sha256 31af3541…). Output verbatim below.

- **Introduced in #608.** `pinned_parts` first appears in d4f6c8cf, which #608's merge
  (39aa6614) brought to main; the later three commits touching the name are #608's own rounds and
  a later fix.
- **The written parts were 7 characters wide.** The two runs' logged totals were "Wrote 24
  file(s), 110523 bytes" (run 43989830766) and "Wrote 26 file(s), 130181 bytes" (run 44002451472).
  `pinned_parts` with `core.abbrev` forced to 7 reproduces both exactly; at 8 it gives 110571 and
  130233. The run logs carry no per-file sizes, so only the totals are compared.

```
$ git log -S pinned_parts --format="%H %s" origin/main -- tools/review/report.py   # oldest last
0e6f72e87ef6ba15b6c60c64e099d311ac7899f9 fix(review): a non-UTF-8 name never certifies; a type change is one path
4a6ed59911580f0682a8798eb0603f591062fdf1 fix(review): #608 review round 1 — the patch findings
21301b5355ef1b2d0ec423da4241ef1db9a02a09 fix(review): the per-file diffs certify coverage; the leading-diff rule goes
d4f6c8cf3a793480f96e9c35c4588f5724d9db26 feat(review): the workflow writes per-file diffs and the request names them

$ git log --merges --ancestry-path d4f6c8cf..1b6d51ec --format="%H %s" | tail -1
39aa6614ec4c1aeb354d8cda4b59aebc7b523a58 Merge pull request #608 from proxenos-systems/tools/review-diff-files

# pinned_parts at origin/main 1b6d51ec, core.abbrev forced to each width, over the two runs ranges (main checkout):
7833d813..b95a15fd width 7: 24 file(s), 110523 bytes
7833d813..b95a15fd width 8: 24 file(s), 110571 bytes
7833d813..fdbd137a width 7: 26 file(s), 130181 bytes
7833d813..fdbd137a width 8: 26 file(s), 130233 bytes
```
