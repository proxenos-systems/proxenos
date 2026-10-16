// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The byzantion/10.5a LOCAL TWIN — a REAL entitlement-gated relay, real seat
//! binds, real vouchers on the wire.
//!
//! This is the milestone's stated exit criterion ("a fixture-vouchered seat
//! relays through a gated local agora"), and it is the first test in the
//! workspace to spawn an `iroh-relay` server. Everything above it —
//! `access.rs`'s admission matrix, `supervisor.rs`'s `classify_deny`, the
//! tag-98 fold, the Fleet pane's classifier — was proven against INJECTED
//! strings. Injection cannot catch a break in the carriage between the relay's
//! `Access::Deny { reason }` and the seat's `home_relay_status()`, and that
//! carriage is exactly what the billing UX rests on.
//!
//! ## What this twin can and cannot reach
//!
//! It proves LINK 1 of a three-link chain, live:
//!
//! 1. **wire → seat** — *here*: the relay's typed reason survives the
//!    handshake, iroh's error wrapping, and `home_relay_status()`.
//! 2. **seat → tag-98** — `proxenos-mesh/src/supervisor.rs`, test
//!    `relay_health_reaches_the_wire_and_an_old_writer_decodes_as_unknown`.
//! 3. **tag-98 → pane** — `app/src-tauri/src/fleet.rs`, test
//!    `the_deny_class_matrix_separates_billing_from_everything_else`.
//!
//! Link 2 is live as of the bootstrap relay list
//! (`bootstrap_gate_reaches_the_wire_live` reads the typed gate out of the
//! real `QueryMeshStatusResponse`). It was live-unreachable at first build:
//! `mesh_status()` renders `relays.effective` only from the INSTALLED
//! ceiling, a ceiling entry must be `https`
//! (`mesh_cert::relay_url_canonical` refuses any other scheme at mint AND at
//! verify), and a hermetic relay cannot obtain a verifiable certificate — so
//! the twin necessarily lives in the bootstrap window (epoch 0), where
//! `effective` rendered nothing. The as-built fix is the SEPARATE
//! `MeshRelaysProto.bootstrap` list (never a fold into `effective`, whose
//! rows stay signed-derived by construction) — product-motivated, not test
//! convenience: an epoch-0 seat denied by a managed relay is the ACTIVATION
//! moment, and the subscribe banner must be able to reach that operator.
//! Link 3 stays deterministic unit-level (the pane classifier is
//! desktop-gated in a crate the mesh lane never builds). **"The twin passed"
//! still does not mean "the pane was proven live"** — that final claim
//! belongs to the recorded operator observation, not to this file.
//!
//! `no_voucher_deny_reaches_the_seat_classifier` closes as much of the gap as
//! code can: it runs the REAL `classify_deny` over the REAL wrapped string via
//! the only public seam that exposes the verdict — H7's forced-refresh nudge,
//! which fires iff the class came back `Entitlement`.
//!
//! ## Why the gate is built by hand rather than via `run_hosted`
//!
//! `run_hosted` bails without a `[coordinator]` section, never returns the
//! `Server` (so an ephemeral `:0` port is unreachable — a fixed port would be
//! both flaky and non-hermetic), runs until ctrl-c, and only ever sweeps at
//! `boot::now_unix()`. That last one is decisive: `expired_voucher_swept` and
//! `voucher_refresh_ratchet` are deterministic precisely because they hand
//! `sweep` a SYNTHETIC `now`, which the run loop structurally cannot do. The
//! TOML→`run_hosted` wiring is covered by the config tests and the
//! `[relay.entitlement]`-requires-`[coordinator]` startup bail; this file
//! deliberately tests one layer below it.
//!
//! ## Determinism
//!
//! Every arm that could depend on wall-clock does not. Expiry is proven by
//! synthetic-`now` sweeps, and the "typed reconnect denial" half of the expiry
//! design is covered by `typed_reason_prefix_stable`'s pre-expired seat rather
//! than by sleeping out a short-lived voucher. The only timing dependency left
//! is "does the relay connect / deny at all", absorbed by polling to a positive
//! predicate under [`PATIENCE`].

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use iroh_relay::server::Server;
use proxenos_agora::access::MeshAccessControl;
use proxenos_agora::config::RelaySection;
use proxenos_agora::events::EventLog;
use proxenos_agora::slots::{SlotRegistry, SweptConn};
use proxenos_agora::store::InstallOutcome;
use proxenos_ipc::IrohTransport;
use proxenos_mesh::endpoint::{RelayAuth, bind_endpoint};
use proxenos_mesh_cert::{
    AuthorizedSet, MeshRoot, RelayVoucherPayload, VOUCHER_TIER_PAID, VerifierPolicy,
    VoucherIssuerKey, encode_token, mint_voucher,
};

use crate::{PATIENCE, snapshot_bytes};

/// The warming window. Irrelevant to every arm here — a boot-seeded slot is
/// pre-filled and never warms — which is exactly why boot-seeding is used: it
/// makes every admission take the deterministic membership arm, with no
/// `WARMING_MAX_CONCURRENT` interference.
const WARMING_SECS: u64 = 120;

/// Zero sweep slack: the twin's acceleration knob. Production ships 24 h.
const SWEEP_SLACK_SECS: u64 = 0;

/// The suffix list a twin seat is configured with. `host_under_suffix` matches
/// this via its equality arm, so the voucher attaches to the loopback relay
/// exactly as it would to `fsn1.relay.proxenos.systems` in production.
fn managed_suffixes() -> Vec<String> {
    vec!["127.0.0.1".to_string()]
}

/// The fixture issuer — the same seed the hermetic `access.rs` matrix uses.
fn issuer() -> VoucherIssuerKey {
    VoucherIssuerKey::from_seed(&[7u8; 32]).expect("valid P-256 scalar")
}

/// Mint + encode a `tier=paid` token for `root` valid over `[issued, expires)`.
/// Explicit bounds (rather than `access.rs`'s `valid_secs` helper) because the
/// expiry arms need windows that straddle `now` in both directions.
fn token_between(iss: &VoucherIssuerKey, root: &MeshRoot, issued: u64, expires: u64) -> String {
    let voucher = mint_voucher(
        iss,
        RelayVoucherPayload {
            format_version: 0, // stamped by mint
            root_pub_sec1: root.root_public_sec1(),
            tier: VOUCHER_TIER_PAID,
            issued_at_unix: issued,
            expires_at_unix: expires,
            issuer_key_id: vec![], // stamped by mint
        },
    )
    .expect("mint");
    encode_token(&voucher)
}

/// A live entitlement-gated relay over loopback plain HTTP, with one
/// boot-seeded slot for `root`.
struct GatedTwin {
    /// Held for its lifetime: `Server`'s supervisor handle is abort-on-drop.
    server: Server,
    registry: Arc<SlotRegistry>,
    root: MeshRoot,
    issuer: VoucherIssuerKey,
    /// `http://127.0.0.1:<ephemeral>` — what a seat binds against.
    url: String,
    events_path: PathBuf,
    now: u64,
}

