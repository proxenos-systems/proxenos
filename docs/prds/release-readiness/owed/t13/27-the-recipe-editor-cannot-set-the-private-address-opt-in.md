# owed/release-readiness/t13/27 — the recipe editor cannot set a destination's private-address opt-in

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; the work is T4's, the desktop app): A desktop-app user whose
> recipe needs a LAN destination (a homelab git or SSH host) is refused
> `destination_address_private`, and the refusal's own gloss says the opt-in is not in the app.
> Only the bundled CLI (`proxenos-test-client recipe allow-private`) turns it on, and the app
> cannot show that it is on (rr-owed-gates-1117-1, rr-owed-t13-27-1117-1).
> **Filed:** 2026-10-29 — rr-egress-hardening (future/0158), by the operator's ruling that this PR ships the opt-in without an editor control (CLI only); number claimed from proxenos-cf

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
