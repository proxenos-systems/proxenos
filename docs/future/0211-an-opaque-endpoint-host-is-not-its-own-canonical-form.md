# future/0211 — An opaque endpoint host is not its own canonical form

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. `canonical_endpoint_host`
> (`crates/proxenos-grants/src/binding.rs`) promises that its output is a fixpoint: "the
> suggestion is always a fixpoint of this function, so one correction ends the loop". It is not
> for an OPAQUE host — any host under a non-special scheme, which the URL parser keeps
> percent-encoded, with no IDNA, no IPv4 parse and no case folding, while the same text re-fed
> bare goes through all three. `"a://¡"` derives `"%c2%a1"`, which derives `"xn--7a"` (IDNA);
> `"a://0x7F.1"` derives `"0x7f.1"`, which derives `"127.0.0.1"` (IPv4 forms);
> `"a://%41pi.example.com"` derives itself lowercased, which derives `"api.example.com"` (one
> percent-decode); `"a://x%2fy"` derives `"x%2fy"`, which derives nothing (a decoded
> delimiter). So a composer's refuse-with-suggestion loop does not settle on such a host, and
> the seat's derivation from an endpoint URL of that shape (`grants/egress.rs`, the same
> function) yields a form no composer would keep. (Corrected 2026-10-07 by the fix PR's
> investigation; this item first scoped the defect to a non-ASCII host.) Found by the property
> `any_derived_host_is_a_shaped_fixpoint` on the gortyn/6.5 close's CI (2026-10-07, run
> 37606287098, the macOS job 112742526647, seed
> `cc c4ef214b1a08327b46b44c13bc2083d881d2365b2ce96a87833c7178cb7aefa9`, minimal input
> `a://¡`); reproduced locally from the seed. Present since gortyn/1.1 (`81cf85b1`,
> 2026-08-18); earlier runs drew no such input. Every endpoint URL seen so far uses `http` or
> `https`, which the parser normalizes fully, and the seat's registration admits only those.
> **Resolved:** the 0211/0212 fix PR, branch `fix/0211-0212` (2026-10-07) — re-derive,
> verbatim: an opaque host runs back through the bare-host path with no pre-decode, so every
> output is a fixpoint; see Resolution.
> **Trigger:** after the gortyn/6.5 stamp (#520 merged): its own PR off `main`, by the
> operator's ruling of 2026-10-07 (a fix inside #520 would move code the flagship ran).
> **Related:** [`0112`](0112-noncanonical-admitted-host-names.md) (another host form admitted
> without normalization).

## The fix, roughly

- When the parsed URL's scheme is not special, re-derive its host through the synthetic
  `http://` form (percent-decoded first), so both arms end in the same normalization. Or refuse
  an opaque host outright; either makes every output a fixpoint.
- Commit the seed above to `crates/proxenos-grants/tests/proptest-regressions/endpoint_host_proptest.txt`
  and add the `a://¡` row to `endpoint_host_table`, proved red before the fix.

*Corrected 2026-10-07 (the fix PR's investigation).* The first bullet said to percent-decode the
host before re-deriving it. That is wrong. The special host parser already percent-decodes
once, inside the host context, so a pre-decode decodes twice (`a://%2565vil.example` would
derive `evil.example`). Splicing decoded text back into a URL also re-splits the authority:
`a://evil%40good` would derive `good`, because the decoded `@` becomes userinfo. The pre-decode
is dropped. Refusing would also have reached a fixpoint, but it would have narrowed what the
function accepts: `omlx://API.Example.com` would have lost its suggestion. The one table row
became six: one per shape above, plus two that pin the no-pre-decode choice.

## Resolution

**Ruling** (operator, 2026-10-07): re-derive rather than refuse, which keeps today's accepted
inputs; the operator also ruled against the pre-decode, per the correction above.

**What shipped** (the PR's 0211 commit):
- `canonical_endpoint_host` returns `canonical_endpoint_host(host)` when `!url.is_special()`,
  right after the parse. That is one level of recursion through the authority arm, because an
  opaque or bracketed-IPv6 host never contains `://`.
- The CI seed is committed to `tests/proptest-regressions/endpoint_host_proptest.txt`.
- `endpoint_host_table` gains six rows: `a://¡`, `a://0x7F.1`, `a://%41pi.example.com`,
  `a://x%2fy`, `a://evil%40good` and `a://%2565vil.example`.
- `every_derived_host_is_a_fixpoint` now checks what the function actually derives, not the
  expected column.

**Red before the fix**, via panoptest `discriminate`, all MET:
- the table: run `20261008-015220Z-9698-000000` (`a://¡` gave `%c2%a1`, expected `xn--7a`);
- the table fixpoint: run `20261008-015221Z-9954-000000`;
- the property on the committed seed: run `20261008-015222Z-10020-000000`;
- a temporary probe printed each new row's pre-fix chain, and all six were non-fixpoints.

**Green after:**
- `cargo nextest run -p proxenos-grants`: 153 passed.
- The seat's `egress_endpoint_host_is_lowercase_portless_and_unbracketed` passes. The seat is
  unchanged, because registration admits only http/https.
- A splice removing the explicit `to_ascii_lowercase` survives (153 passed), so that step is
  now documented-redundant, as in the daemon twin.
- panoptest `integrity-diff` over the fix's diff: MET (gate run
  `20261008-015504Z-21411-000000`). The workspace passed 2924 tests, and all 4 mutants in the
  diff were caught (run `20261008-015618Z-21411-000003`), including deleting the `!` in
  `!url.is_special()`.

**Prose sweep:**
- `binding.rs`'s fn doc: the "load-bearing lowercase arm" paragraph is recast, and the parity
  paragraph is now true for opaque hosts too.
- `endpoint_host_table.rs`: the module doc and the rule-2 comment are updated.
- The phase-1 PRD's M1 as-built line, which records the lowercase splice failing at `81cf85b`,
  stays as history.

**Related, same PR:** the composer (`spikes/iroh-mesh`) and the seat now canonicalize on one
IDNA backend. Before, the composer's lock resolved ICU4X with Unicode 17 data while the seat ran
a UTS 46 16.0 table. That was found while scoping this fix, and its rule is in
`docs/architecture/invariants.md` §"Build, image & versioning".
