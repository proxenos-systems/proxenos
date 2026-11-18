# owed/release-readiness/t13/01 — carry the frozen `IdentityAgent` door in the `dial` hook line

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** after 1.0: On a seat whose `HOME` is not the passwd home, or whose own earlier
> `IdentityAgent` wins, a moved door goes unwarned or the warning describes another include; no
> dial behaves differently, and the item folds the fix into the next `dial`-hook template change
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — release-readiness ssh-door-identityagent builder (future/0129, Q1 (c), arbiter ruling of 2026-10-18, accepted by the operator the same day)

## The gap

future/0129's moved-door warning shipped `dial`-side: `dial` reads
`$HOME/.ssh/config.d/proxenos` (`enable::include_path`), takes the live
`IdentityAgent` value from it and compares that with the door the daemon's
CURRENT socket path derives (`enable::moved_door_warning`). It needed no
template change. The cost is two residuals:

- `dial` reads the `HOME`-derived include, which need not be the one ssh read:
  OpenSSH resolves the default config and a relative `Include` against the
  passwd home, not `HOME` (`docs/future/0139`). Where the two differ, a moved
  door can go unwarned, or the warning can describe another seat's include.
- It cannot see an `IdentityAgent` of the operator's that ssh obtained earlier
  and that wins over the include's.

## Bounds

The warning is best effort by design and never fails a dial. Neither residual
changes what a dial does, only whether the operator is told. The common seat,
where `HOME` is the passwd home and the include's line is the one in effect,
is covered.

## The candidate fix

future/0129's own mechanism: the generated `dial` hook line carries the door
it froze as an internal argument, and `dial` compares THAT value, which is by
construction the one from the include ssh actually ran. It changes the
template for door-variant includes, so it is folded into the next template
change (future/0129's trigger: "Work on the `dial` hook for another reason").
What it needs then:

- a new `IncludeForm` whose hook argument differs from every current form's,
  so the hook-line reader and `stale_include_warning` tell it apart
  (`each_quoting_form_renders_its_own_hook_argument_and_match_line`);
- every existing door include becomes a stale form, so `dial` prints the
  upgrade notice until it is re-`enable`d;
- the door path then rides inside ProxyCommand, which Unix runs through
  `$SHELL -c`. The value already refuses `% $ " \` and a newline, but this is
  new shell surface beside #565's HostName fix and wants that review's lens.
