# owed/release-readiness/t13/27 — the recipe editor cannot set a destination's private-address opt-in

> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; the work is T4's, the desktop app): A desktop-app user whose
> recipe needs a LAN destination (a homelab git or SSH host) is refused
> `destination_address_private`, and the refusal's own gloss says the opt-in is not in the app.
> Only the bundled CLI (`proxenos-test-client recipe allow-private`) turns it on, and the app
> cannot show that it is on (rr-owed-gates-1117-1, rr-owed-t13-27-1117-1).
> **Filed:** 2026-10-29 — rr-egress-hardening (future/0158), by the operator's ruling that this PR ships the opt-in without an editor control (CLI only); number claimed from proxenos-cf
> **Fixed:** PR #1024 (2026-12-22) — shipped: each destination row of the app's recipe editor has
> a Private address box, off by default, with help that says what a private address is and that
> loopback and link-local stay refused, and a warning icon with hover text while it is on
> (ea974c26, 8755d6f3); the app's core says on which rows it means something
> (`private_opt_in_applies_to`, `app/src-tauri/src/recipes.rs`), and `app/src/lib/privateOptIn.ts`
> holds when a row is offered it and that off removes the field; the refusal's line names the
> recipe editor (33afd7c4); the host groups read a row with the setting as the same row, as they
> did before (test in PR #1014); deviation: a `.mesh` row that already carries the setting shows
> the box, so that it can be turned off, and a row can still get there when its host is changed to
> a `.mesh` name; the pane itself has no component test; removing a full host group drops the
> setting of a row of that group (t13/192); pins, one cited batch at 51cacc10 on macOS with its
> predictions frozen first, each run read MET: the core offers it on a `.mesh` row
> (`d2431a399065187f`), `the_private_opt_in_applies_to_every_row_but_a_mesh_one`, 1 run, 1 failed:
> `20261223-033758Z-7252-000000`; the core reads the whole row, not its host (`4473b1f96e7a842c`),
> the same test, 1 run, 1 failed: `20261223-033811Z-14659-000000`; the refusal's old line
> (`273da09367a1742b`), `the_network_glosses_are_the_operators_ruled_words`, 1 run, 1 failed:
> `20261223-033816Z-16666-000000`; in `app/tests/privateOptIn.test.ts`, no box on a row that has
> the setting (`010d909655744f55`), 5 run, 2 failed: `20261223-033820Z-17254-000000`; a box before
> the core has answered (`352f5f40bea748c9`), 5 run, 1 failed: `20261223-033820Z-17436-000000`;
> off writes `false` (`f550845a401a0cab`), 1 run, 1 failed: `20261223-033821Z-17614-000000`;
> controls VIOLATED, every test passed: `20261223-033825Z-19183-000000`,
> `20261223-033833Z-22185-000000`, `20261223-033835Z-22925-000000`; the host-group test,
> `a_group_row_with_the_private_opt_in_reads_as_the_same_row`, in #1014's cited batch at bd5fec7d
> on macOS, each MET with 1 run, 1 failed: a removal that skips such a row (`46847b1a11f63dc4`):
> `20261222-195031Z-58031-000000`; a count that skips it (`4f40487c2fa87bfa`):
> `20261222-195036Z-58268-000000`; its control VIOLATED, 1 passed: `20261222-195225Z-67045-000000`

## The gap

future/0158 gave every egress destination an opt-in to a PRIVATE resolved
address, `AllowedDestination.allow_private_addresses` (RFC 1918, CGNAT,
IPv6 unique-local; absent = deny). Without it the egress proxy refuses a
LAN answer as `destination_address_private`. The app's recipes editor
(`app/src/lib/panes/RecipesPane.svelte`) has no control for it. Its
destination view (`AllowedDestinationView`, `app/src-tauri/src/types.rs`)
carries the bit through unchanged, so an app save never drops it
(`recipe_editor_preserves_a_private_address_opt_in_it_does_not_touch`). But
an operator who builds a homelab recipe in the app cannot turn it on, and
cannot see it is on.

## What reaches it today

- `proxenos-test-client recipe register --ssh-private HOST[:PORT]` for a new
  `Ssh` row;
- `proxenos-test-client recipe allow-private <recipe_id> <HOST> [--off]` for a
  stored row, in place (`UpdateRecipe`, same id);
- the JSON views (`recipe get`, `recipe policy`) print the bit.

## What closing it needs

A per-row control in the allow-list editor, shown only on rows where it means
something (not a `.mesh` seat), with plain-language copy: what a private
address is, and that loopback and link-local stay refused whatever the box
says. Also a read-only indicator on rows that carry the bit. The frontend
types already have the optional field; the egress-group presence read
(`egress_group_presence`) must keep treating a row with the bit set as the
same row.

## 2026-11-04: the gloss changes with it

Release-readiness refusal legibility (`future/0214`, #812) gives `destination_address_private` a fixed
gloss in the sandbox's egress refusal notice. The operator ruled its words, and they say the opt-in is "(not
yet in the app)" (`NETWORK_DENIAL_GLOSSES`, `crates/proxenos-audit/src/lib.rs`). The change that lands the
editor control also rewrites that gloss: it drops "(not yet in the app)" and names the recipe editor. It also
updates the verbatim pin `the_network_glosses_are_the_operators_ruled_words` to the new words, which are the
operator's to rule.

## 2026-11-17: the control is opt-in and warns

The operator ruled (rr-owed-t13-27-1117-1) that this item keeps its Gate RELEASE and that the fix is an opt-in
control in the app's recipe editor. When the control is set, the editor shows a warning, an icon with hover
text, that setting it can let a sandbox reach the local network. The copy above (what a private address is,
and that loopback and link-local stay refused) stays; the warning is the editor's own, shown only while the
opt-in is on.
