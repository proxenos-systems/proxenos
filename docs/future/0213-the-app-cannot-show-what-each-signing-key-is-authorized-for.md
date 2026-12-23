# future/0213 — The app cannot show what each signing key is authorized for

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2), in the track ux-desktop (T4) of
> the release-readiness PRD (docs/prds/release-readiness/README.md). What is left is the keys
> that no record covers; the records half is built. As filed: the desktop app's Grants pane lists
> records, so "which of my keys can sign where, and would it ask first?" means
> reading every record and matching fingerprints by hand. A key-centred view
> answers it in one place.
> **Note:** Ruled 2026-10-12 (the UX PRD, docs/prds/release-readiness/ux.md,
> W-B, D11): the records half only — a "Signing keys" section pivoting the
> tag-99 records; keys no record covers are not listed and the pane says so.
> No new read; that half stays open here.
> **Trigger:** T4's UX PRD (written in T4's first session) decides its shape and
> whether it needs the new read below.
> **Related:** [`0096`](0096-grant-legibility.md) (why an authority was absent;
> this is the standing half of the same question);
> [`0209`](0209-a-mixed-kind-grant-card-reads-as-if-signing-had-destinations.md)
> (how a mixed-kind card reads); [`0168`](0168-a-prompt-sandbox-spends-the-seats-shared-allowances.md)
> (allowances are seat-wide); [`0065`](0065-fleet-pane-display-names.md) (app-local
> naming, the same doctrine).

## Where it came from

The gortyn/6.5 session design's ruling R-E (2026-10-05). The flagship's demo
originally showed a refusal against a real server, and the review made that step
server-less (FB-Q15: a release-file signature refused `no_matching_grant` with
no sheet). R-E parked "show what is authorized where" as a later idea, and the
operator chose at the close (2026-10-07) to fold it into the desktop UX pass.

## The shape, roughly

One row per signing key the seat's records name:
- the key's name and its fingerprint, rendered in fixed-width chunks (the
  phone's form, gortyn/phase-6's P6-12);
- every record covering it: standing ones, and allowances with the uses left and
  the window, the way the phone renders them (REISSUED/REPLENISHED history aside);
- what each covers: `userauth` destinations, or the SSHSIG namespaces (no
  destination; 0209's distinction);
- whether an ask at this seat would raise a Touch ID sheet: posture `on`, a
  `human_in_loop` record, and the factor enrolled and ready.

## The boundary

- **A read, never authority.** The records half pivots data the Grants pane
  already decodes with the enforcement codecs (tag 99), so it adds no capability
  and nothing persisted (the Fleet and Grants panes' rule,
  `.claude/rules/app-distribution.md`). Whether the app can already read the
  posture and the factor's state for the "would it ask" column is for the UX PRD
  to check.
- **Keys no record covers need more.** No IPC read lists the keys the brokered
  agent holds. Showing those keys ("this key can sign nothing here") needs a new
  read, which is an append-only IPC addition. The UX PRD decides whether that
  half earns it.
- **Not the destination's `authorized_keys`.** proxd never talks to GitHub or a
  remote sshd about their keys, so the view states what the SEAT's records allow,
  never what a server will accept.
