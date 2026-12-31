// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The hosted coordinator's endpoint is replaced (owed
//! release-readiness/t9/66): `proxenos_agora::replace` on the rig's real
//! relay and gate, with a small count and a short gap. The decision alone is
//! in `replace_table` and `replace_proptest`.
//!
//! Every test counts its arrivals in its comments. The coordinator's own
//! relay connection is one of them, and so is each one that follows it after
//! a replacement. The logins that only arrive are each another machine's, since
//! only the first of a machine counts whole.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use iroh::endpoint::Connection;
use iroh_relay::client::{Client, ClientBuilder};
use iroh_relay::protos::relay::{ClientToRelayMsg, Datagrams, RelayToClientMsg};
use iroh_relay::server::{Access, AccessControl as _, ClientRequest};
use iroh_relay::tls::CaTlsConfig;
use proxenos_agora::access::MeshAccessControl;
use proxenos_agora::arrivals::PARTS;
use proxenos_agora::events::EventLog;
use proxenos_agora::replace::{self, OnOwnRelay, Policy};
use proxenos_agora::slots::SlotRegistry;
use proxenos_agora::store::InstallOutcome;
use proxenos_ipc::{IrohTransport, MembershipView, MeshError, RegistrationExemption, SourceCap};
use proxenos_mesh::{COORD_ALPN, MeshStartError};
use proxenos_mesh_cert::{MeshRoot, VerifierPolicy};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::door::*;
use crate::door_slots_measure::on_relay;
use crate::relay_shares::{Login, fetch_by_relay, first_flights, journal_lines, seat_of, until};
use crate::{Captured, PATIENCE, secret, snapshot_bytes};

/// Replaced after four arrivals, at most every four seconds.
const QUICK: Policy = Policy {
    after_arrivals: 4,
    min_gap: Duration::from_secs(4),
    own_close_gap: Duration::from_secs(4),
    old_endpoint_out: Duration::from_secs(2),
    on_own_relay: None,
};