impl GatedTwin {
    /// Boot a gated relay whose single slot is pre-filled with `members`.
    async fn start(dir: &Path, members: &[([u8; 32], &str)]) -> Self {
        let root = MeshRoot::generate();
        let issuer = issuer();
        let now = proxenos_agora::boot::now_unix();

        let events_path = dir.join("relay-events.jsonl");
        let events = Arc::new(EventLog::new(Some(events_path.clone())));
        let registry = Arc::new(SlotRegistry::new(
            // A `MeshRoot::generate()` root is software-provenance; under
            // Production the boot snapshot would verify to ZERO members and
            // every arm would silently test the wrong thing.
            VerifierPolicy::AllowDevSoftware,
            WARMING_SECS,
            SWEEP_SLACK_SECS,
            events.clone(),
        ));

        let boot = snapshot_bytes(&root, 1, members, &[]);
        assert!(
            matches!(
                registry.seed_boot_slot(&root.root_public_sec1(), &boot, now),
                InstallOutcome::Installed { .. }
            ),
            "the boot snapshot must install — otherwise the slot is empty and \
             admission would take the warming arm"
        );

        let gate = MeshAccessControl::with_entitlement(
            events,
            registry.clone(),
            vec![issuer.public_sec1()],
            WARMING_SECS,
            // The relay's own colocated coordinator (H2). No seat here uses
            // this id, so self-admission never masks a real decision.
            *iroh::SecretKey::from_bytes(&[0xC0; 32]).public().as_bytes(),
        );

        let section = RelaySection {
            http_bind: "127.0.0.1:0".parse().expect("loopback bind"),
            // Plain HTTP: the LAN de-risk posture. ACME cannot serve a
            // hermetic test, and iroh would refuse a self-signed cert anyway.
            tls: None,
            // `relay::spawn` never reads this — the gate is a separate
            // argument, already carrying the entitlement config above.
            entitlement: None,
        };
        let server = proxenos_agora::relay::spawn(&section, Arc::new(gate))
            .await
            .expect("relay spawns");

        // `Server::http_url()` is `#[cfg(feature = "test-utils")]`, and
        // enabling that feature would unify it into the shipped build. The
        // ungated `http_addr()` carries the same information.
        let addr = server.http_addr().expect("plain-HTTP listener bound");
        let url = format!("http://{addr}");

        Self {
            server,
            registry,
            root,
            issuer,
            url,
            events_path,
            now,
        }
    }

    /// The slot every arm operates on.
    fn slot(&self) -> Arc<proxenos_agora::slots::MeshSlot> {
        self.registry
            .resolve_by_authority(&self.root.root_public_sec1())
            .expect("the boot-seeded slot exists")
    }

    /// Sweep against the relay's REAL live client set at a synthetic `now`.
    fn sweep_at(&self, now: u64) -> Vec<SweptConn> {
        let service = self
            .server
            .relay_service()
            .expect("relay service was configured");
        self.registry.sweep(service.clients(), now)
    }

    /// Bind a seat against this relay, attaching `token` if given.
    async fn seat(&self, dir: &Path, name: &str, token: Option<&str>) -> IrohTransport {
        let key_path = dir.join(name).join("transport.key");
        std::fs::create_dir_all(key_path.parent().expect("has a parent")).expect("seat dir");
        let key = proxenos_mesh::load_or_create_transport_key(&key_path).expect("seat key");
        let suffixes = managed_suffixes();
        bind_endpoint(
            &key,
            vec![proxenos_mesh::PRESENCE_ALPN.to_vec()],
            std::slice::from_ref(&self.url),
            // The twin never dials a PEER — the relay handshake is gated by
            // `MeshAccessControl`, not by this hook — so deny-all is both
            // correct and maximally hermetic.
            Arc::new(RwLock::new(AuthorizedSet::default())),
            true,  // loopback_only: pins the local socket, relays still used
            false, // lan_discovery: a broadcasting test is a polluting test
            RelayAuth {
                token,
                managed_suffixes: &suffixes,
            },
        )
        .await
        .expect("seat binds")
    }

