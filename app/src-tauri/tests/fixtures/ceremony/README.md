# Composer-parity fixtures (byzantion/6.4)

These files are the REFERENCE composer's exact output bytes —
`spikes/iroh-mesh/src/ceremony.rs::ceremony_request_v3`, the composer the
phone provably accepts (m55) — for the pinned input table in
`src/ceremony.rs`'s tests. The app composer asserts BYTE-identical output
against them (the parity choice the PRD left to the executor, recorded in
the tests). Never hand-edit; regenerate from the reference:

    cd spikes/iroh-mesh && cargo run --example gen_ceremony_fixtures

The generator (`spikes/iroh-mesh/examples/gen_ceremony_fixtures.rs`) pins
its inputs in lockstep with the app tests' `fixture_status`: five
fleet-shaped members (name == device_uuid — the m55 baseline discipline),
synthetic hex keys, the spike test's fixed ceremony id. Real composes mint
a fresh UUIDv4 per request.
