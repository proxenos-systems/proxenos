# proxenos-agora

The Proxenos **base coordinator** (byzantion/2.1, [ADR 0010]): the embedded
mesh relay, membership distribution over the frozen `SignedSnapshot` format,
and the advisory NodeAddr directory — ONE component, roles config-toggled. A
pure relay and a relay-less LAN coordinator are both just configs.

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
deployment ships it off-box or disables it.

Empty under default features — everything is behind the `mesh` feature, so
the default `--workspace` gate grows no iroh/iroh-relay dependency. Built and
tested via the CI mesh lane:

```
cargo nextest run -p proxenos-agora --features mesh
cargo clippy -p proxenos-agora --features mesh --all-targets -- -D warnings
cargo run -p proxenos-agora --features mesh -- --config agora.toml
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