/// The rig's relay and gate, with its coordinator served by the replacing
/// loop.
struct Replacing {
    rig: Rig,
    /// Every endpoint bound so far, the current one last.
    bound: Arc<Mutex<Vec<Arc<IrohTransport>>>>,
    /// When each bind was tried, the first endpoint's included.
    tried: Arc<Mutex<Vec<Instant>>>,
    /// How many of the next binds fail.
    failing: Arc<AtomicUsize>,
    /// The next binds never return.
    hanging: Arc<AtomicBool>,
    /// The next binds are on no relay.
    off_relay: Arc<AtomicBool>,
    /// The next binds return only once their endpoint is on the relay.
    settled: Arc<AtomicBool>,
    started: Instant,
    stop: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl Replacing {
    async fn start(policy: Policy) -> Self {
        Self::start_capped(policy, SourceCap::off()).await
    }

    /// As [`Self::start`], every endpoint bound with the same `cap`, as
    /// `run_hosted` binds them.
    async fn start_capped(policy: Policy, cap: SourceCap) -> Self {
        let rig = Rig::start().await;
        let bound = Arc::new(Mutex::new(Vec::new()));
        let tried = Arc::new(Mutex::new(Vec::new()));
        let failing = Arc::new(AtomicUsize::new(0));
        let hanging = Arc::new(AtomicBool::new(false));
        let off_relay = Arc::new(AtomicBool::new(false));
        let settled = Arc::new(AtomicBool::new(false));
        let bind = {
            let (url, registry) = (rig.url.clone(), rig.registry.clone());
            let (bound, tried, failing) = (bound.clone(), tried.clone(), failing.clone());
            let (off_relay, settled) = (off_relay.clone(), settled.clone());
            let hanging = hanging.clone();
            move || {
                let (url, registry) = (url.clone(), registry.clone());
                let (bound, tried, failing) = (bound.clone(), tried.clone(), failing.clone());
                let (off_relay, settled) = (off_relay.clone(), settled.clone());
                let (hanging, cap) = (hanging.clone(), cap.clone());
                async move {
                    tried.lock().expect("tried lock").push(Instant::now());
                    let fails = failing
                        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                        .is_ok();
                    if fails {
                        return Err(MeshStartError::from(MeshError::Closed));
                    }
                    if hanging.load(Ordering::SeqCst) {
                        std::future::pending::<()>().await;
                    }
                    let view: Arc<dyn MembershipView> = registry;
                    let relay = (!off_relay.load(Ordering::SeqCst)).then_some(url.as_str());
                    let exempt = IrohTransport::bind_exempt(
                        RegistrationExemption::HostedCoordinator,
                        secret(COORD_SEED),
                        relay_mode(relay, None),
                        view,
                        proxenos_ipc::BindAddr::LoopbackOnly,
                        None,
                        cap,
                    )
                    .await?;
                    if settled.load(Ordering::SeqCst) {
                        on_relay(exempt.transport()).await;
                    }
                    bound
                        .lock()
                        .expect("bound lock")
                        .push(exempt.transport().clone());
                    Ok(exempt)
                }
            }
        };
        let first = bind().await.expect("rig: the first bind");
        let started = Instant::now();
        let stop = CancellationToken::new();
        let clients = rig
            .server
            .relay_service()
            .expect("the rig's relay")
            .clients()
            .clone();
        let task = tokio::spawn(replace::serve_hosted(
            rig.registry.clone(),
            rig.gate.clone(),
            clients,
            first,
            bind,
            policy,
            stop.clone(),
        ));
        let served = Self {
            rig,
            bound,
            tried,
            failing,
            hanging,
            off_relay,
            settled,
            started,
            stop,
            task,
        };
        on_relay(&served.current()).await;
        served
    }

    fn binds(&self) -> usize {
        self.bound.lock().expect("bound lock").len()
    }

    fn current(&self) -> Arc<IrohTransport> {
        self.bound
            .lock()
            .expect("bound lock")
            .last()
            .expect("the first endpoint")
            .clone()
    }

    /// The loopback address of the coordinator's current endpoint.
    fn at(&self) -> std::net::SocketAddr {
        self.current()
            .bound_sockets()
            .into_iter()
            .find(std::net::SocketAddr::is_ipv4)
            .expect("rig: the coordinator's loopback address")
    }

    /// Whether the coordinator comes to its `n`th endpoint, and that one to
    /// the relay.
    async fn has_bound(&self, n: usize) -> bool {
        if !comes(|| self.binds() >= n).await {
            return false;
        }
        on_relay(&self.current()).await;
        true
    }

    /// Waits until the first gap after the start has passed, and one look at
    /// the count after it.
    async fn past_the_first_gap(&self, policy: &Policy) {
        tokio::time::sleep_until(self.started + policy.min_gap + Duration::from_millis(1500)).await;
    }

    async fn stop(self) {
        self.stop.cancel();
        let _ = self.task.await;
        self.rig.stop().await;
    }
}

/// Whether `done` comes true within [`PATIENCE`]. For what a test claims:
/// the test asserts on the answer itself. A rig step waits with `until`.
async fn comes(done: impl Fn() -> bool) -> bool {
    tokio::time::timeout(PATIENCE, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok()
}

/// The relay connections of `count` machines, each of a mesh of its own, that the
/// gate admits and that stay open until dropped. None of them dials the coordinator.
/// Each mesh has its list: while one has none, the coordinator lets everybody in.
async fn arrive(rig: &Rig, count: u8) -> Vec<Login> {
    let mut logins = Vec::new();
    for seed in (0x31..).take(count.into()) {
        let root = MeshRoot::generate();
        let list = snapshot_bytes(&root, 1, &[(id(seed), MEMBER_DEV)], &[]);
        let now = proxenos_agora::boot::now_unix();
        let _ = rig
            .registry
            .seed_boot_slot(&root.root_public_sec1(), &list, now);
        logins.push(Login::open(&rig.url, seed, &token_for(&root)).await);
    }
    logins
}

/// `count` direct handshakes on the coordinator's current endpoint, dialed by
/// a seat that is on no relay and that the coordinator refuses.
async fn dial_directly(served: &Replacing, count: u64) {
    let stranger = served
        .rig
        .seat(0x77, SeatHook::Any, Posture::default())
        .await;
    let endpoint = served.current();
    let parts = || served.rig.gate.arrivals().count().parts();
    let before = parts();
    for _ in 0..count {
        let _ = tokio::time::timeout(
            PATIENCE,
            stranger.dial_for_test(id(COORD_SEED), &endpoint.bound_sockets(), COORD_ALPN),
        )
        .await;
    }
    // They can bring the replacement at once, and the count begins anew.
    until("rig: the direct handshakes ended", || {
        endpoint.is_closed() || parts().saturating_sub(before) >= count * PARTS
    })
    .await;
}

/// A plain relay login under `seed`'s key, if the relay admits it.
async fn login(url: &str, seed: u8, token: Option<&str>) -> Option<Client> {
    let tls = CaTlsConfig::default()
        .client_config(Arc::new(rustls::crypto::ring::default_provider()))
        .expect("client TLS config");
    let builder = ClientBuilder::new(
        url.parse::<iroh::RelayUrl>().expect("relay url"),
        secret(seed),
        iroh::dns::DnsResolver::builder().build(),
    )
    .tls_client_config(tls);
    let builder = match token {
        Some(token) => builder.auth_token(token.to_string()),
        None => builder,
    };
    tokio::time::timeout(PATIENCE, builder.connect())
        .await
        .expect("rig: the relay answers the login")
        .ok()
}

/// A relay connection under the coordinator's id, as the relay would hand it
/// to the gate.
fn own_request() -> ClientRequest {
    let (parts, _) = http::Request::builder()
        .uri("/relay")
        .body(())
        .expect("static request")
        .into_parts();
    ClientRequest::new(
        secret(COORD_SEED).public(),
        iroh_relay::http::ProtocolVersion::default(),
        parts,
    )
}

/// Installs `list` in the rig's slot.
fn install(rig: &Rig, list: &[u8]) {
    assert!(
        matches!(
            rig.registry.seed_boot_slot(
                &rig.root.root_public_sec1(),
                list,
                proxenos_agora::boot::now_unix()
            ),
            InstallOutcome::Installed { .. }
        ),
        "rig: the list installs"
    );
}

/// Whether `seat` is served the rig's list at `epoch` by relay, within
/// [`PATIENCE`].
async fn served_by_relay(rig: &Rig, seat: &IrohTransport, epoch: u64) -> bool {
    tokio::time::timeout(PATIENCE, async {
        while fetch_by_relay(rig, seat, &rig.root).await != Ok(epoch) {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .is_ok()
}

/// How long a member's dial of the coordinator may take.
const DIAL_BOUND: Duration = Duration::from_secs(5);
/// How long a finished handshake must stay open to count as let in: the
/// hook's refusal closes it at once.
pub(crate) const LET_IN_AFTER: Duration = Duration::from_millis(300);

/// A member's endpoint under `key`: on the relay, port mapping off, one
/// loopback socket.
pub(crate) async fn relay_member(url: &str, key: iroh::SecretKey, token: &str) -> iroh::Endpoint {
    iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(key)
        .relay_mode(relay_mode(Some(url), Some(token)))
        .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
        .expect("rig: a loopback address")
        .bind()
        .await
        .expect("rig: the member's endpoint binds")
}

/// One dial of the coordinator by the relay alone; whether the handshake
/// finished and the hook let the member in. The connection is closed again.
pub(crate) async fn let_in(ep: &iroh::Endpoint, coordinator: iroh::PublicKey, url: &str) -> bool {
    let url: iroh::RelayUrl = url.parse().expect("relay url");
    let addr = iroh::EndpointAddr::new(coordinator).with_relay_url(url);
    let Ok(Ok(conn)) = tokio::time::timeout(DIAL_BOUND, ep.connect(addr, COORD_ALPN)).await else {
        return false;
    };
    let stayed = tokio::time::timeout(LET_IN_AFTER, conn.closed())
        .await
        .is_err();
    conn.close(0u32.into(), b"");
    stayed
}

/// An endpoint under `key` that dials by address and is on no relay.
pub(crate) async fn direct_dialer(key: iroh::SecretKey) -> iroh::Endpoint {
    iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(key)
        .relay_mode(iroh::RelayMode::Disabled)
        .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr((std::net::Ipv4Addr::LOCALHOST, 0))
        .expect("rig: a loopback address")
        .bind()
        .await
        .expect("rig: the dialer binds")
}

/// One dial of the coordinator's current endpoint by its loopback address;
/// the connection, if the coordinator let it in and it stays.
async fn stays_at(dialer: &iroh::Endpoint, served: &Replacing) -> Option<Connection> {
    let addr = iroh::EndpointAddr::new(secret(COORD_SEED).public()).with_ip_addr(served.at());
    let conn = tokio::time::timeout(PATIENCE, dialer.connect(addr, COORD_ALPN))
        .await
        .ok()?
        .ok()?;
    tokio::time::timeout(LET_IN_AFTER, conn.closed())
        .await
        .is_err()
        .then_some(conn)
}

/// Dials the coordinator at `at` under `key`, by address and on no relay, and
/// says how the connection ended.
async fn dial_at(key: iroh::SecretKey, at: std::net::SocketAddr) -> String {
    let dialer = direct_dialer(key).await;
    let addr = iroh::EndpointAddr::new(secret(COORD_SEED).public()).with_ip_addr(at);
    let ended = tokio::time::timeout(PATIENCE, async {
        // The dialer's side can finish before the hook refuses it.
        match dialer.connect(addr, COORD_ALPN).await {
            Ok(conn) => format!("{:?}", conn.closed().await),
            Err(e) => format!("{e:?}"),
        }
    })
    .await
    .unwrap_or_else(|_| "it did not end".to_string());
    dialer.close().await;
    ended
}

/// Carries datagrams between a socket of the test's own and the coordinator,
/// over one relay connection under a member's key. A dial of the socket
/// reaches the coordinator by relay, under a key of the dialer's own. What comes
/// back goes to every socket that has dialed: a datagram does not say for which
/// it is, and each drops what is not its own.
pub(crate) struct Carrier {
    pub(crate) at: std::net::SocketAddr,
    _carrying: tokio::task::JoinSet<()>,
}

impl Carrier {
    pub(crate) async fn start(rig: &Rig, seed: u8, token: &str) -> Self {
        let client = login(&rig.url, seed, Some(token))
            .await
            .expect("rig: the relay admits the member");
        let (mut from_relay, mut to_relay) = client.split();
        let socket = tokio::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("rig: a loopback socket");
        let at = socket.local_addr().expect("rig: the socket's address");
        let mut carrying = tokio::task::JoinSet::new();
        carrying.spawn(async move {
            let mut dialers = std::collections::BTreeSet::new();
            let mut buf = vec![0u8; 65_535];
            loop {
                let send = tokio::select! {
                    got = socket.recv_from(&mut buf) => {
                        // Windows answers here for a dialer that has gone.
                        let Ok((n, from)) = got else { continue };
                        dialers.insert(from);
                        ClientToRelayMsg::Datagrams {
                            dst_endpoint_id: secret(COORD_SEED).public(),
                            datagrams: Datagrams::from(&buf[..n]),
                        }
                    }
                    msg = from_relay.next() => match msg {
                        Some(Ok(RelayToClientMsg::Datagrams { datagrams, .. })) => {
                            let one = datagrams
                                .segment_size
                                .map_or(datagrams.contents.len(), |size| size.get().into());
                            for datagram in datagrams.contents.chunks(one.max(1)) {
                                for dialer in &dialers {
                                    let _ = socket.send_to(datagram, dialer).await;
                                }
                            }
                            continue;
                        }
                        Some(Ok(RelayToClientMsg::Ping(data))) => ClientToRelayMsg::Pong(data),
                        Some(Ok(_)) => continue,
                        Some(Err(_)) | None => return,
                    },
                };
                if to_relay.send(send).await.is_err() {
                    return;
                }
            }
        });
        Self {
            at,
            _carrying: carrying,
        }
    }
}

/// What the admission hook tells a key that is no member's.
const REFUSED_BY_THE_HOOK: &str = "not in mesh membership";

/// Asserts that the member's device, which a list has revoked, is refused by
/// the relay's gate and by the hook of the coordinator's current endpoint.
async fn assert_the_member_is_refused(served: &Replacing) {
    let rig = &served.rig;
    assert!(
        login(&rig.url, MEMBER_SEED, Some(&rig.token))
            .await
            .is_none(),
        "the relay let the revoked device in"
    );
    let ended = dial_at(secret(MEMBER_SEED), served.at()).await;
    assert!(
        ended.contains(REFUSED_BY_THE_HOOK),
        "the revoked device at the coordinator: {ended}"
    );
}

/// Below the count the endpoint stays, though the gap has passed. At the
/// count it is replaced, by relay arrivals that never dial the coordinator,
/// and a member is served by the new endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_coordinator_is_replaced_at_the_count_and_serves_its_member_again() {
    // 1: the coordinator's own connection.
    let served = Replacing::start(QUICK).await;
    let rig = &served.rig;
    install(rig, &rig.snap2());
    // 2: the joiner's seat.
    let joiner = seat_of(rig, JOINER_SEED, &rig.token).await;
    assert_eq!(
        fetch_by_relay(rig, &joiner, &rig.root).await,
        Ok(2),
        "rig: the first endpoint serves the member"
    );
    served.past_the_first_gap(&QUICK).await;
    assert_eq!(served.binds(), 1, "replaced below the count");

    // 3 and 4: two machines of other meshes.
    let _arrived = arrive(rig, 2).await;
    assert!(served.has_bound(2).await, "not replaced at the count");
    assert!(
        served_by_relay(rig, &joiner, 2).await,
        "the new endpoint does not serve the member"
    );
    served.stop().await;
}

/// A member that dials the coordinator by relay is one arrival, its relay
/// connection, which the gate admits, and a 64th for each dial. Nothing is counted
/// late. Shown for an endpoint that finishes the handshake and closes, then for a
/// seat that fetches its list and stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_that_dials_by_relay_is_one_arrival() {
    const OUT_OF_REACH: Policy = Policy {
        after_arrivals: u64::MAX,
        min_gap: Duration::from_secs(4),
        own_close_gap: Duration::from_secs(4),
        old_endpoint_out: Duration::from_secs(2),
        on_own_relay: None,
    };
    /// Long enough for a connection that is made late to be counted.
    const LATER: Duration = Duration::from_secs(5);
    let served = Replacing::start(OUT_OF_REACH).await;
    let rig = &served.rig;
    install(rig, &rig.snap2());
    let arrivals = rig.gate.arrivals();
    // Admitted, ended, and what they and the dials count.
    let counts = || {
        let parts = arrivals.count().parts();
        (arrivals.admitted(), arrivals.ended(), parts)
    };

    // 1: the coordinator's own connection. 2: the member's.
    let member = relay_member(&rig.url, secret(MEMBER_SEED), &rig.token).await;
    assert!(
        let_in(&member, secret(COORD_SEED).public(), &rig.url).await,
        "rig: the member is let in"
    );
    member.close().await;
    assert!(
        comes(|| arrivals.ended() == 1).await,
        "the member's relay connection did not end"
    );
    assert_eq!(
        counts(),
        (2, 1, 2 * PARTS + 1),
        "a member that finished a handshake by relay"
    );
    tokio::time::sleep(LATER).await;
    assert_eq!(
        counts(),
        (2, 1, 2 * PARTS + 1),
        "some seconds after the member has gone"
    );

    // 3: the joiner's seat, which stays.
    let joiner = seat_of(rig, JOINER_SEED, &rig.token).await;
    assert_eq!(
        fetch_by_relay(rig, &joiner, &rig.root).await,
        Ok(2),
        "rig: the coordinator serves the seat"
    );
    let fetched = (3, 1, 3 * PARTS + 2);
    assert_eq!(counts(), fetched, "a seat that fetched by relay");
    tokio::time::sleep(LATER).await;
    assert_eq!(counts(), fetched, "some seconds into the seat's life");
    served.stop().await;
}

/// A machine that comes again and again counts one arrival for 64 returns: with the
/// coordinator's own and the machine's first, a count of three is reached at its
/// 64th return and not before.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_that_comes_again_counts_a_64th_each_time() {
    const THREE: Policy = Policy {
        after_arrivals: 3,
        ..QUICK
    };
    // 1: the coordinator's own. 2: the member's first.
    let served = Replacing::start(THREE).await;
    let rig = &served.rig;
    let arrivals = rig.gate.arrivals();
    for n in 1..=64 {
        drop(Login::open(&rig.url, MEMBER_SEED, &rig.token).await);
        until("rig: the relay reported the end", || arrivals.ended() >= n).await;
    }
    assert_eq!(arrivals.count().parts(), 2 * PARTS + 63);
    served.past_the_first_gap(&THREE).await;
    assert_eq!(served.binds(), 1, "replaced below the count");
    // 3: the 64th return.
    drop(Login::open(&rig.url, MEMBER_SEED, &rig.token).await);
    assert!(served.has_bound(2).await, "not replaced at the count");
    served.stop().await;
}

/// A dial by relay that finishes under another key than its relay connection's
/// counts for the key that finished: one arrival at first, then a 64th each time.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dial_over_anothers_relay_connection_counts_for_the_key_that_finished() {
    let served = Replacing::start(never_due(Duration::from_secs(1))).await;
    let rig = &served.rig;
    install(rig, &rig.snap2());
    // 1: the coordinator's own. 2: the member's.
    let carrier = Carrier::start(rig, MEMBER_SEED, &rig.token).await;
    let arrivals = rig.gate.arrivals();
    assert_eq!(arrivals.count().parts(), 2 * PARTS);
    let at = iroh::EndpointAddr::new(secret(COORD_SEED).public()).with_ip_addr(carrier.at);
    // 3: the joiner's, by the member's relay connection.
    for parts in [3 * PARTS, 3 * PARTS + 1, 3 * PARTS + 2] {
        let joiner = direct_dialer(secret(JOINER_SEED)).await;
        let conn = tokio::time::timeout(PATIENCE, joiner.connect(at.clone(), COORD_ALPN))
            .await
            .expect("rig: the dial ends")
            .expect("rig: the joiner is let in");
        assert!(
            comes(|| arrivals.count().parts() == parts).await,
            "{} and not {parts}",
            arrivals.count().parts()
        );
        conn.close(0u32.into(), b"");
        joiner.close().await;
    }
    served.stop().await;
}

/// Relay arrivals and direct handshakes are counted together: two of each
/// reach a count of four, which the two relay arrivals alone do not. The
/// direct dials are a non-member's, which the admission hook refuses.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_arrivals_and_direct_handshakes_are_counted_together() {
    // 1: the coordinator's own connection. 2: one relay arrival.
    let served = Replacing::start(QUICK).await;
    let _arrived = arrive(&served.rig, 1).await;
    served.past_the_first_gap(&QUICK).await;
    assert_eq!(served.binds(), 1, "replaced below the count");
    // 3 and 4: two direct handshakes.
    dial_directly(&served, 2).await;
    assert!(
        served.has_bound(2).await,
        "the direct handshakes were not counted with the relay arrivals"
    );
    served.stop().await;
}

