# Composer-parity fixtures (byzantion/6.4; v4 as of gortyn/1.1)

These files are the REFERENCE composer's exact output bytes —
`spikes/iroh-mesh/src/ceremony.rs::ceremony_request_v4` (ADR 0030
decision 5), the composer whose output the phone increment accepts — for
the pinned input table in `src/ceremony.rs`'s tests. The app composer
asserts BYTE-identical output against them (the parity choice the PRD left
to the executor, recorded in the tests). Never hand-edit; regenerate from
the reference:

    cd spikes/iroh-mesh && cargo run --example gen_ceremony_fixtures

The generator (`spikes/iroh-mesh/examples/gen_ceremony_fixtures.rs`) pins
its inputs in lockstep with the app tests' `fixture_status`: five
fleet-shaped members under FIXED canonical device UUIDs (synthetic
patterned literals whose tails spell the old mnemonic names in ASCII hex —
committed test constants; real allocation is the phone's CSPRNG, ADR 0030
decisions 2–3), synthetic hex keys, `installed_epoch` 11, the spike test's
fixed ceremony id. Real composes mint a fresh UUIDv4 per request and carry
the live tag-98 epoch.

The four ceiling cases (`fsn1-only` / `fsn1-plus-hel1` / `lan-only` /
`region-retag`) pin the app's ceiling-only emission: all five members as
`existing[]`, `new` present-and-empty. `transition.json` pins the OTHER
half of the schema — the one-time flag-day shape `mesh_root
compose-request --transition` emits for the fresh ceremony (all members as
`new`, keys verbatim, proposed petnames = the retiring names); the app
never composes it live and pins it struct-side instead.
