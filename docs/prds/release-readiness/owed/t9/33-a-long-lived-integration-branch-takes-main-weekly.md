# owed/release-readiness/t9/33 — a long-lived integration branch takes main weekly

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** none: a process rule.
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decision of 2026-11-06 (the written rule only; a reminder workflow declined); number assigned by proxenos-cf
> **Fixed:** 39b2deeae02ec6833f45e5a7c6a2cb9ddd5ea022 (2026-11-09) — `docs/parallel-batch-protocol.md` §"A long-lived integration branch takes main weekly": such a branch takes main at least once a week, and sooner when main merges build, release or lockfile inputs, by merge commit. Deviation: the kickoff's "at most weekly" became "at least once a week", to follow the operator's 2026-11-06 decision that a week is the longest delay; the operator approved the wording on 2026-11-09. No pin: a prose process rule has nothing executable to splice, and there is no reminder workflow, by the operator's decision.

## The gap

Nothing written said how often a long-lived integration branch (`release-readiness/beta-2`, PR
#759) takes main.

## Bounds

- The written rule only.
- No reminder workflow: the operator declined one.