/// Handshakes by relay under other keys than their relay connection's are
/// arrivals too: two of them, over one relay connection of a member, reach a
/// count of four with that connection and the coordinator's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn handshakes_under_other_keys_over_one_relay_connection_are_counted() {
    // 1: the coordinator's own connection. 2: the member's.
    let served = Replacing::start(QUICK).await;
    let carrier = Carrier::start(&served.rig, MEMBER_SEED, &served.rig.token).await;
    served.past_the_first_gap(&QUICK).await;
    assert_eq!(served.binds(), 1, "replaced below the count");
    // 3 and 4: two handshakes that finish, each under a key of its own, and
    // that the hook refuses.
    for seed in [0x78, 0x79] {
        let ended = dial_at(secret(seed), carrier.at).await;
        assert!(
            ended.contains(REFUSED_BY_THE_HOOK),
            "rig: the dial reached the hook: {ended}"
        );
    }
    assert!(
        served.has_bound(2).await,
        "the handshakes under other keys were not counted"
    );
    served.stop().await;
}

/// A connection admitted before a replacement counts after it: with three
/// still open and no new one but the new endpoint's own, the count stands at
/// four again, and the next replacement comes at the next gap's end. The
/// line that a replacement waits for the gap is written once for each
/// endpoint, not once for each look at the count. The gap is long enough
/// here for several looks after an endpoint's own connection has come, which
/// takes a few seconds.
#[tokio::test]
async fn connections_open_at_a_replacement_count_for_the_next_one() {
    const SPACED: Policy = Policy {
        after_arrivals: 4,
        min_gap: Duration::from_secs(8),
        own_close_gap: Duration::from_secs(4),
        old_endpoint_out: Duration::from_secs(2),
        on_own_relay: None,
    };
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own. 2 to 4: three that stay open.
    let served = Replacing::start(SPACED).await;
    let _open = arrive(&served.rig, 3).await;
    assert!(served.has_bound(2).await, "not replaced at the count");
    // The old endpoint's own connection has ended (one less), the new
    // endpoint's has come (one more): four.
    assert!(
        served.has_bound(3).await,
        "the connections that stayed open were not counted again"
    );
    let binds = served.binds();
    let waits = journal_lines(&captured, "it waits for the gap's end");
    assert!(
        (2..=binds).contains(&waits.len()),
        "{} lines for {binds} endpoints: {waits:?}",
        waits.len()
    );
    served.stop().await;
}

