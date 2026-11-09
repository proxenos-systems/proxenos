# owed/release-readiness/t13/77 — decide whether the licence tool moves onto an SPDX parser

> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** later-phase
> **Blocking:** **before the repository goes public**: the arbiter's reading of the operator's
> "prior to public release of the repo" (rr-licence-texts-14). This is the repository's public
> flip, not the product's public launch. It owes a decision, not a migration.
> **Filed:** 2026-11-09 — the rr-licence-texts builder, from rr-licence-texts-14 (the operator's ruling on a pre-push review finding); number assigned by proxenos-cf

## The gap

`tools/licences/licences.mjs` reads a package's SPDX licence expression with its own small
reader (`orGroups`, `unsupportedExpression`). It reads three shapes:

- ids joined by OR (or the legacy `/`);
- ids joined by AND;
- AND-joined OR groups in parentheses, e.g. `(MIT OR Apache-2.0) AND Unicode-3.0`.

It refuses, by name, any other shape: an AND inside an OR group (`(MIT AND BSD-3-Clause) OR
ISC`), or AND and OR side by side without parentheses (`MIT AND BSD-3-Clause OR Apache-2.0`,
where AND binds tighter). Reading either as OR groups could pick one id and drop the text its
AND requires. No package in the shipped graphs has a refused shape today (the check passes on
all six artifacts at this item's filing). A new or bumped dependency with one stops the build
until someone settles it by hand.

The Rust side's expressions are parsed by cargo-about itself, through the `spdx` crate. The
wrapper's own reader decides two things on both sides: the npm side's choice within each OR
group, and on both sides, whether an unshipped licence file is "the unchosen half of an OR".

## The decision owed

1. **Keep the in-house reader with its refusal** (as built). It has no dependency. A refused
   shape is settled by an exceptions entry, after a person reads it.
2. **Adopt `spdx-expression-parse` 5.0.0** for the npm side and the wrapper's own reading. Facts
   (the arbiter's measurement, 2026-11-09): MIT, about 12.5 KB, two data-only dependencies, used
   by npm's own validator. It parses any nesting into a tree but selects nothing, so the wrapper
   would still choose within each OR. It would be the tool's first npm dependency: today the CI
   jobs and the producer scripts run it with plain `node` and no install step.
3. **Another parser, or emitting every OR branch's text** (over-attribution, no choice to make).

Whichever option is chosen, the table tests in `tools/licences/licences.test.mjs` that pin the
refused shapes and the OR-group choice carry over as its acceptance rows.
