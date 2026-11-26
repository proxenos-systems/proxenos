# owed/release-readiness/t8/12 — A relay URL with a path no longer compares equal between mesh-cert and iroh 1.5.0
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-11-24 — the iroh 1.5.0 bump lane, from its iroh-base read (the bump plan's Q-B4, option a)
> **Blocking:** None (the operator's ruling rr-arb100-bump-texts-1, 2026-11-24): not a release gate.

`proxenos-mesh-cert` validates a relay URL's canonical form at mint and at verify
(`crates/proxenos-mesh-cert/src/lib.rs`, `relay_url_canonical`), and its uniqueness key is the
parsed `url::Url`. Its manifest said that this parsed equality matches the seat's, because iroh's
`RelayUrl` wraps `url::Url`. The canonical form allows a path.

From iroh-base 1.5.0, `RelayUrl::from(Url)` adds a trailing `/` to a path that lacks one
(`https://example.com/prefix` becomes `https://example.com/prefix/`, and deserialising goes
through it too; iroh-base 1.5.0 `src/relay_url.rs:12-14`, `:27-34`). So for a relay URL with a
non-empty path and no trailing `/`, mesh-cert's key and the seat's `RelayUrl` differ. Two
entries that differ only by that slash are distinct to mesh-cert and equal to the seat. A URL
with an empty or `/` path is unaffected. No relay URL the repository names has a path beyond `/`
(for example `https://fsn1.relay.proxenos.systems`, `crates/proxenos-mesh/src/relays.rs:148`):
`grep -rIhoE 'https://[a-z0-9.-]*relay[a-z0-9.-]*\.proxenos\.systems/[A-Za-z0-9_%-]' crates docs
tools` prints nothing (2026-11-24). The manifest comment is corrected in the same PR that files
this item. It is owed for cost: either fix below changes mesh-cert's relay-URL canonical form
(ADR 0019), a format decision outside a dependency move, and no URL the repository names is
affected.

Candidate fixes: normalise a path's trailing `/` in `relay_url_canonical` the way `RelayUrl` does,
so the two keys agree again; or forbid a path in the canonical form at mint, which is a format
change (the plan's option b).