/// A connection that ended before a replacement does not count after it:
/// with two still open and the new endpoint's own, the count is three, and
/// no second replacement comes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_connection_that_ended_before_a_replacement_does_not_count_after_it() {
    // 1: the coordinator's own. 2 to 4: three, of which one ends at once.
    let served = Replacing::start(QUICK).await;
    let mut open = arrive(&served.rig, 3).await;
    drop(open.pop());
    let arrivals = served.rig.gate.arrivals();
    until("rig: the relay reported the end", || arrivals.ended() >= 1).await;
    assert!(served.has_bound(2).await, "not replaced at the count");
    tokio::time::sleep(QUICK.min_gap + Duration::from_secs(3)).await;
    assert_eq!(served.binds(), 2, "a connection that had ended was counted");
    served.stop().await;
}

/// The old endpoint is out of the relay before the new one binds: a relay
/// client that the coordinator has answered is told that the coordinator's
/// endpoint is gone. The relay says so only when the last connection under
/// that id leaves; had the new endpoint joined first, the old one would
/// leave unsaid.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replacement_takes_the_old_endpoint_out_of_the_relay_first() {
    let coordinator = secret(COORD_SEED).public();
    // 1: the coordinator's own. 2 and 3: two that stay open.
    let served = Replacing::start(QUICK).await;
    let _open = arrive(&served.rig, 2).await;
    // 4: the member's newest relay connection, the one the relay delivers
    // to. It sends a dial's first flight, which the coordinator answers.
    let flight = first_flights(1).await.remove(0);
    let (mut from_relay, mut to_relay) =
        login(&served.rig.url, MEMBER_SEED, Some(&served.rig.token))
            .await
            .expect("rig: the relay admits the member")
            .split();
    for datagram in &flight {
        to_relay
            .send(ClientToRelayMsg::Datagrams {
                dst_endpoint_id: coordinator,
                datagrams: Datagrams::from(datagram.as_slice()),
            })
            .await
            .expect("rig: the relay takes the datagram");
    }
    // `Some(answered)` once the relay says that the coordinator is gone.
    let told = tokio::time::timeout(PATIENCE, async {
        let mut answered = false;
        while let Some(Ok(msg)) = from_relay.next().await {
            match msg {
                RelayToClientMsg::Datagrams { .. } => answered = true,
                RelayToClientMsg::EndpointGone(gone) if gone == coordinator => {
                    return Some(answered);
                }
                _ => {}
            }
        }
        None
    })
    .await;
    assert!(
        matches!(told, Ok(Some(true))),
        "the relay did not say that the coordinator's old endpoint is gone: {told:?}"
    );
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    served.stop().await;
}

/// A connection under the coordinator's id whose end never comes holds the
/// bind for the two waits and no longer: the new endpoint binds, and one
/// line says that the relay still held a connection.
#[tokio::test]
async fn a_connection_whose_end_never_comes_holds_the_bind_for_two_waits_only() {
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own.
    let served = Replacing::start(QUICK).await;
    // One more under its key, that the gate admitted and the relay does not know.
    assert!(matches!(
        served.rig.gate.on_connect(&own_request()).await,
        Access::Allow
    ));
    // 2 to 4.
    let _arrived = arrive(&served.rig, 3).await;
    let old = served.current();
    until("rig: the old endpoint closed", || old.is_closed()).await;
    let closed = Instant::now();
    assert!(
        comes(|| served.binds() >= 2).await,
        "no new endpoint was bound"
    );
    let waited = closed.elapsed();
    let both = 2 * QUICK.old_endpoint_out;
    assert!(
        waited + Duration::from_millis(500) >= both && waited <= both + Duration::from_secs(3),
        "the bind came {waited:?} after the close"
    );
    let held = journal_lines(
        &captured,
        "the relay still holds a connection of the coordinator's old endpoint",
    );
    assert_eq!(held.len(), 1, "{held:?}");
    served.stop().await;
}

