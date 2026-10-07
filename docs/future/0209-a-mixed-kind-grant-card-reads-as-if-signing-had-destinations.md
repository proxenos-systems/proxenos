# future/0209 — A mixed-kind grant card reads as if signing had destinations

> **Status:** Open
> **Kind:** defect
> **Severity:** trivial
> **Blocking:** Not blocking. Two renderings on Proxenos Root's approval screen at the gortyn/6.5
> fleet-ops window (2026-10-06, request 29; `docs/prds/gortyn/results/transcripts/M6-ops/ceremony/phone/request-29-{3,4}.png`,
> reviewed in `review-29.txt`). (1) **Destinations beside `kind: sshsig`.** The unlimited
> allowance covers two kinds, `userauth` and `sshsig` (namespace `git`). Its card lists `kind:
> sshsig`, `kind: userauth`, `user: git`, three `destination:` host keys, then `sshsig namespace:
> git`. The destinations bind only the logins: an SSHSIG signature carries no destination, so the
> record permits a `git`-namespace signature with no host attached (the 6.5 design's ruling R-C,
> `results/M6.5-real-fleet.md`). Read top to bottom, the card says signing is limited to three
> hosts. (2) **"1 uses".** The one-use allowance's budget line reads `1 uses — spent per ATTEMPT,
> not per request` (`GrantDiff.swift:535`). Neither changes what is signed; the first misleads
> the one person who reads the card.
> **Trigger:** the next change to `GrantDiff.swift`, the same trigger as
> [`0131`](0131-the-approval-surface-after-the-first-renewal-shaped-ceremony.md).
> **Related:** [`0131`](0131-the-approval-surface-after-the-first-renewal-shaped-ceremony.md) (the
> approval screen's other findings; the raw-seconds window recurred at this ceremony),
> [`0203`](0203-the-reissued-pairing-rule-lives-only-in-swift.md) (rendering rules that live only
> in Swift).

## The fix, roughly

- Group a mixed-kind record's rows by kind: the login rows (`user`, `destination`) under
  `userauth`, the namespace under `sshsig`, with one line saying an SSHSIG signature names no
  destination.
- Singular for one use (`1 use`), with a row in `GrantRenderingTests.swift` beside the 4- and
  500-use cases.

The review on the day caught both by reading the card against the composed request
(`review-29.txt`); the signed bytes were checked offline as at every ceremony
(`offline-verify-29.txt`).