    /// Every event line the relay has written so far.
    fn events(&self) -> Vec<serde_json::Value> {
        let Ok(raw) = std::fs::read_to_string(&self.events_path) else {
            return Vec::new();
        };
        raw.lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// Whether the relay recorded `event`, optionally with `detail`.
    ///
    /// This log is the INDEPENDENT ORACLE: it is written synchronously inside
    /// the handshake, before any iroh watcher updates, so when a poll times out
    /// it distinguishes "the relay was never reached" from "the relay decided,
    /// and the verdict did not survive the carriage" — which is precisely the
    /// distinction this milestone turned out to hinge on.
    fn recorded(&self, event: &str, detail: Option<&str>) -> bool {
        self.events().iter().any(|e| {
            e["event"] == event
                && detail.is_none_or(|d| e["detail"].as_str().is_some_and(|got| got == d))
        })
    }
}

/// Create a seat key up-front so its id can go into the snapshot the relay is
/// seeded with. Returns the id; the key file is reused by `GatedTwin::seat`.
fn seat_id(dir: &Path, name: &str) -> [u8; 32] {
    let key_path = dir.join(name).join("transport.key");
    std::fs::create_dir_all(key_path.parent().expect("has a parent")).expect("seat dir");
    proxenos_mesh::load_or_create_transport_key(&key_path)
        .expect("seat key")
        .endpoint_id()
}

/// Poll until the seat reports a live relay connection.
async fn await_relay_connected(transport: &IrohTransport) {
    tokio::time::timeout(PATIENCE, async {
        loop {
            if transport
                .home_relay_status()
                .iter()
                .any(|(_, connected, _)| *connected)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the seat should reach the relay");
}

/// Poll until some relay sample carries an error, and return it rendered.
///
/// Deliberately returns the WHOLE string rather than asserting equality: iroh
/// authors the wrapper around the relay's reason and its frame count is free to
/// change across patch releases. Callers assert on a substring, which is also
/// what `classify_deny` does.
async fn await_relay_error(transport: &IrohTransport) -> String {
    tokio::time::timeout(PATIENCE, async {
        loop {
            // A sample can legitimately be `(connected: false, last_error:
            // None)` while RECONNECTING, so never judge a single sample —
            // poll to a positive predicate.
            if let Some((_, _, Some(err))) = transport
                .home_relay_status()
                .into_iter()
                .find(|(_, _, e)| e.is_some())
            {
                return err;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the relay should have refused the seat")
}

/// A member seat presenting a valid `tier=paid` voucher rides the gated relay.
///
/// The `allow` event carrying a slot attribution is what distinguishes the
/// MEMBERSHIP arm from the warming relaxation — without it a green assertion
/// could mean "anyone may connect while the slot is empty".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paid_voucher_admitted() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "paid");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-706169640000")]).await;

    let token = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    let seat = twin.seat(dir.path(), "paid", Some(&token)).await;

    await_relay_connected(&seat).await;
    assert!(
        twin.recorded("allow", None),
        "the relay must have recorded an admission; events: {:?}",
        twin.events()
    );
    assert!(
        twin.slot().live_conn_count() > 0,
        "the admitted connection must be registered against the slot"
    );
}

/// A seat with NO voucher is refused, and the relay's typed `entitlement:`
/// reason survives the wire to reach the seat.
///
/// The seat is a full member of the mesh, so a missing voucher is the ONLY
/// reason it can be refused — this arm cannot pass for the wrong reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_voucher_denied_at_connect() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "unpaid");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-756e70616964")]).await;

    let seat = twin.seat(dir.path(), "unpaid", None).await;
    let rendered = await_relay_error(&seat).await;

    assert!(
        twin.recorded("entitlement_deny", Some("missing voucher")),
        "the relay must have decided the deny; events: {:?}",
        twin.events()
    );
    assert!(
        rendered.contains("entitlement: missing voucher"),
        "the relay's typed reason must survive the wire to the seat, or the \
         Fleet pane can never show the subscribe banner — got {rendered:?}"
    );
}

/// A seat with a VALID paid voucher that is not a mesh member is refused
/// `unauthorized:`, never `entitlement:`.
///
/// Contract resolution 3 in prose: a paying customer whose snapshot is merely
/// stale must not be told to buy a subscription they already hold.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unauthorized_deny_is_not_a_billing_claim() {
    let dir = tempfile::tempdir().unwrap();
    let member = seat_id(dir.path(), "member");
    // The stranger's key exists but its id is deliberately NOT in the snapshot.
    let twin = GatedTwin::start(
        dir.path(),
        &[(member, "00000000-0000-4000-8000-6d656d626572")],
    )
    .await;

    let token = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    let seat = twin.seat(dir.path(), "stranger", Some(&token)).await;
    let rendered = await_relay_error(&seat).await;

    assert!(
        rendered.contains("unauthorized: endpoint not in mesh membership"),
        "a valid voucher + non-membership is the unauthorized arm — got {rendered:?}"
    );
    assert!(
        !rendered.contains("entitlement:"),
        "a non-membership refusal must never read as a billing problem — got {rendered:?}"
    );
}

/// The four frozen deny strings survive the wire verbatim.
///
/// The live twin of `access.rs`'s `entitlement_deny_grammar_is_parsing_stable`,
/// which proves only that the strings LEAVE the gate. The
/// `invalid voucher (malformed)` case is the one that makes `classify_deny`'s
/// balanced-paren scan load-bearing: the reason carries its own parens INSIDE
/// iroh's parenthesised wrapper.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typed_reason_prefix_stable() {
    let dir = tempfile::tempdir().unwrap();
    let member = seat_id(dir.path(), "member");
    let twin = GatedTwin::start(
        dir.path(),
        &[(member, "00000000-0000-4000-8000-6d656d626572")],
    )
    .await;

    // Pre-expired: a window entirely in the past. Well inside
    // VOUCHER_MAX_VALIDITY_SECS, so `Expired` is the only verdict available.
    let expired = token_between(&twin.issuer, &twin.root, twin.now - 3_600, twin.now - 60);
    let valid = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);

    let cases: [(&str, Option<&str>, &str); 4] = [
        ("none", None, "entitlement: missing voucher"),
        (
            "garbage",
            Some("!!!not-a-token!!!"),
            "entitlement: invalid voucher (malformed)",
        ),
        (
            "stale",
            Some(expired.as_str()),
            "entitlement: voucher expired",
        ),
        (
            "stranger",
            Some(valid.as_str()),
            "unauthorized: endpoint not in mesh membership",
        ),
    ];

    for (name, token, expected) in cases {
        let seat = twin.seat(dir.path(), name, token).await;
        let rendered = await_relay_error(&seat).await;
        assert!(
            rendered.contains(expected),
            "the {name} seat should carry {expected:?} — got {rendered:?}"
        );
    }
}

/// A slot whose entitlement horizon has passed loses its live connections.
///
/// Deterministic by construction: the sweep is handed a SYNTHETIC `now` past
/// the horizon rather than waiting out a short-lived voucher. The matching
/// "typed reconnect denial" half of the expiry design lives in
/// `typed_reason_prefix_stable`'s pre-expired seat, for the same reason.
///
/// Note what is NOT asserted: `live_conn_count() == 0` afterwards. iroh's
/// backoff resets once a connection has been established, so the seat
/// reconnects within milliseconds — the sweep's own return value is the
/// truthful observable, not the steady state after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn expired_voucher_swept() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "lapsing");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-6c617073696e")]).await;

    let expires = twin.now + 3_600;
    let token = token_between(&twin.issuer, &twin.root, twin.now - 60, expires);
    let seat = twin.seat(dir.path(), "lapsing", Some(&token)).await;
    await_relay_connected(&seat).await;

    // Before the horizon: nothing swept.
    assert!(
        twin.sweep_at(expires - 1).is_empty(),
        "a live entitlement must not be swept"
    );

    // Past it (plus zero slack): the connection goes.
    let swept = twin.sweep_at(expires + 1);
    assert_eq!(swept.len(), 1, "exactly the lapsed connection: {swept:?}");
    assert_eq!(swept[0].reason, "entitlement_disconnect");
    assert!(
        swept[0].found,
        "the sweep must have found a REAL live relay connection to close"
    );
    assert!(
        twin.recorded("entitlement_disconnect", Some("found_live_conn=true")),
        "events: {:?}",
        twin.events()
    );
}

/// The admission cycle feeds the slot horizon, and the horizon only ever
/// advances.
///
/// This is PRD acceptance criterion 6's "the ratchet cycle feeds the slot
/// horizon", proven at the layer where the mechanism actually lives.
///
/// It is deliberately NOT shaped as "install a token at runtime and watch the
/// relay admit". That cannot pass against iroh 1.0.x: `start_active_relay`
/// reads `auth_token` from the relay map ONCE at actor creation, and
/// `reap_active_relays` only drops actors whose inbox has closed — so a denied
/// home-relay actor never stops and `set_relay_auth`'s Remove-then-Insert cycle
/// is a no-op for a LIVE actor. A refreshed voucher therefore takes effect at
/// the next bind, which is what `..._takes_effect_on_rebind` covers and what
/// production does anyway (the daemon writes `voucher.b64`; the token rides the
/// next bind).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voucher_refresh_ratchet() {
    let dir = tempfile::tempdir().unwrap();
    let early = seat_id(dir.path(), "early");
    let later = seat_id(dir.path(), "later");
    let stale = seat_id(dir.path(), "stale");
    let twin = GatedTwin::start(
        dir.path(),
        &[
            (early, "00000000-0000-4000-8000-6561726c7900"),
            (later, "00000000-0000-4000-8000-6c6174657200"),
            (stale, "00000000-0000-4000-8000-7374616c6500"),
        ],
    )
    .await;

    let t1 = twin.now + 1_800;
    let t2 = twin.now + 7_200;
    let t0 = twin.now + 600;

    let seat_early = twin
        .seat(
            dir.path(),
            "early",
            Some(&token_between(&twin.issuer, &twin.root, twin.now - 60, t1)),
        )
        .await;
    await_relay_connected(&seat_early).await;
    assert_eq!(twin.slot().horizon(), t1, "the first admission sets it");

    let seat_later = twin
        .seat(
            dir.path(),
            "later",
            Some(&token_between(&twin.issuer, &twin.root, twin.now - 60, t2)),
        )
        .await;
    await_relay_connected(&seat_later).await;
    assert_eq!(twin.slot().horizon(), t2, "a longer voucher advances it");

    let seat_stale = twin
        .seat(
            dir.path(),
            "stale",
            Some(&token_between(&twin.issuer, &twin.root, twin.now - 60, t0)),
        )
        .await;
    await_relay_connected(&seat_stale).await;
    assert_eq!(
        twin.slot().horizon(),
        t2,
        "a shorter voucher must NEVER retract the horizon — otherwise one \
         lagging seat could sweep the whole mesh off the relay"
    );

    // The horizon governs the sweep: past the shortest voucher, nothing goes.
    assert!(
        twin.sweep_at(t1 + 1).is_empty(),
        "the ratcheted horizon, not any individual voucher, gates the sweep"
    );
    assert_eq!(
        twin.sweep_at(t2 + 1).len(),
        3,
        "past the ratcheted horizon every connection on the slot goes"
    );
}

/// A refreshed voucher admits a seat that was previously refused — on rebind,
/// which is the mechanism production actually uses.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voucher_refresh_ratchet_takes_effect_on_rebind() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "refreshing");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-726566726573")]).await;