/// A second relay connection under the coordinator's key outlives the
/// endpoint's close. After the first wait the relay is asked to drop it, it
/// goes, and the new endpoint binds with nothing held.
#[tokio::test]
async fn a_stale_connection_of_the_coordinator_is_dropped_before_the_bind() {
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own.
    let served = Replacing::start(QUICK).await;
    // A second connection under its key, which no endpoint closes.
    let (mut from_relay, _to_relay) = login(&served.rig.url, COORD_SEED, None)
        .await
        .expect("rig: the relay admits its coordinator's key")
        .split();
    let arrivals = served.rig.gate.arrivals();
    until("rig: both are open", || {
        arrivals.own_coordinator_open() >= 2
    })
    .await;
    // 2 to 4.
    let _arrived = arrive(&served.rig, 3).await;
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    let dropped = tokio::time::timeout(PATIENCE, async {
        while let Some(Ok(_)) = from_relay.next().await {}
    })
    .await;
    assert!(
        dropped.is_ok(),
        "the relay did not drop the stale connection"
    );
    let held = journal_lines(
        &captured,
        "the relay still holds a connection of the coordinator's old endpoint",
    );
    assert!(held.is_empty(), "{held:?}");
    served.stop().await;
}

/// A second relay connection under the coordinator's key comes back each time
/// it is dropped, as the relay connection of an endpoint does whose close has
/// not ended. Its short absence is not taken for its end: the new endpoint
/// binds after both waits, and the line says that the relay still held one.
#[tokio::test]
async fn a_stale_connection_that_comes_back_is_not_taken_for_gone() {
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own.
    let served = Replacing::start(QUICK).await;
    // A second connection under its key.
    let url = served.rig.url.clone();
    let comes_back = tokio::spawn(async move {
        while let Some(client) = login(&url, COORD_SEED, None).await {
            let (mut from_relay, _to_relay) = client.split();
            while let Some(Ok(_)) = from_relay.next().await {}
        }
    });
    let arrivals = served.rig.gate.arrivals();
    until("rig: both are open", || {
        arrivals.own_coordinator_open() >= 2
    })
    .await;
    // 2 to 4.
    let _arrived = arrive(&served.rig, 3).await;
    assert!(
        comes(|| served.binds() >= 2).await,
        "no new endpoint was bound"
    );
    let held = journal_lines(
        &captured,
        "the relay still holds a connection of the coordinator's old endpoint",
    );
    assert_eq!(held.len(), 1, "{held:?}");
    comes_back.abort();
    served.stop().await;
}

/// Relay connections that end while the new endpoint's bind keeps failing do
/// not count for that endpoint: they were gone when it was bound.
#[tokio::test]
async fn connections_that_end_while_the_bind_fails_do_not_count_for_the_next_one() {
    // 1: the coordinator's own. 2 to 4.
    let served = Replacing::start(QUICK).await;
    served.failing.store(usize::MAX, Ordering::SeqCst);
    let open = arrive(&served.rig, 3).await;
    until("rig: a bind was tried and failed", || {
        served.tried.lock().expect("tried lock").len() >= 2
    })
    .await;
    drop(open);
    let arrivals = served.rig.gate.arrivals();
    until("rig: all four connections ended", || arrivals.ended() >= 4).await;
    served.failing.store(0, Ordering::SeqCst);
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    // The new endpoint's own connection is the only one that counts.
    tokio::time::sleep(QUICK.min_gap + Duration::from_secs(2)).await;
    assert_eq!(served.binds(), 2, "the ended connections were counted");
    served.stop().await;
}

/// A replacement keeps the slots and what they hold: the list's epoch, a
/// member that came in with it, and the refusal of a device it revoked.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replacement_keeps_the_slots_and_the_revocations() {
    // 1: the coordinator's own.
    let served = Replacing::start(QUICK).await;
    let rig = &served.rig;
    // Epoch 2: the joiner comes in and the member's device is revoked.
    install(
        rig,
        &snapshot_bytes(&rig.root, 2, &members2(), &[MEMBER_DEV]),
    );
    assert!(
        login(&rig.url, MEMBER_SEED, Some(&rig.token))
            .await
            .is_none(),
        "rig: the revoked device is refused before the replacement"
    );
    // 2: the joiner's seat.
    let joiner = seat_of(rig, JOINER_SEED, &rig.token).await;
    assert_eq!(
        fetch_by_relay(rig, &joiner, &rig.root).await,
        Ok(2),
        "rig: the first endpoint serves the joiner"
    );
    // 3 and 4: two direct handshakes.
    dial_directly(&served, 2).await;
    assert!(served.has_bound(2).await, "not replaced at the count");

    assert_eq!(rig.slot_epoch(), 2, "the slot's list");
    assert!(
        served_by_relay(rig, &joiner, 2).await,
        "the new endpoint does not serve the joiner"
    );
    assert_the_member_is_refused(&served).await;
    served.stop().await;
}

/// All endpoints share one count of live connections per source address. A
/// replacement gives back the place of each connection it closes, so the
/// same address gets in at the new endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replacement_gives_back_the_places_per_source_address() {
    let cap = SourceCap::new(1);
    // 1: the coordinator's own.
    let served = Replacing::start_capped(QUICK, cap.clone()).await;
    // 2: the member's direct handshake; its connection stays.
    let dialer = direct_dialer(secret(MEMBER_SEED)).await;
    let _first = stays_at(&dialer, &served)
        .await
        .expect("rig: the member gets in");
    assert_eq!(cap.live_sources(), 1, "rig: the connection holds a place");
    let second = direct_dialer(secret(MEMBER_SEED)).await;
    assert!(
        stays_at(&second, &served).await.is_none(),
        "rig: the address has no second place"
    );
    second.close().await;
    // 3 and 4: two relay connections that dial nobody.
    let open = arrive(&served.rig, 2).await;
    assert!(served.has_bound(2).await, "not replaced at the count");
    // Gone, so that they do not bring the next replacement.
    drop(open);
    assert!(
        stays_at(&dialer, &served).await.is_some(),
        "the address did not get in at the new endpoint: {} sources hold a place",
        cap.live_sources()
    );
    dialer.close().await;
    served.stop().await;
}

/// A revocation that comes while no endpoint is bound, between the old one's
/// close and the new one's bind, holds at the new one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_revocation_while_no_endpoint_is_bound_holds_at_the_next_one() {
    // 1: the coordinator's own. 2 to 4.
    let served = Replacing::start(QUICK).await;
    served.failing.store(usize::MAX, Ordering::SeqCst);
    let open = arrive(&served.rig, 3).await;
    until("rig: a bind was tried and failed", || {
        served.tried.lock().expect("tried lock").len() >= 2
    })
    .await;
    // Gone, so that they do not bring the next replacement.
    drop(open);
    let arrivals = served.rig.gate.arrivals();
    until("rig: all four connections ended", || arrivals.ended() >= 4).await;
    install(
        &served.rig,
        &snapshot_bytes(&served.rig.root, 2, &members2(), &[MEMBER_DEV]),
    );
    assert_eq!(served.binds(), 1, "rig: no new endpoint is bound yet");
    served.failing.store(0, Ordering::SeqCst);
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    assert_the_member_is_refused(&served).await;
    served.stop().await;
}

