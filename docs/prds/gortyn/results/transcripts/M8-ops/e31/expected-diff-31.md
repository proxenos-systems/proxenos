# Expected diff — the seq-13 signing (gortyn/7.5 + gortyn/8.5), epoch 30 → 31, grant seq 12 → 13

Written 2026-10-22 BEFORE the import. Request `request-31.json` sha256 `95f9fe5e…74bae051`, composed
2026-10-22T20:07:27Z (N = 1792699647) from snapshot-30 `e4d95834…` + set-12 `fe619aab…`, mesh-root `1a7dcf9c…`
(main `b63e7072`). **Any mismatch with the phone screen means CANCEL. Do not sign.**

- Root: the PRODUCTION phone root `9ed016be c53df028`, not the iPad. It signs epoch **31** / grant seq **13**.
- Members 5 → 5, unchanged: mac-dev `47a22b92` · odin-dev `c41d6486` · mjolnir `605462cd` · agora `23ce9d5d` ·
  pub `e1f22cd0`. Removed none; new none. Relays: fsn1 unchanged.
- Grants: replace, 8 → 11. REVOKED 1: `touch-mac-dev-github-finite-1`. CHANGED 0. Unchanged 7.
- ADDED 4 (not_before 2026-10-22T20:07:27Z):
  - A `touch-odin-dev-github-finite-1`: odin-dev, allowance, key `SHA256:0W4tWC…1Tuo`, userauth `git` to GitHub's
    3 host keys, 6 uses, until 2026-12-20T18:14:25Z. Copy reads "(today: Touch ID at this seat)": stale by design
    (at odin it is the YubiKey 39070350, PIN + touch); every other clause holds.
  - B `touch-mac-dev-github-finite-2`: mac-dev, allowance, key `SHA256:GtSwEbzz…BIT8`, userauth `git` to GitHub,
    6 uses, until 2026-12-20T18:14:25Z.
  - (c) `ssh-signing-mac-dev-odin-dev-from-mjolnir-1`: mac-dev, standing, key `SHA256:17bkgg…3vVw`, requester
    mjolnir `605462cd` only, userauth `dustin` to odin-dev's 3 host keys (`H1ZFye…`, `M/348Q…`, `aG5eeF…`),
    no budget, until 2026-10-29T20:07:27Z (7 days).
  - (d) `ssh-odin-dev-from-mjolnir-1`: odin-dev admission, dialer mjolnir `605462cd`, ssh, until 2026-10-29T20:07:27Z.
- Certs: every member re-minted, not_after ≈ sign time + 30 d (≈ 2026-11-21).
- Reference only: the e30 words — mac-dev jersey-stairway-georgia-oregon · odin-dev georgia-high-cola-sweet ·
  mjolnir sweet-delaware-hot-earth · agora bulldog-oranges-vermont-oregon · pub cola-twenty-tango-bulldog.
