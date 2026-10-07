# future/0211 — An opaque endpoint host is not its own canonical form

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. `canonical_endpoint_host`
> (`crates/proxenos-grants/src/binding.rs`) promises that its output is a fixpoint: "the
> suggestion is always a fixpoint of this function, so one correction ends the loop". It is not
> when the input carries a non-special scheme and a non-ASCII host. `"a://¡"` derives `"%c2%a1"`
> (the URL parser keeps a non-special scheme's host opaque and percent-encodes it), and
> `"%c2%a1"`, parsed under the synthetic `http://`, derives `"xn--7a"` (IDNA). So a composer's
> refuse-with-suggestion loop does not settle on such a host, and the seat's derivation from an
> endpoint URL of that shape (`grants/egress.rs`, the same function) yields a form no composer
> would keep. Found by the property `any_derived_host_is_a_shaped_fixpoint` on the gortyn/6.5
> close's CI (2026-10-07, run 37606287098, the macOS job 112742526647, seed
> `cc c4ef214b1a08327b46b44c13bc2083d881d2365b2ce96a87833c7178cb7aefa9`, minimal input
> `a://¡`); reproduced locally from the seed. Present since gortyn/1.1 (`81cf85b1`,
> 2026-08-18); earlier runs drew no such input. Every endpoint URL seen so far uses `http` or
> `https`, which the parser normalizes fully.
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