    // First bind: no voucher cached yet — refused, typed.
    let unpaid = twin.seat(dir.path(), "refreshing", None).await;
    let rendered = await_relay_error(&unpaid).await;
    assert!(
        rendered.contains("entitlement: missing voucher"),
        "{rendered:?}"
    );
    drop(unpaid);

    // The daemon has since fetched and cached a voucher; the seat rebinds.
    let token = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    let paid = twin.seat(dir.path(), "refreshing", Some(&token)).await;
    await_relay_connected(&paid).await;
    assert!(twin.slot().live_conn_count() > 0);
}

/// The seat's REAL classifier reaches `DenyClass::Entitlement` on the REAL
/// wrapped string.
///
/// `classify_deny`, `DenyClass` and `relay_health` are all `pub(crate)`, so the
/// verdict has exactly one public seam: H7's forced-refresh nudge, which
/// `sample_relay_health` fires iff the class came back `Entitlement` AND the
/// relay is managed. Receiving on the channel is therefore a proof of
/// classification — and simultaneously the live arm for hardening H7.
///
/// The supervisor stays in the BOOTSTRAP window (no snapshot file) on purpose:
/// installing one activates the relay ceiling, and a ceiling minted without
/// relays is the signed LAN-only posture, which would strip the twin's relay
/// before it was ever dialled.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_voucher_deny_reaches_the_seat_classifier() {
    use proxenos_mesh::{KeepaliveConfig, MeshConfig, MeshSupervisor};
    use tokio_util::sync::CancellationToken;

    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "sup");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-00000000d5b2")]).await;

    let root_pub_path = dir.path().join("sup/root-pub.sec1");
    std::fs::write(&root_pub_path, twin.root.root_public_sec1()).unwrap();

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        // Deliberately absent — see the doc comment.
        snapshot_path: dir.path().join("sup/snapshot.bin"),
        transport_key_path: dir.path().join("sup/transport.key"),
        capability_key_path: dir.path().join("sup/capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![twin.url.clone()],
        relay_selection: None,
        // The seat that most needs a voucher is the one that has none yet.
        relay_auth_token: None,
        managed_relay_suffixes: managed_suffixes(),
        entitlement_refresh: Some(tx),
        keepalive: KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        // Tick fast: the health sample rides the existing tick, never a
        // second timer.
        poll_interval: Duration::from_millis(200),
        static_peers: vec![],
        coordinators: vec![],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        a2a_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        agent_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    })
    .await
    .unwrap();

    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    tokio::time::timeout(PATIENCE, rx.recv())
        .await
        .expect(
            "H7 must force a voucher refresh — reaching this means classify_deny \
             returned Entitlement on the live wrapped string",
        )
        .expect("the refresh channel stays open");

    token.cancel();
    let _ = run.await;
}

/// How long to watch a live endpoint after swapping its relay credential.
///
/// iroh's dial backoff runs 10 ms → 16 s with jitter, so measured from the
/// first denial this window covers roughly nine reconnect attempts — many
/// times more than the one needed to observe whether a swapped token is ever
/// picked up.
const SWAP_OBSERVATION: Duration = Duration::from_secs(10);