/// A revocation that comes after a replacement holds at the new endpoint,
/// also for a device that this endpoint has let in and whose relay connection
/// is older than it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_revocation_after_a_replacement_holds_at_the_new_endpoint() {
    // 1: the coordinator's own. 2: the member's, which stays.
    let served = Replacing::start(QUICK).await;
    let rig = &served.rig;
    let member = relay_member(&rig.url, secret(MEMBER_SEED), &rig.token).await;
    let coordinator = secret(COORD_SEED).public();
    assert!(
        let_in(&member, coordinator, &rig.url).await,
        "rig: the first endpoint lets the member in"
    );
    // 3 and 4: two direct handshakes.
    dial_directly(&served, 2).await;
    assert!(served.has_bound(2).await, "not replaced at the count");
    tokio::time::timeout(PATIENCE, async {
        while !let_in(&member, coordinator, &rig.url).await {}
    })
    .await
    .expect("rig: the new endpoint lets the member in");

    install(
        rig,
        &snapshot_bytes(&rig.root, 2, &members2(), &[MEMBER_DEV]),
    );
    assert!(
        !let_in(&member, coordinator, &rig.url).await,
        "the new endpoint let the revoked device in over its older relay connection"
    );
    assert_the_member_is_refused(&served).await;
    member.close().await;
    served.stop().await;
}

/// After a replacement no handshake place is held. Four half flights hold an
/// endpoint's whole share of the coordinator's places, so a whole flight from
/// it goes unanswered; the next endpoint answers one at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replacement_frees_every_handshake_place() {
    const SLOW: Policy = Policy {
        after_arrivals: 4,
        min_gap: Duration::from_secs(8),
        own_close_gap: Duration::from_secs(4),
        old_endpoint_out: Duration::from_secs(2),
        on_own_relay: None,
    };
    // 1: the coordinator's own. 2 and 3: two that stay open.
    let served = Replacing::start(SLOW).await;
    let _open = arrive(&served.rig, 2).await;
    // 4: the member's newest relay connection.
    let flights = first_flights(6).await;
    let mut login = Login::open(&served.rig.url, MEMBER_SEED, &served.rig.token).await;
    for flight in &flights[..4] {
        login.send(&flight[1]).await;
    }
    let _ = login.answers().await;
    for datagram in &flights[4] {
        login.send(datagram).await;
    }
    assert_eq!(
        login.answers().await,
        0,
        "rig: four halves fill the endpoint's share"
    );
    assert_eq!(served.binds(), 1, "rig: the share was filled on the first");

    assert!(served.has_bound(2).await, "not replaced at the count");
    let before = login.answered.load(Ordering::Relaxed);
    for datagram in &flights[5] {
        login.send(datagram).await;
    }
    assert!(
        comes(|| login.answered.load(Ordering::Relaxed) > before).await,
        "the new endpoint did not answer the flight"
    );
    served.stop().await;
}

/// A new endpoint that does not bind is tried again until it does: after one
/// second, then after two, each failure with a line that numbers it.
#[tokio::test]
async fn a_new_endpoint_that_does_not_bind_is_tried_again() {
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own. 2 to 4.
    let served = Replacing::start(QUICK).await;
    served.failing.store(2, Ordering::SeqCst);
    let _arrived = arrive(&served.rig, 3).await;
    assert!(
        served.has_bound(2).await,
        "the bind was not tried until it bound"
    );
    let lines = journal_lines(&captured, "did not bind; trying again");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("count=1"), "{}", lines[0]);
    assert!(lines[1].contains("count=2"), "{}", lines[1]);
    // The first endpoint's bind, then the three tries of the second's.
    let tried = served.tried.lock().expect("tried lock").clone();
    assert_eq!(tried.len(), 4, "{tried:?}");
    let (first, second) = (tried[2] - tried[1], tried[3] - tried[2]);
    assert!(
        first >= Duration::from_secs(1) && second >= Duration::from_secs(2),
        "the pauses were {first:?} and {second:?}"
    );
    served.stop().await;
}

/// A stop ends a replacement that is trying its bind again, in the middle of
/// the pause: after the third failure the pause is four seconds, longer than
/// the stop may take here.
#[tokio::test]
async fn a_stop_ends_a_replacement_between_two_tries_of_its_bind() {
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own. 2 to 4.
    let served = Replacing::start(QUICK).await;
    served.failing.store(usize::MAX, Ordering::SeqCst);
    let _arrived = arrive(&served.rig, 3).await;
    until("rig: the third try failed", || {
        journal_lines(&captured, "did not bind; trying again").len() >= 3
    })
    .await;
    let stopped = tokio::time::timeout(Duration::from_secs(2), served.stop()).await;
    assert!(stopped.is_ok(), "the stop did not end the replacement");
}

/// A stop ends a replacement whose bind does not return.
#[tokio::test]
async fn a_stop_ends_a_replacement_in_the_middle_of_its_bind() {
    // 1: the coordinator's own. 2 to 4.
    let served = Replacing::start(QUICK).await;
    served.hanging.store(true, Ordering::SeqCst);
    let _arrived = arrive(&served.rig, 3).await;
    until("rig: the second bind was tried", || {
        served.tried.lock().expect("tried lock").len() >= 2
    })
    .await;
    assert_eq!(served.binds(), 1, "rig: the bind does not return");
    let stopped = tokio::time::timeout(Duration::from_secs(2), served.stop()).await;
    assert!(stopped.is_ok(), "the stop did not end the replacement");
}

/// A stop ends a replacement that waits for the old endpoint to be out.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_ends_a_replacement_that_waits_for_the_old_endpoint() {
    const PATIENT: Policy = Policy {
        after_arrivals: 4,
        min_gap: Duration::from_secs(4),
        own_close_gap: Duration::from_secs(4),
        old_endpoint_out: Duration::from_secs(120),
        on_own_relay: None,
    };
    // 1: the coordinator's own, and one more under its key whose end never comes.
    // 2 to 4.
    let served = Replacing::start(PATIENT).await;
    assert!(matches!(
        served.rig.gate.on_connect(&own_request()).await,
        Access::Allow
    ));
    let _arrived = arrive(&served.rig, 3).await;
    let old = served.current();
    until("rig: the old endpoint closed", || old.is_closed()).await;
    assert_eq!(served.binds(), 1, "rig: the replacement waits");
    let stopped = tokio::time::timeout(Duration::from_secs(5), served.stop()).await;
    assert!(stopped.is_ok(), "the stop did not end the wait");
}

/// A hosted gate with no relay around it, for the start check.
fn lone_gate() -> Arc<MeshAccessControl> {
    let events = Arc::new(EventLog::new(None));
    let registry = Arc::new(SlotRegistry::new(
        VerifierPolicy::AllowDevSoftware,
        120,
        86_400,
        events.clone(),
    ));
    Arc::new(MeshAccessControl::with_entitlement(
        events,
        registry,
        vec![issuer().public_sec1()],
        120,
        id(COORD_SEED),
    ))
}

