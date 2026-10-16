# proxenos-agora

The Proxenos **base coordinator** (byzantion/2.1, [ADR 0010]): the embedded
mesh relay, membership distribution over the frozen `SignedSnapshot` format,
and the advisory NodeAddr directory — ONE component, roles config-toggled. A
pure relay and a relay-less LAN coordinator are both just configs.

**Coordinator-only mode is the formalized LAN-only membership-distribution
answer** (byzantion/5.4, `future/0043` §6): a `[coordinator]` section with no
`[relay]` runs membership distribution with zero relay infrastructure. Since
byzantion/5.4 ([ADR 0020]) the coordinator SERVING half is the shared
`proxenos_mesh::coord_server` implementation — proxd embeds the same code
behind `[mesh].serve_coordinator`, so any seat can serve coordination; this
standalone persona remains sufficient for every deployment shape, and the
RELAY half stays here permanently (the public box runs a component with no
credentials, no sandboxes, no capability engine).

**Distribution + naming, never enforcement, never a signer.** Agora holds no
root key and no device keys (only its own transport key). It verifies ingest
against its pinned anchor as *hygiene* — every consumer re-verifies every
snapshot against its own pinned root under its own explicitly-chosen policy
(H9). The relay half's admission gate and the coordinator half's served
snapshot share ONE verified `Arc<RwLock<AuthorizedSet>>`, in lockstep by
construction.

**Zero-Data-Retention.** Received membership/directory state is RAM-only —
the crate has no persistence API. Boot state is a read-only,
deployment-authored snapshot file (re-read on SIGHUP; the service never
writes it). Restart ⇒ deny-all until re-fed by the deploy channel. The
operational event stream (JSONL) is deployment-configurable; a strict-ZDR
deployment ships it off-box or disables it. Disabling it is only half the
mitigation, because every event is also traced. The journal subscriber
(`src/logging.rs`, `future/0188`) holds three lines no `RUST_LOG` can move:
below `error`, only agora's own targets reach it (an allow-list; iroh and its
network stack write peer addresses into their own warnings); no line prints a
span's fields (iroh's `conn` span carries the client's IP and port); and a
line prints only the fields named in `JOURNAL_FIELDS`, an allow-list of
identity-free names (counts, outcomes, agora's own configuration and its own
`coordinator_id`). A device or slot id (`peer`, `endpoint_id`, `slot`, …) is
never listed, so it is never printed, and neither is a field a future line
adds until someone lists it. Access events also trace at `debug`. Changing
any of this is a rebuild: there is no runtime override, by design (the
identifying build for the operator's own relays is release-readiness T8.6's).

Everything is behind the `mesh` feature — ON by default since 2026-08-07 (the
ADR 0015 addendum; this crate carries its own `default = ["mesh"]` because
nothing depends on it, so the daemon's default can't reach it via feature
unification). The default `--workspace` gate builds and tests it; plain
per-crate invocations work too:

```
cargo nextest run -p proxenos-agora
cargo clippy -p proxenos-agora --all-targets -- -D warnings
cargo run -p proxenos-agora -- --config agora.toml
```

Minimal relay-role config (`verifier_policy` absent = `Production`):

```toml
root_pub = "/etc/proxenos-agora/root-pub.sec1"
boot_snapshot = "/etc/proxenos-agora/snapshot.bin"
events_jsonl = "/var/lib/proxenos-agora/events.jsonl"

[relay]
http_bind = "0.0.0.0:3340"

[relay.tls]
https_bind = "0.0.0.0:443"
domain = "relay.example.org"
contact = "ops@example.org"
prod_acme = true
cache_dir = "/var/lib/proxenos-agora/acme"
```

Spec: `docs/prds/byzantion/phase-2-fleet-coordination.md` (the 2.1 milestone
section is the executable spec); normative rules in
`docs/architecture/invariants.md` → "Mesh coordinator & device identity".

[ADR 0010]: ../../docs/decisions/0010-coordinator-open-closed.md
[ADR 0020]: ../../docs/decisions/0020-embedded-coordinator-serving-in-proxd.md
