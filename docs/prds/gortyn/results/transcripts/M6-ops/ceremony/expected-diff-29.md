# Expected diff — gortyn/6.5 ceremony, epoch 28 → 29, grant seq 10 → 11

Written 2026-10-06 BEFORE the import. Request `request-29.json` sha256 `36cd96c9…8776ab`
(composed 18:10:20Z from snapshot-28 `5ddd0793…` + set-10 `db62cb25…`, mesh-root `29f800f8…` at
`106b22ac`). N = 1791310172 (18:09:32Z); T_6 = 1791327600 (23:00:00Z = 16:00 PDT).

**Any mismatch with the phone screen means CANCEL. Do not sign.**

## Root
- The PRODUCTION phone root, fingerprint `9ed016be c53df028`. NOT the iPad (`145240df…`).
- Baseline shown: last signed epoch **28**, grant seq **10**. The phone signs **29** / **11**.

## Members: 5 → 5 (unchanged)
Kept, keys verbatim: mac-dev `47a22b92` · odin-dev `c41d6486` · mjolnir `605462cd` · agora `23ce9d5d` ·
pub `e1f22cd0`. Removed: **none**. New: **none**.

## Relays
- fsn1 (`https://fsn1.relay.proxenos.systems`, eu-fsn1) unchanged.

## Grants: replace, 4 → 7 — "… — 3 added"
REVOKED: **none**. CHANGED: **none**. REISSUED: **none**.

Unchanged (4): `ssh-odin-dev-from-mac-dev-incl-sandboxes-3`, `offload-hosted-fallback-mac-dev-3`,
`ssh-signing-mac-dev-github-2`, `ssh-signing-mac-dev-odin-dev-1`.

ADDED (3), all seat mac-dev `47a22b92`, subject `656beaca`, self-requester only (no peer requester),
not_before 2026-10-06T18:09:32Z. **Each card's copy must read "An allowance: each use needs a
user-verified human approval (today: Touch ID at this seat), …". A card reading "Requires a live human
decision per use — no channel exists yet, so this grant DENIES until one does" = an OLD build: STOP.**
1. `touch-mac-dev-github-finite-1` — key `SHA256:LVaTK/Hz…OB12U` (K_F); login (userauth) as `git` to
   GitHub's 3 host keys (`+DiY3wvv…`, `p2QAMXNI…`, `uNiVztks…`); **4 uses**; until
   2026-12-20T18:14:25Z (6480293 s ≈ 75 d — raw seconds if the app shows non-whole days).
2. `touch-mac-dev-github-unlimited-1` — key `SHA256:8bDH0KK2…JsVY` (K_U); **BOTH**: login as `git` to the
   same 3 GitHub host keys AND commit/tag signing (sshsig) in namespace `git` **anywhere — no
   destination**; **"Unbounded — asks are not capped"**; until 2026-12-20T18:14:25Z.
3. `touch-mac-dev-sshsig-expiring-1` — key `SHA256:bPpsAfqO…DvCc` (K_X); sshsig namespace `git` only (no
   login); **1 use**; until **2026-10-06T23:00:00Z** (17428 s = 4 h 50 min 28 s).

## Certs
- Every member re-minted: `not_after` = sign time + 30 d, about **2026-11-05**. The current certs end
  2026-10-30; this is the certs-only re-mint owed by 2026-10-23.

## Reference only (NOT a match criterion)
The e28 confirmation words (a re-mint may change them): mac-dev jersey-stairway-georgia-oregon · odin-dev
georgia-high-cola-sweet · mjolnir sweet-delaware-hot-earth · agora bulldog-oranges-vermont-oregon · pub
cola-twenty-tango-bulldog.
