# future/0100 — ceremony-time grant auto-extension

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Operator idea (2026-08-23, gortyn/phase-2
> planning): signing ceremonies should offer to extend expiring grants — a
> default-checked "extend expiring grants" convenience in the COMPOSER, so
> routine renewal rides whatever ceremony is already happening instead of
> costing its own phone session. The approval surface is preserved by
> construction: under `mint_compare`'s narrow-only rule a pure expiry
> extension is a widening in time, so it takes the omit-plus-new-id path
> the rule already prescribes — the phone's diff renders a removed row and
> an added row with the new window, the LONG-LIVED highlighting still
> fires past half the class ceiling, and a default-checked composer box
> therefore widens nothing silently; the phone's diff stays the gate.
> Composer-side only; no wire or format change. Pairs with the
> threat-model review's "narrow grants must be cheap to express"
> ratification: renewal friction is the same human-time pressure toward
> few/broad/long-lived grants that set-valued bindings and one-ceremony-
> many-changes already counter.
> **Trigger:** the first ceremony whose motivation is purely renewal (a
> grant expiring with nothing else to change), or operator irritation at
> re-typing standing grants during a refresh ceremony.
