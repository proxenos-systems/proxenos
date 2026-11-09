# future/0079 — the citation lint cannot see filename citations, and nothing guards normative prose

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Nothing. `tracker.mjs cite` does what it claims; this records two
> classes of doc drift it structurally cannot catch, so neither is mistaken for
> covered ground.
> **First flagged:** repo-correctness hardening (2026-08-19), during the
> integration consistency pass — both symptoms surfaced in the same batch.
> **Owner:** founder

## One root cause, two symptoms

`tracker.mjs cite` checks doc citations against the tree over `CLAUDE.md`,
`.claude/rules/**`, `docs/architecture/**` and `docs/decisions/**`, bar the
rulings ledger (`docs/decisions/rulings.md`, whose entries are immutable;
rr-rulings-ledger-30). It never *requires* a citation to
exist — it validates the ones it can recognise. Recognition is the limit:

```js
const IDENT_RE = /^[a-z][a-z0-9]*(?:_[a-z0-9]+)+$/;   // tracker.mjs:782
…
if (!IDENT_RE.test(span)) continue;  // types, paths, commands, consts, single words
```

**Symptom 1 — filename citations are invisible.** The pattern accepts only
snake_case identifiers, so any code span containing `.`, `-` or `/` is skipped by
construction. A doc that cites `` `p9-symlink-policy.patch` `` after the file has
been renamed to `p9-server-hardening.patch`, or points at a moved test file, is
never flagged. This batch renamed exactly such a patch and had to chase six prose
references by hand.

**Symptom 2 — a normative prose CLAIM has no guard at all.** The lint checks that
a cited *name* resolves and that a cited `` `CONST = N` `` matches the code. It
cannot check that a sentence describing a mechanism is true of that mechanism.
The first instance this batch found was an `invariants.md` sentence asserting
that the grant plane "inherits" the mesh install gate's emission bound, when the
two gates are in different crates and share no code at all (`future/0077`).
Nothing mechanical could have caught it: every identifier in the sentence
resolves. That sentence has since been corrected — the SYMPTOM has not, and the
review round over this batch found four more of exactly the same shape, all in
`invariants.md`, all with every identifier resolving and the doc lint green:

- one bullet contradicting ITSELF two paragraphs apart (headers "forward
  verbatim, both directions" vs. every response header but `Content-Type`
  stripped);
- "the winner owns stop + host-state teardown", false for the native-Linux
  pidfd-exit arm, which deletes neither the container state nor the cgroup;
- an `Arc::ptr_eq` recheck presented as the guard against a replaced sandbox,
  when a fresh v4 `SandboxId` makes that substitution impossible;
- "guaranteeing the queued peer can be adopted", when the freed descriptor slot
  is unprotected between the drop and the syscall.

Four sentences, one file, one review pass. That is the rate to size the guard
against.

## Why they are the same item

Both are the citation checker's scope boundary, not two independent bugs: it
verifies *resolvable tokens*, and neither a hyphenated filename nor an English
claim is one. Fixing symptom 1 is mechanical (a second pattern for path-shaped
spans, checked with `git ls-files`, plus an ignore list for illustrative names).

Symptom 2 is not mechanically fixable in general. The realistic mitigation is the
one `ios/tools/assert-bounded-egress.sh` adopted in this same batch: where a claim
is a COUNT or any other value the code already knows, do not write it down —
interpolate it. That script's header used to name the size of its own
`SIGNING_FILES` array in prose; the array grew to nine and the sentence still said
eight, while the script's *output* was correct the whole time because it printed
`${#SIGNING_FILES[@]}`. The fix was to delete the literal rather than correct it,
with the reason recorded in place: "it has drifted in prose three times, so it is
never written out here." Everything left after that treatment is a genuine review
obligation, and should be called one rather than assumed covered.

Splitting these into two entries would hide that the first is worth building and
the second is worth *not* pretending to build.