const NOT_ON_IT: &str = "has not reached this box's relay";
const ON_IT: &str = "has reached this box's relay";
/// The end of the error line: it names both things to check.
const BOTH_CAUSES: &str = "names this box's own relay and that the relay answers there";
const WITHIN: Duration = Duration::from_secs(30);
const REPEAT: Duration = Duration::from_secs(300);
const CHECK: Option<OnOwnRelay> = Some(OnOwnRelay {
    within: WITHIN,
    repeat: REPEAT,
});

/// A coordinator that does not reach the box's own relay is said so after
/// the bound and again at each repeat, and agora goes on: the check ends
/// only when the gate admits the coordinator, with one line that it has.
#[tokio::test(start_paused = true)]
async fn a_coordinator_off_its_own_relay_is_said_and_agora_goes_on() {
    let captured = Captured::default();
    let _guard = captured.install();
    let gate = lone_gate();
    let check = tokio::spawn(replace::report_until_on_own_relay(
        gate.clone(),
        CHECK,
        0,
        CancellationToken::new(),
    ));
    let said = |what: &str| journal_lines(&captured, what).len();
    tokio::time::sleep(WITHIN - Duration::from_secs(2)).await;
    assert_eq!(said(NOT_ON_IT), 0, "said before the bound");
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(said(NOT_ON_IT), 1, "not said at the bound");
    assert_eq!(said(BOTH_CAUSES), 1, "the line does not name both causes");
    tokio::time::sleep(REPEAT).await;
    assert_eq!(said(NOT_ON_IT), 2, "not said again");
    assert!(!check.is_finished(), "the check gave up");

    assert!(matches!(
        gate.on_connect(&own_request()).await,
        Access::Allow
    ));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!((said(NOT_ON_IT), said(ON_IT)), (2, 1));
    assert!(check.is_finished(), "the check went on");
}

/// A coordinator that reaches its relay within the bound is not written
/// about at all.
#[tokio::test(start_paused = true)]
async fn a_coordinator_on_its_own_relay_in_time_writes_no_line() {
    let captured = Captured::default();
    let _guard = captured.install();
    let gate = lone_gate();
    let check = tokio::spawn(replace::report_until_on_own_relay(
        gate.clone(),
        CHECK,
        0,
        CancellationToken::new(),
    ));
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!check.is_finished(), "the check ended before the admission");
    assert!(matches!(
        gate.on_connect(&own_request()).await,
        Access::Allow
    ));
    tokio::time::sleep(WITHIN + REPEAT).await;
    assert!(check.is_finished(), "the check went on");
    let lines = journal_lines(&captured, "this box's relay");
    assert!(lines.is_empty(), "{lines:?}");
}

/// With no relay named, the coordinator is on none: nothing is checked and
/// nothing is written.
#[tokio::test(start_paused = true)]
async fn with_no_relay_named_nothing_is_checked() {
    let captured = Captured::default();
    let _guard = captured.install();
    let check = tokio::spawn(replace::report_until_on_own_relay(
        lone_gate(),
        None,
        0,
        CancellationToken::new(),
    ));
    tokio::time::sleep(WITHIN + REPEAT).await;
    assert!(check.is_finished(), "the check went on");
    let lines = journal_lines(&captured, "this box's relay");
    assert!(lines.is_empty(), "{lines:?}");
}

/// An admission that an earlier endpoint got does not count for a later one:
/// the check is told the total from before its endpoint's bind, and only an
/// admission past that ends it.
#[tokio::test(start_paused = true)]
async fn an_earlier_endpoints_admission_does_not_count_for_a_later_one() {
    let captured = Captured::default();
    let _guard = captured.install();
    let gate = lone_gate();
    // The earlier endpoint's.
    assert!(matches!(
        gate.on_connect(&own_request()).await,
        Access::Allow
    ));
    let before = gate.arrivals().own_coordinator_admitted();
    let check = tokio::spawn(replace::report_until_on_own_relay(
        gate.clone(),
        CHECK,
        before,
        CancellationToken::new(),
    ));
    let said = |what: &str| journal_lines(&captured, what).len();
    tokio::time::sleep(WITHIN + Duration::from_secs(2)).await;
    assert_eq!(said(NOT_ON_IT), 1, "the earlier admission was counted");
    assert!(!check.is_finished(), "the check ended on it");

    assert!(matches!(
        gate.on_connect(&own_request()).await,
        Access::Allow
    ));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!((said(NOT_ON_IT), said(ON_IT)), (1, 1));
    assert!(check.is_finished(), "the check went on");
}

/// More than an endpoint's own relay connection takes in this rig.
const ON_RELAY_WITHIN: Duration = Duration::from_secs(8);

/// Replaced after four arrivals, at most every four seconds, each endpoint
/// checked to be on the relay within [`ON_RELAY_WITHIN`].
const CHECKED: Policy = Policy {
    after_arrivals: 4,
    min_gap: Duration::from_secs(4),
    own_close_gap: Duration::from_secs(4),
    old_endpoint_out: Duration::from_secs(2),
    on_own_relay: Some(OnOwnRelay {
        within: ON_RELAY_WITHIN,
        repeat: Duration::from_secs(300),
    }),
};

/// An endpoint that a replacement binds off the relay is said so, though the
/// endpoint before it was admitted: the first one gets no line.
#[tokio::test]
async fn a_replacement_bound_off_the_relay_is_said() {
    let captured = Captured::default();
    let _guard = captured.install();
    let said = || journal_lines(&captured, NOT_ON_IT).len();
    // 1: the coordinator's own, on the relay. 2 to 4.
    let served = Replacing::start(CHECKED).await;
    served.off_relay.store(true, Ordering::SeqCst);
    let _arrived = arrive(&served.rig, 3).await;
    assert!(
        comes(|| served.binds() >= 2).await,
        "not replaced at the count"
    );
    assert_eq!(said(), 0, "said of the first endpoint, or before the bound");
    assert!(
        comes(|| said() >= 1).await,
        "an endpoint off the relay was not said"
    );
    served.stop().await;
}

/// An ordinary replacement writes no line about the relay, also when the new
/// endpoint's own connection is admitted before its bind returns. One of the
/// arrivals ends first, so that the second endpoint stays past the bound.
#[tokio::test]
async fn an_ordinary_replacement_writes_no_line_about_the_relay() {
    let captured = Captured::default();
    let _guard = captured.install();
    // 1: the coordinator's own. 2 to 4: three, of which one ends at once.
    let served = Replacing::start(CHECKED).await;
    served.settled.store(true, Ordering::SeqCst);
    let mut open = arrive(&served.rig, 3).await;
    drop(open.pop());
    let arrivals = served.rig.gate.arrivals();
    until("rig: the relay reported the end", || arrivals.ended() >= 1).await;
    assert!(served.has_bound(2).await, "not replaced at the count");
    tokio::time::sleep(ON_RELAY_WITHIN + Duration::from_secs(2)).await;
    assert_eq!(served.binds(), 2, "rig: the second endpoint stays");
    let lines = journal_lines(&captured, "this box's relay");
    assert!(lines.is_empty(), "{lines:?}");
    let lines = journal_lines(&captured, CLOSED_BY_ITSELF);
    assert!(lines.is_empty(), "{lines:?}");
    served.stop().await;
}

/// The error line for an endpoint that closed though nobody asked for it.
const CLOSED_BY_ITSELF: &str = "the coordinator's endpoint closed by itself";

