# Splice predictions — S-home-one-only (head 7207852e)

Splice (one line): in collectVerdicts, `for (const h of homes) text = text.replace(...)` -> `for (const h of homes.slice(0, 1)) text = text.replace(...)`, so only the first (longest) home is ever shortened; the `left` refusal still scans every home.

Control (clean tree), suite evidence-self-test: MET.
Splice, suite evidence-self-test: VIOLATED.

Predicted failure: the two-host call (home ["/home/box","/Users/someone"], sorted longest first -> "/Users/someone" shortened, "/home/box" not) is not inside expectThrow, so the refusal propagates uncaught out of selfTest:
  ERROR: the show object for <r1> still holds the local path "/home/box" after shortening — nothing written
(exit 1). The "self-test: a two-host line was not shortened" message is NOT expected, because the refusal fires first inside collectVerdicts.