/// MEASURED UPSTREAM LIMITATION (iroh 1.0.1 and 1.0.2, byte-identical here):
/// swapping a relay's `auth_token` on a LIVE endpoint never re-authenticates.
///
/// This is a TRIPWIRE, not an endorsement. It asserts the behaviour we
/// measured so the limitation is documented by evidence rather than by
/// source-reading — and so that **when iroh fixes it this test FAILS loudly**,
/// which is the signal to delete the rebind workaround and flip the assertion.
///
/// Why it happens, confirmed to the line:
/// - `ActiveRelayActor::new` builds `relay_client_builder` ONCE from options
///   carrying the token (`actor.rs:272`), stores it (`:279`), and every
///   reconnect clones that same builder (`:488`) — so even a relay restart
///   reuses the original credential.
/// - `Endpoint::{remove,insert}_relay` only send `ActorMessage::RelayMapChange`
///   (`socket.rs:1236-1256`), whose handler just schedules a net-report re-run
///   (`handle_relay_map_change` → `re_stun`, `socket.rs:1763`). No actor is
///   stopped, and `on_network_change` early-returns when the preferred relay
///   is unchanged.
/// - A denied HOME relay actor never exits on its own: the inactivity arm is
///   guarded `if !self.is_home_relay` (`actor.rs:473`, `:646`) and the dial
///   backoff is `.without_max_times()` (`:355`). It retries forever with the
///   stale credential.
///
/// Consequence for this product: the map cycle alone cannot complete a paid
/// activation on a running daemon, and an endpoint older than the voucher
/// validity re-presents its expired birth token on every reconnect. The
/// seat-side CURE is the supervisor's gated-and-differing endpoint rebind
/// (byzantion/10.5a as-built, `maybe_enqueue_rebind`), proven live by
/// `voucher_refresh_rebinds_and_admits_live` below; the raw next-bind
/// mechanism it rides is `voucher_refresh_ratchet_takes_effect_on_rebind`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_relay_auth_swap_never_re_authenticates() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "swapping");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-737761707069")]).await;

    // 1. The seat comes up with no cached voucher and is refused, typed.
    let seat = twin.seat(dir.path(), "swapping", None).await;
    let rendered = await_relay_error(&seat).await;
    assert!(
        rendered.contains("entitlement: missing voucher"),
        "precondition: the seat must be refused for the billing reason — got {rendered:?}"
    );

    // 2. The subscription activates: the daemon fetches a voucher and runs
    //    exactly the cycle `set_relay_auth` performs on the live endpoint.
    let token = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    let url: iroh::RelayUrl = twin.url.parse().expect("the twin's relay url parses");
    seat.remove_relay(&url).await;
    seat.insert_relay(url, Some(&token)).await;

    // 3. Measure. A `Ok(())` here would mean iroh picked the new token up.
    let reauthenticated = tokio::time::timeout(SWAP_OBSERVATION, async {
        loop {
            if seat
                .home_relay_status()
                .iter()
                .any(|(_, connected, _)| *connected)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await;

    // 4. CONTROL — the same identity, the same token, on a fresh bind. This
    //    proves the token itself is good and the relay would admit it, so
    //    step 3's negative is about the live-swap path and nothing else.
    drop(seat);
    let rebound = twin.seat(dir.path(), "swapping", Some(&token)).await;
    await_relay_connected(&rebound).await;

    assert!(
        reauthenticated.is_err(),
        "iroh appears to have gained live relay-credential refresh — the \
         control below already proved the token is valid, so this is the \
         upstream fix landing. Delete the rebind workaround, flip this \
         assertion, and update the supervisor's set_relay_auth docs."
    );
}

/// Does a relay-side DISCONNECT make a seat pick up a swapped credential?
///
/// The question that decides whether "have the relay kick them" is a viable
/// remediation for the live-swap gap above. Answer: **no**. The seat reconnects
/// promptly (iroh is tolerant here — backoff resets after an established
/// connection), but it reconnects presenting the ORIGINAL credential, because
/// `relay_client_builder` is cloned per attempt from the one built at actor
/// creation (`actor.rs:272` → `:488`). A relay restart behaves identically.
///
/// The experiment is self-disambiguating and CLOCK-FREE: the original token is
/// valid, the swapped-in replacement is deliberately MALFORMED, and the
/// disconnect is driven by a synthetic-`now` sweep. A reconnect presenting the
/// replacement would be refused `invalid voucher (malformed)`; one presenting
/// the original earns a second `allow`. Which event lands names which
/// credential went on the wire, with no dependence on wall-clock — an earlier
/// draft of this arm let a short-lived token lapse in real time and flaked
/// under a loaded runner, which is precisely the trap the rest of this file
/// avoids.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relay_side_disconnect_reconnects_with_the_original_token() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "kicked");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-6b69636b6564")]).await;

    let expiry = twin.now + 3_600;
    let original = token_between(&twin.issuer, &twin.root, twin.now - 60, expiry);

    let seat = twin.seat(dir.path(), "kicked", Some(&original)).await;
    await_relay_connected(&seat).await;

    let allows = || {
        twin.events()
            .iter()
            .filter(|e| e["event"] == "allow")
            .count()
    };
    assert_eq!(allows(), 1, "the initial admission");

    // The daemon refreshes — but hands over a credential the relay will refuse,
    // so USING it is loudly distinguishable from ignoring it.
    let url: iroh::RelayUrl = twin.url.parse().expect("the twin's relay url parses");
    seat.remove_relay(&url).await;
    seat.insert_relay(url, Some("!!!not-a-token!!!")).await;

    // The relay drops the connection — the strongest nudge a server can give,
    // and exactly what a relay restart looks like to the client.
    let swept = twin.sweep_at(expiry + 1);
    assert_eq!(
        swept.len(),
        1,
        "the relay must have kicked the seat: {swept:?}"
    );
    assert!(swept[0].found, "a real live connection was closed");

    // It reconnects, and is admitted again — so it presented the ORIGINAL.
    tokio::time::timeout(PATIENCE, async {
        loop {
            if allows() >= 2 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("iroh should reconnect promptly after a relay-side disconnect");

    assert_eq!(
        twin.events()
            .iter()
            .filter(|e| e["event"] == "entitlement_deny")
            .count(),
        0,
        "the seat never presented the swapped-in credential — had it done so, \
         the malformed token would have produced an entitlement_deny. If this \
         now fails, reconnect began honouring live swaps: re-evaluate the \
         rebind workaround. Events: {:?}",
        twin.events()
    );
}

/// The voucher-refresh rebind, END TO END (byzantion/10.5a as-built) — the
/// arm that turns the two tripwires' measured limitation into a working
/// activation, live: denied at connect → H7 nudges the daemon → the fresh
/// voucher lands (`RelayAuthClient::set`, the daemon's exact call) → the
/// supervisor's gated-and-differing trigger enqueues an endpoint rebind
/// through the ordered executor → the FRESH endpoint presents the voucher at
/// connect → the relay ADMITS. No process restarted anywhere.
///
/// This is the arm that must FAIL if the rebind machinery regresses to the
/// pre-fix behaviour, where the only cure was a daemon restart. The
/// blast-radius half (an accept loop and the rebound side's own dials
/// surviving the swap) is proven at the transport layer by proxenos-ipc's
/// `rebind_preserves_identity_and_accept_follows_the_successor`; a
/// supervisor-level presence-recovery twin is deliberately NOT built here —
/// it would need an installed snapshot for admission, and any installed
/// snapshot activates the relay ceiling, which strips a plain-HTTP loopback
/// relay (see the module doc). Conn-loss recovery is generic supervisor
/// machinery with its own coverage; what rebind adds beyond conn loss is
/// exactly the transport-layer pair above.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voucher_refresh_rebinds_and_admits_live() {
    use proxenos_mesh::{KeepaliveConfig, MeshConfig, MeshSupervisor};
    use tokio_util::sync::CancellationToken;

    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "sup");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-00000000d5b2")]).await;

    let root_pub_path = dir.path().join("sup/root-pub.sec1");
    std::fs::write(&root_pub_path, twin.root.root_public_sec1()).unwrap();

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        // Absent on purpose: the bootstrap window (see the module doc).
        snapshot_path: dir.path().join("sup/snapshot.bin"),
        transport_key_path: dir.path().join("sup/transport.key"),
        capability_key_path: dir.path().join("sup/capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![twin.url.clone()],
        relay_selection: None,
        relay_auth_token: None,
        managed_relay_suffixes: managed_suffixes(),
        entitlement_refresh: Some(tx),
        keepalive: KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        poll_interval: Duration::from_millis(200),
        static_peers: vec![],
        coordinators: vec![],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        a2a_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        agent_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    })
    .await
    .unwrap();
    let relay_auth = sup.relay_auth_client();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    // Denied at connect (no voucher), and H7 nudges — the activation's
    // first half, already proven by the classifier arm; here it sequences
    // the second half.
    tokio::time::timeout(PATIENCE, rx.recv())
        .await
        .expect("H7 must nudge the refresh")
        .expect("the refresh channel stays open");
    assert!(
        twin.recorded("entitlement_deny", Some("missing voucher")),
        "events: {:?}",
        twin.events()
    );

    // The daemon's fetch succeeded — the fresh voucher lands exactly the way
    // entitlement::refresh_task delivers it.
    let voucher = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    relay_auth.set(Some(voucher)).await;

    // The supervisor rebinds and the relay ADMITS the seat.
    tokio::time::timeout(PATIENCE, async {
        loop {
            if twin.recorded("allow", None) && twin.slot().live_conn_count() > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect(
        "the fresh voucher must be presented WITHOUT a restart — the \
         gated-and-differing rebind is the mechanism under test",
    );

    token.cancel();
    let _ = run.await;
}

/// byzantion/10.5a as-built: the typed gate reaches the REAL tag-98 wire
/// body, live — the arm the bootstrap relay list makes possible.
///
/// Before that list, link 2 of the wire→pane chain was live-unreachable by
/// construction: `effective` renders only from the installed ceiling, a
/// ceiling entry must be `https`, and a hermetic relay cannot get a
/// verifiable certificate — so the twin's epoch-0 seat rendered NO relay
/// rows and link 2 lived on injected strings alone. The bootstrap list is
/// the as-built fix (and not test convenience: an epoch-0 seat denied by a
/// managed relay is the ACTIVATION moment, and the subscribe banner has to
/// be able to reach that operator). This arm closes the loop: a real relay's
/// real refusal, through the real supervisor, read out of the real
/// `QueryMeshStatusResponse` — the exact bytes the Fleet pane consumes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bootstrap_gate_reaches_the_wire_live() {
    use proxenos_mesh::{KeepaliveConfig, MeshConfig, MeshSupervisor};
    use tokio_util::sync::CancellationToken;

    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "wire");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-776972650000")]).await;

    let root_pub_path = dir.path().join("wire/root-pub.sec1");
    std::fs::write(&root_pub_path, twin.root.root_public_sec1()).unwrap();

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let sup = MeshSupervisor::start(MeshConfig {
        root_pub_path,
        snapshot_path: dir.path().join("wire/snapshot.bin"),
        transport_key_path: dir.path().join("wire/transport.key"),
        capability_key_path: dir.path().join("wire/capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![twin.url.clone()],
        relay_selection: None,
        relay_auth_token: None,
        managed_relay_suffixes: managed_suffixes(),
        entitlement_refresh: Some(tx),
        keepalive: KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        poll_interval: Duration::from_millis(200),
        static_peers: vec![],
        coordinators: vec![],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        a2a_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        agent_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    })
    .await
    .unwrap();
    let status_client = sup.mesh_status_client();
    let token = CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    // The H7 nudge proves the deny was sampled and classified; the status
    // read then rides the same event queue, so the fold is already folded.
    tokio::time::timeout(PATIENCE, rx.recv())
        .await
        .expect("H7 must nudge")
        .expect("channel open");

    let relays = tokio::time::timeout(PATIENCE, async {
        loop {
            let relays = status_client
                .status()
                .await
                .expect("supervisor running")
                .relays
                .expect("relays present on a mesh seat");
            if relays.bootstrap.iter().any(|b| b.gated) {
                return relays;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the typed gate must reach the tag-98 body");

    assert!(relays.bootstrap_active);
    assert!(
        relays.effective.is_empty(),
        "nothing may render as signed-derived at epoch 0"
    );
    assert_eq!(relays.bootstrap.len(), 1);
    // Parse-compare: the wire carries the parse-normalized URL.
    assert_eq!(
        relays.bootstrap[0].url.parse::<iroh::RelayUrl>().unwrap(),
        twin.url.parse::<iroh::RelayUrl>().unwrap()
    );
    assert!(
        relays.bootstrap[0]
            .gate_reason
            .contains("entitlement: missing voucher"),
        "got {:?}",
        relays.bootstrap[0].gate_reason
    );

    token.cancel();
    let _ = run.await;
}

/// How long a root-switch arm waits for the seat's static coordinator client
/// to get through. The seat cannot complete a coordinator handshake until it
/// holds a snapshot naming the coordinator (symmetric admission), and every
/// refused dial before that backs off on `backoff_delay`'s 1 s → 60 s ladder
/// (+25% jitter). Bounded above that cap so a slow runner is a slow pass, not
/// a flake; the success path is seconds.
const COORDINATOR_DIAL_PATIENCE: Duration = Duration::from_secs(90);

/// The hosted coordinator serving the SAME [`SlotRegistry`] as a
/// [`GatedTwin`]'s relay — the fsn1 shape (byzantion/10.2): the relay plane
/// creates a slot from a verified voucher, and the coordinator resolves a
/// fetch's authority claim against those same slots, never creating one.
struct TwinCoordinator {
    id: [u8; 32],
    hints: Vec<std::net::SocketAddr>,
    token: tokio_util::sync::CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl TwinCoordinator {
    async fn stop(self) {
        self.token.cancel();
        let _ = self.task.await;
    }
}

impl GatedTwin {
    /// Serve the coordinator under the identity the gate already names as its
    /// colocated coordinator (the `0xC0` seed `start` passes as H2's id), on
    /// direct loopback paths only.
    async fn serve_coordinator(&self, dir: &Path) -> TwinCoordinator {
        let key_path = dir.join("coordinator/transport.key");
        std::fs::create_dir_all(key_path.parent().expect("has a parent")).expect("coord dir");
        // Provision (inject) the fixed identity with the custody
        // load_transport_key demands (0600 / owner-only DACL).
        std::fs::write(&key_path, "c0".repeat(32)).expect("coord key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))
                .expect("coord key mode");
        }
        #[cfg(windows)]
        proxenos_ipc::set_owner_only_acl(&key_path).expect("coord key acl");
        let key = proxenos_mesh::load_transport_key(&key_path).expect("coord key loads");
        let view: Arc<dyn proxenos_ipc::MembershipView> = self.registry.clone();
        let transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_view(
                &key,
                vec![proxenos_mesh::COORD_ALPN.to_vec()],
                &[],
                view,
                true,
                false,
            )
            .await
            .expect("coordinator binds"),
        );
        let hints = transport.bound_sockets();
        let token = tokio_util::sync::CancellationToken::new();
        let task = tokio::spawn(proxenos_agora::coord::serve_hosted(
            self.registry.clone(),
            transport,
            token.child_token(),
        ));
        TwinCoordinator {
            id: key.endpoint_id(),
            hints,
            token,
            task,
        }
    }

    /// The relay's FIRST admission decision about `id`, once one is recorded:
    /// `(event, slot)`, where `slot` is the admitting slot's `root_pub_hash`
    /// (hex) on the slot-attributed kinds.
    async fn first_decision(&self, id: &[u8; 32]) -> (String, Option<String>) {
        let id = proxenos_types::hex(id);
        tokio::time::timeout(PATIENCE, async {
            loop {
                if let Some(e) = self.events().into_iter().find(|e| {
                    e["endpoint_id"] == id.as_str()
                        && matches!(
                            e["event"].as_str(),
                            Some("allow" | "deny" | "entitlement_deny")
                        )
                }) {
                    return (
                        e["event"].as_str().unwrap_or_default().to_string(),
                        e["slot"].as_str().map(str::to_string),
                    );
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the relay should decide about the seat's first bind")
    }
}

/// A real supervised seat for the root-switch arms: bootstrap window (no
/// snapshot on file yet — see the module doc for why a hermetic relay forces
/// it), the twin's relay, and the colocated coordinator as its one static
/// coordinator.
fn switch_seat_config(
    dir: &Path,
    name: &str,
    root_pub_sec1: &[u8],
    cached_voucher: Option<String>,
    relay_url: &str,
    coordinator: &TwinCoordinator,
    refresh: tokio::sync::mpsc::Sender<()>,
) -> proxenos_mesh::MeshConfig {
    let root_pub_path = dir.join(name).join("root-pub.sec1");
    std::fs::write(&root_pub_path, root_pub_sec1).expect("pinned root");
    proxenos_mesh::MeshConfig {
        root_pub_path,
        snapshot_path: dir.join(name).join("snapshot.bin"),
        transport_key_path: dir.join(name).join("transport.key"),
        capability_key_path: dir.join(name).join("capability.key"),
        policy: VerifierPolicy::AllowDevSoftware,
        relay_urls: vec![relay_url.to_string()],
        relay_selection: None,
        // What the daemon reads from `<state_dir>/mesh/voucher.b64`.
        relay_auth_token: cached_voucher,
        managed_relay_suffixes: managed_suffixes(),
        entitlement_refresh: Some(refresh),
        keepalive: proxenos_mesh::KeepaliveConfig {
            interval: Duration::from_secs(600),
            degraded_misses: 2,
            gone_misses: 4,
        },
        poll_interval: Duration::from_millis(200),
        static_peers: vec![],
        coordinators: vec![proxenos_mesh::CoordinatorPeer {
            id: coordinator.id,
            relay_url: None,
            hints: coordinator.hints.clone(),
        }],
        lan_discovery: false,
        loopback_only: true,
        events: None,
        a2a_handler: None,
        inference_handler: None,
        ssh_handler: None,
        // gortyn/4.1: `None` IS the inertness claim — no daemon
        // handler exists, so no configuration here can serve.
        agent_handler: None,
        advertise_inference: false,
        serve_coordinator: false,
        authorized: None,
    }
}

/// R4b (`docs/future/0215`): a seat whose mesh root switched — a new pinned
/// root, its endpoint key RETAINED, the OLD root's voucher still cached — must
/// not carry that voucher into its first bind.
///
/// On an unguarded seat whose first relay connection carries the old voucher
/// (see `refresh_first` below for the race a refresh can win; R4's rehearsal
/// step 8a measured it with the entitlement service unreachable), the relay
/// verifies it (it is genuine), seats the connection in the slot of the
/// VOUCHER's root, and admits it: the seat is still a member of that snapshot,
/// under the same key. A live relay actor never re-presents a swapped
/// credential (`a_live_relay_auth_swap_never_re_authenticates`), and the
/// coordinator resolves the seat's NEW authority without ever creating a
/// slot, so in this single-seat rig only a new-root voucher can open the slot
/// the seat's fetch needs.
///
/// The arm walks the repaired path end to end over ONE registry:
/// 1. the first bind does not present the old token (the relay's first
///    decision is not an admission into the old root's slot);
/// 2. the refresh lands the new root's voucher (`RelayAuthClient::set`, the
///    daemon's call) and the seat is admitted into a NEW slot it creates;
/// 3. with the new snapshot on file, the seat's coordinator fetch under the
///    new root binds that slot — answered send-me-yours, so the seat publishes
///    and fills it with its own membership.
///
/// `refresh_first` takes the daemon's two real orderings. `false` waits for
/// the relay's verdict on the first bind and then for H7's nudge before the
/// new voucher lands — the discriminating arm: the first bind always carries
/// the bind-time credential, so the unguarded seat is admitted into the old
/// slot every time. `true` lands it at once, as the refresh task's delay-0
/// first pass can; a refresh that beats the relay actor's creation is born
/// into it, so this arm can pass on an unguarded seat too and pins only that
/// neither path ends anywhere but the new slot.
async fn root_switch_reaches_the_new_slot(refresh_first: bool) {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "switch");
    // Root A: the seat's OLD mesh, boot-seeded on the relay with the seat as a
    // member.
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-00000000a5e1")]).await;
    let coordinator = twin.serve_coordinator(dir.path()).await;
    let old_slot = proxenos_types::hex(&twin.slot().root_pub_hash());

    // Root B: the NEW mesh. A fresh root allocates new seat uuids; the
    // coordinator is an ordinary member (the seat's own hook must admit it).
    let root_b = MeshRoot::generate();
    let auth_b = root_b.root_public_sec1();
    let snapshot_b = snapshot_bytes(
        &root_b,
        1,
        &[
            (id, "00000000-0000-4000-8000-00000000b5e1"),
            (coordinator.id, "00000000-0000-4000-8000-00000000c00d"),
        ],
        &[],
    );

    let old_voucher = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    let new_voucher = token_between(&twin.issuer, &root_b, twin.now - 60, twin.now + 3_600);

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let cfg = switch_seat_config(
        dir.path(),
        "switch",
        &auth_b,
        Some(old_voucher),
        &twin.url,
        &coordinator,
        tx,
    );
    let snapshot_path = cfg.snapshot_path.clone();
    let sup = proxenos_mesh::MeshSupervisor::start(cfg)
        .await
        .expect("the seat starts on its new root");
    let relay_auth = sup.relay_auth_client();
    let token = tokio_util::sync::CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    if refresh_first {
        relay_auth.set(Some(new_voucher.clone())).await;
    }

    // 1. The first bind cannot use the old root's voucher.
    let (event, slot) = twin.first_decision(&id).await;
    assert!(
        !(event == "allow" && slot.as_deref() == Some(old_slot.as_str())),
        "the first bind presented the OLD root's cached voucher and the relay \
         admitted it into the old root's slot. Events: {:?}",
        twin.events()
    );

    if !refresh_first {
        tokio::time::timeout(PATIENCE, rx.recv())
            .await
            .expect("H7 must nudge the refresh")
            .expect("the refresh channel stays open");
        relay_auth.set(Some(new_voucher)).await;
    }

    // 2. The new root's voucher admits the seat into a NEW slot.
    let new_slot = tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some(slot) = twin.registry.resolve_by_authority(&auth_b)
                && slot.live_conn_count() > 0
            {
                return slot;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "the new root's voucher never admitted the seat into a new-root \
             slot. Events: {:?}",
            twin.events()
        )
    });
    assert_eq!(
        twin.slot().live_conn_count(),
        0,
        "nothing of this seat may ride the old root's slot"
    );

    // 3. The coordinator fetch under the new root succeeds. Staged only now:
    //    an installed snapshot activates the relay ceiling, which strips the
    //    twin's plain-HTTP relay (module doc).
    std::fs::write(&snapshot_path, &snapshot_b).unwrap();
    tokio::time::timeout(COORDINATOR_DIAL_PATIENCE, async {
        loop {
            if new_slot.is_member(&id) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect(
        "the seat's coordinator fetch under the new root must bind the new \
         slot (a refused fetch never publishes, so the slot stays empty)",
    );

    token.cancel();
    let _ = run.await;
    coordinator.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_root_switch_with_an_immediate_refresh_reaches_the_new_slot() {
    root_switch_reaches_the_new_slot(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_root_switch_never_presents_the_old_roots_cached_voucher() {
    root_switch_reaches_the_new_slot(false).await;
}

/// R4b's other half: a cached voucher that IS for the pinned root still rides
/// the first bind — and needs no entitlement service at all, because the relay
/// verifies it offline against its pinned issuers. A screen that dropped a
/// matching token (a hash-vs-raw or compressed-key slip) would turn every
/// restart during an issuer outage into a deny; this arm fails on that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_matching_cached_voucher_rides_the_first_bind_with_the_issuer_offline() {
    let dir = tempfile::tempdir().unwrap();
    let id = seat_id(dir.path(), "steady");
    let twin = GatedTwin::start(dir.path(), &[(id, "00000000-0000-4000-8000-0000005ead11")]).await;
    let coordinator = twin.serve_coordinator(dir.path()).await;
    let slot = proxenos_types::hex(&twin.slot().root_pub_hash());
    let cached = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let sup = proxenos_mesh::MeshSupervisor::start(switch_seat_config(
        dir.path(),
        "steady",
        &twin.root.root_public_sec1(),
        Some(cached),
        &twin.url,
        &coordinator,
        tx,
    ))
    .await
    .expect("the seat starts");
    let token = tokio_util::sync::CancellationToken::new();
    let run = tokio::spawn(sup.run(token.clone()));

    let (event, admitted_into) = twin.first_decision(&id).await;
    assert_eq!(
        (event.as_str(), admitted_into.as_deref()),
        ("allow", Some(slot.as_str())),
        "the matching cached voucher must be presented at the first bind. \
         Events: {:?}",
        twin.events()
    );
    assert!(
        rx.try_recv().is_err(),
        "an admitted seat has nothing to refetch: no H7 nudge"
    );

    token.cancel();
    let _ = run.await;
    coordinator.stop().await;
}

/// Everything the production subscriber writes, for [`the_journal_names_no_client`].
#[derive(Clone, Default)]
struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("capture lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `future/0188`: with the shipped subscriber at its DEFAULT filter, the
/// relay's journal names no client — no client address, no endpoint id, no
/// slot root — across an admission and a slot-less refusal.
///
/// It greps for the fixture VALUES, in every form a formatter could render
/// them (hex, a hex prefix such as iroh's short form, and the `[u8]` debug
/// array), never for field names: a renamed field must not turn the check
/// green. Only the relay side's lines are judged (targets `proxenos_agora`
/// and `iroh_relay::server`); the seats in this process log their own ids,
/// which are not the relay's journal.
///
/// The subscriber is the thread-local `set_default` guard (the repo rule, F-51:
/// never a global install in tests), so the runtime is current-thread: the
/// relay's tasks and this test's run on the one thread the guard covers.
#[tokio::test(flavor = "current_thread")]
async fn the_journal_names_no_client() {
    let captured = Captured::default();
    let sink = captured.clone();
    let _guard =
        tracing::subscriber::set_default(proxenos_agora::logging::subscriber(None, move || {
            sink.clone()
        }));

    let dir = tempfile::tempdir().unwrap();
    let paid = seat_id(dir.path(), "paid");
    let unpaid = seat_id(dir.path(), "unpaid");
    let twin = GatedTwin::start(
        dir.path(),
        &[
            (paid, "00000000-0000-4000-8000-706169640000"),
            (unpaid, "00000000-0000-4000-8000-756e70616964"),
        ],
    )
    .await;

    let token = token_between(&twin.issuer, &twin.root, twin.now - 60, twin.now + 3_600);
    let admitted = twin.seat(dir.path(), "paid", Some(&token)).await;
    await_relay_connected(&admitted).await;
    let refused = twin.seat(dir.path(), "unpaid", None).await;
    await_relay_error(&refused).await;
    // Both decisions happened, so every line they could write was written.
    assert!(twin.recorded("allow", None) && twin.recorded("entitlement_deny", None));

    let journal = String::from_utf8(captured.0.lock().expect("capture lock").clone())
        .expect("the formatter writes UTF-8");
    let relay_lines: Vec<&str> = journal
        .lines()
        .filter(|line| line.contains("proxenos_agora") || line.contains("iroh_relay::server"))
        .collect();
    // The instrument fires: `relay::spawn` warns about plain HTTP at startup.
    assert!(
        relay_lines
            .iter()
            .any(|line| line.contains("plain-HTTP relay")),
        "the capture must see the relay's own lines; got {journal:?}"
    );

    let root_hash = proxenos_mesh_cert::root_pub_hash(&twin.root.root_public_sec1());
    let mut forbidden = vec!["127.0.0.1".to_string()];
    for value in [&paid[..], &unpaid[..], &root_hash[..]] {
        let hex = proxenos_types::hex(value);
        forbidden.push(hex[..10].to_string());
        forbidden.push(format!("{value:?}"));
    }
    for line in &relay_lines {
        for value in &forbidden {
            assert!(
                !line.contains(value.as_str()),
                "the relay journal names a client ({value}): {line}"
            );
        }
    }
}