/// No replacement is ever due: what comes is for an endpoint that closed by
/// itself, `own_close_gap` after the last bind at the soonest.
const fn never_due(own_close_gap: Duration) -> Policy {
    Policy {
        after_arrivals: u64::MAX,
        min_gap: Duration::from_secs(4),
        own_close_gap,
        old_endpoint_out: Duration::from_secs(2),
        on_own_relay: None,
    }
}

/// The endpoint closes though nobody asked for it. A new one is bound and serves
/// the member, whose relay connection and list stayed, and one error line says so
/// that names no machine and no address.
#[tokio::test]
async fn an_endpoint_that_closes_by_itself_is_replaced_and_the_relay_goes_on() {
    let captured = Captured::default();
    let _guard = captured.install();
    let served = Replacing::start(never_due(Duration::from_secs(1))).await;
    let rig = &served.rig;
    install(rig, &rig.snap2());
    let joiner = seat_of(rig, JOINER_SEED, &rig.token).await;
    assert_eq!(
        fetch_by_relay(rig, &joiner, &rig.root).await,
        Ok(2),
        "rig: the first endpoint serves the member"
    );
    let arrivals = rig.gate.arrivals();
    let (admitted, ended) = (arrivals.admitted(), arrivals.ended());

    served.current().close().await;
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    // The coordinator's own relay connection went and came back, and no other.
    assert_eq!(
        (arrivals.admitted() - admitted, arrivals.ended() - ended),
        (1, 1),
        "a machine's relay connection did not stay"
    );
    assert_eq!(rig.slot_epoch(), 2, "the slot's list");
    assert!(
        served_by_relay(rig, &joiner, 2).await,
        "the new endpoint does not serve the member"
    );
    let lines = journal_lines(&captured, CLOSED_BY_ITSELF);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(" ERROR "), "{lines:?}");
    assert!(!lines[0].contains("127.0.0.1"), "{lines:?}");
    crate::assert_names_none(&lines, &[&id(COORD_SEED), &id(JOINER_SEED)]);
    served.stop().await;
}

/// Endpoints that close as soon as they are bound do not make a tight loop: the
/// next bind waits for the gap after the last one. One that lived longer is
/// replaced without that wait.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn endpoints_that_close_at_once_are_bound_again_at_most_once_in_the_gap() {
    const GAP: Duration = Duration::from_secs(6);
    let served = Replacing::start(never_due(GAP)).await;
    for n in 2..=3 {
        served.current().close().await;
        assert!(served.has_bound(n).await, "no endpoint {n}");
    }
    let tried = served.tried.lock().expect("tried lock").clone();
    for pair in tried.windows(2) {
        assert!(pair[1] - pair[0] >= GAP, "bound again too soon: {tried:?}");
    }
    tokio::time::sleep_until(tried[2] + GAP + Duration::from_secs(1)).await;
    let closed = Instant::now();
    served.current().close().await;
    assert!(served.has_bound(4).await, "no endpoint 4");
    let tried = served.tried.lock().expect("tried lock").clone();
    assert!(
        tried[3] - closed < GAP,
        "it waited for a gap that had passed"
    );
    served.stop().await;
}

/// A stop ends the wait for that gap.
#[tokio::test]
async fn a_stop_ends_the_wait_after_an_endpoint_that_closed_by_itself() {
    let captured = Captured::default();
    let _guard = captured.install();
    let served = Replacing::start(never_due(Duration::from_secs(600))).await;
    served.current().close().await;
    until("rig: the close was seen", || {
        !journal_lines(&captured, CLOSED_BY_ITSELF).is_empty()
    })
    .await;
    let tried = served.tried.clone();
    let stopped = tokio::time::timeout(Duration::from_secs(5), served.stop()).await;
    assert!(stopped.is_ok(), "the stop did not end the wait");
    assert_eq!(tried.lock().expect("tried lock").len(), 1, "bound again");
}

/// A stop is no close of the endpoint's own: no line, and no new endpoint.
#[tokio::test]
async fn a_stop_binds_no_new_endpoint_and_says_nothing_of_a_close() {
    let captured = Captured::default();
    let _guard = captured.install();
    let served = Replacing::start(never_due(Duration::ZERO)).await;
    let tried = served.tried.clone();
    served.stop().await;
    let lines = journal_lines(&captured, CLOSED_BY_ITSELF);
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(tried.lock().expect("tried lock").len(), 1, "bound again");
}

/// The count begins anew after an endpoint that closed by itself, as after any
/// other: connections that had ended do not bring the next replacement.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn arrivals_before_an_endpoints_own_close_do_not_count_for_the_next_one() {
    // 1: the coordinator's own. 2 and 3: two that end.
    let served = Replacing::start(QUICK).await;
    drop(arrive(&served.rig, 2).await);
    let arrivals = served.rig.gate.arrivals();
    until("rig: the relay reported both ends", || {
        arrivals.ended() >= 2
    })
    .await;
    served.current().close().await;
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    // One more machine: with the three from before the close it would be the fourth.
    // The coordinator's own connection comes again under its key, a 64th only.
    let _fourth = Login::open(&served.rig.url, MEMBER_SEED, &served.rig.token).await;
    tokio::time::sleep(QUICK.min_gap + Duration::from_secs(3)).await;
    assert_eq!(served.binds(), 2, "the ended connections were counted");
    served.stop().await;
}

/// Sessions that end with an endpoint that closed by itself do not keep their machine
/// out: one that had eight, and eight closed ones before them, gets eight at the new
/// endpoint.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_gets_in_again_after_an_endpoint_that_closed_with_its_sessions() {
    let served = Replacing::start(never_due(Duration::from_secs(1))).await;
    let rig = &served.rig;
    let member = relay_member(&rig.url, secret(MEMBER_SEED), &rig.token).await;
    let at = iroh::EndpointAddr::new(secret(COORD_SEED).public())
        .with_relay_url(rig.url.parse().expect("relay url"));
    let asks = async |conn: &Connection| -> bool {
        let answered = async {
            let (mut send, mut recv) = conn.open_bi().await.ok()?;
            let request = crate::fetch(&rig.root.root_public_sec1(), 1);
            proxenos_mesh::coord::write_frame(&mut send, &request)
                .await
                .ok()?;
            proxenos_mesh::coord::read_frame::<_, proxenos_mesh::coord::CoordResponse>(&mut recv)
                .await
                .ok()
        };
        let answered = tokio::time::timeout(DIAL_BOUND, answered).await;
        answered.is_ok_and(|answer| answer.is_some())
    };
    let session = async || -> Connection {
        tokio::time::timeout(2 * PATIENCE, async {
            loop {
                let dial = tokio::time::timeout(DIAL_BOUND, member.connect(at.clone(), COORD_ALPN));
                if let Ok(Ok(conn)) = dial.await
                    && asks(&conn).await
                {
                    return conn;
                }
            }
        })
        .await
        .expect("the machine gets no session")
    };
    // The second eight close the first, the oldest one each time.
    let mut open = Vec::new();
    for _ in 0..16 {
        open.push(session().await);
    }
    served.current().close().await;
    assert!(served.has_bound(2).await, "no new endpoint was bound");
    // Eight again: what the first sixteen left keeps none of them out.
    for _ in 0..8 {
        open.push(session().await);
    }
    member.close().await;
    served.stop().await;
}
