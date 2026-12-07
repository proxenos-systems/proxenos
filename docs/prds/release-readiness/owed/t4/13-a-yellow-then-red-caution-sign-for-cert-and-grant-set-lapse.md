# owed/release-readiness/t4/13 — a yellow, then red, caution sign for cert and grant-set lapse

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it; a
> UX ask: the lapse deadlines themselves are the cert re-mint's, in the operator's notes, not the tree)
> **Filed:** 2026-11-26 — the tooling lane, recording the operator's ask of 2026-10-22, routed then
> to the UX sessions; number assigned by proxenos-cf

This item records an ask. It implies no build and no schedule.

## The ask (the operator, 2026-10-22, paraphrased)

The grant-aging and cert-lapse signal belongs in the phone and desktop UX as a caution sign,
yellow and then red, with a hover-over on the desktop and a tap on the phone, not only as a daemon
log line.

## Why the log line is not enough

- `aging_check` (`crates/proxenos-kernel/src/grant_plane.rs:482`) enters its advisory band when the
  set's age reaches half its effective staleness ceiling, or when the seat's cert has half that
  ceiling or less left. The default ceiling is 90 days
  (`DEFAULT_MAX_SET_STALENESS_SECS`, `crates/proxenos-grants/src/lib.rs:190`), so the band starts
  45 days out.
- The phone mints 30-day certs (`defaultValiditySeconds`,
  `ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:17`). So every seat enters the band, and logs
  that the installed grant set is over halfway to its staleness ceiling, right after every ceremony
  (seen on odin on 2026-10-22).
- The band's report is latched once per set, so it is spent at that moment and nothing new fires
  when the cert really nears its lapse. Under enforcement `on`, a lapse is a silent git outage in
  sandboxes (`docs/future/0130`).

## What is asked

- A caution sign driven by the live deadlines (the cert's `not_after`; the set's age against its
  effective ceiling), not by the latched `grant.set_aging` row.
- Yellow inside a warning window, red inside a short one. The numbers need a measurement or a
  ruling; the ask named the re-mint convention then in use, owed 7 days before the lapse, as an
  input.
- Hover or tap text that names WHICH deadline and its date.
- Where: on the desktop, the Status, Fleet and Grants surfaces (track T4); on the phone, the
  membership line's `not_after` (`docs/future/0131`) and the grant list (track T3).

The advisory band itself (ADR 0029, the gortyn/1.1 Rider 2 amendment) is ratified normative text;
changing it is a separate plan and is not in this ask unless the operator rules it in.

## What closes it

The sign ships on both surfaces, driven by the live deadlines, with its windows set by a measurement
or a ruling; or the operator retires the ask.
