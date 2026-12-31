// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! **agora** — the Proxenos base coordinator (byzantion/2.1, ADR 0010): the
//! embedded mesh relay, membership distribution over the frozen
//! `SignedSnapshot` format, and the advisory NodeAddr directory, ONE
//! component with roles config-toggled.
//!
//! Distribution + naming, NEVER enforcement and NEVER a signer: agora holds
//! no root key and no device keys (only its own deployment-injected
//! transport key), verifies ingest against its pinned anchor as hygiene —
//! consumers ALWAYS re-verify against their own pinned root under their own
//! explicit policy (H9). The relay half and the coordinator half share ONE
//! verified `Arc<RwLock<AuthorizedSet>>` install gate
//! (`store::AgoraState::install`), in lockstep by construction.
//!
//! **Zero-Data-Retention**: received membership/directory state is RAM-only —
//! this crate has NO persistence API. Boot state is the read-only,
//! deployment-authored snapshot file, a SIGHUP-only intake (the service
//! never authors it, never polls it); steady-state freshness rides the
//! coordination channels (publish, push-notify, member polls, bidirectional
//! reconciliation). Restart ⇒ deny-all until the deploy channel re-feeds.
//!
//! Since byzantion/5.4 (ADR 0020) the coordinator serving half is the
//! SHARED `proxenos_mesh::coord_server` implementation — composed here by
//! the standalone binary AND by the daemon supervisor (`serve_coordinator`,
//! the embedded coordinator). The RELAY half stays here permanently
//! (minimal blast radius: the public box runs a component with no
//! credentials, no sandboxes, no capability engine). Coordinator-only mode
//! (`[relay]` absent, `[coordinator]` present) is the formalized LAN-only
//! membership-distribution answer.
//!
//! EMPTY under default features — everything is behind the `mesh` feature
//! (the proxenos-mesh idiom), so the default `--workspace` gate grows no
//! iroh/iroh-relay dependency.
// (Crate docs are unconditional while every item is mesh-gated: keep item
// mentions plain backticks, never intra-doc links — the default-gate `cargo
// doc -D warnings` documents the EMPTY crate and a link would break it.)

#[cfg(feature = "mesh")]
pub mod access;
#[cfg(feature = "mesh")]
pub mod arrivals;
#[cfg(feature = "mesh")]
pub mod boot;
#[cfg(feature = "mesh")]
pub mod cert;
#[cfg(feature = "mesh")]
pub mod clock;
#[cfg(feature = "mesh")]
pub mod config;
#[cfg(feature = "mesh")]
pub mod coord;
#[cfg(feature = "mesh")]
pub mod door;
#[cfg(feature = "mesh")]
pub mod events;
#[cfg(feature = "mesh")]
pub mod logging;
#[cfg(feature = "mesh")]
mod passes;
#[cfg(feature = "mesh")]
pub mod relay;
#[cfg(feature = "mesh")]
pub mod replace;
#[cfg(feature = "mesh")]
mod sessions;
#[cfg(feature = "mesh")]
pub mod slots;
#[cfg(feature = "mesh")]
pub mod store;
#[cfg(feature = "mesh")]
mod waiting;

#[cfg(feature = "mesh")]
pub use access::MeshAccessControl;
#[cfg(feature = "mesh")]
pub use config::Config;
#[cfg(feature = "mesh")]
pub use store::{AgoraState, FetchOutcome, IngestSource, InstallOutcome};

#[cfg(feature = "mesh")]
mod run_loop {
    use std::sync::{Arc, RwLock};
    use std::time::Duration;

    use proxenos_ipc::MembershipView;
    use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
    use proxenos_types::hex;
    use tokio_util::sync::CancellationToken;

    use crate::access::MeshAccessControl;
    use crate::config::Config;
    use crate::events::EventLog;
    use crate::slots::SlotRegistry;
    use crate::store::{AgoraState, IngestSource, InstallOutcome};

    /// Bring agora up from a parsed config and serve until it is stopped.
    ///
    /// Startup is the hard verification gate: the pinned root key and a
    /// VERIFYING boot snapshot are required before anything binds (never an
    /// open relay/coordinator; there is no installed state to fall back on
    /// yet). The run loop: SIGHUP re-reads the boot file through the ONE
    /// install gate; every install sweeps both halves; the periodic tick
    /// ALWAYS re-sweeps (the race-closing property — the byzantion/1.1
    /// relay lesson).
    pub async fn run(config: Config) -> anyhow::Result<()> {
        let policy = config.policy();
        if policy == VerifierPolicy::AllowDevSoftware {
            tracing::warn!(
                "agora verifier policy is allow-dev-software: software-custody issuer \
                 chains are accepted (a dev/evidence posture, never production)"
            );
        }
        let root_pub = std::fs::read(&config.root_pub)
            .map_err(|e| anyhow::anyhow!("read root_pub {}: {e}", config.root_pub.display()))?;

        // Hosted multi-tenant mode (byzantion/10.2, ADR 0028) — a guarded fork.
        // The single-mesh path below is byte-identical to pre-10.2.
        if config
            .relay
            .as_ref()
            .is_some_and(|r| r.entitlement.is_some())
        {
            if config.coordinator.is_none() {
                anyhow::bail!(
                    "[relay.entitlement] requires [coordinator]: slots are filled ONLY via \
                     coordinator publish — a gate with no fill channel strands every slot empty"
                );
            }
            // Also checked at load; here too, so a `Config` built any
            // other way is refused before anything binds.
            config.refuse_a_door_at_port_0()?;
            config.refuse_a_second_hosted_relay_address()?;
            return run_hosted(config, policy, root_pub).await;
        }
        if config.transport.is_some() {
            anyhow::bail!(
                "[transport] applies to the hosted relay only ([relay.entitlement]): it sets \
                 the per-source cap on that box's coordinator and snapshot door"
            );
        }

        // The ONE shared set both halves gate on, fed only by the ONE
        // install gate in `state`.
        let shared = Arc::new(RwLock::new(AuthorizedSet::default()));
        let state = Arc::new(AgoraState::new(root_pub, policy, shared.clone()));

        // On Unix, SIGHUP before the snapshot is read: a reload sent from here on
        // reaches its arm in the loop below, which reads the file again.
        // Registered after the read, one sent in between would be lost: `main`
        // holds a listener from the clock's wait on, and nothing polls it.
        #[cfg(unix)]
        let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;

        // Boot intake (deploy channel): must verify AND install, or refuse
        // to start.
        let boot_bytes = std::fs::read(&config.boot_snapshot).map_err(|e| {
            anyhow::anyhow!("read boot snapshot {}: {e}", config.boot_snapshot.display())
        })?;
        match state.install(&boot_bytes, IngestSource::Boot) {
            InstallOutcome::Installed { epoch, members, .. } => {
                if members == 0 {
                    // Safe (admits nobody) but almost certainly misconfigured
                    // — or a Production policy over a software-provenance
                    // boot file. Say so.
                    tracing::warn!(
                        boot_snapshot = %config.boot_snapshot.display(),
                        "boot snapshot yields ZERO authorized endpoints — every connection will be refused"
                    );
                }
                tracing::info!(members, epoch, policy = ?policy, "membership boot state loaded");
            }
            InstallOutcome::Invalid { reason } => anyhow::bail!(
                "boot snapshot {} failed verification: {reason}",
                config.boot_snapshot.display()
            ),
            other => anyhow::bail!(
                "boot snapshot {} did not install cleanly: {other:?}",
                config.boot_snapshot.display()
            ),
        }

        if config.relay.is_none() && config.coordinator.is_none() {
            anyhow::bail!("config enables no role: add a [relay] and/or [coordinator] section");
        }

        // The coordinator's key, before the relay serves, as in `run_hosted`:
        // a missing or refused key then ends the start-up with nothing to stop.
        let coordinator = match &config.coordinator {
            Some(section) => Some((
                section,
                proxenos_mesh::load_transport_key(&section.transport_key)?,
            )),
            None => None,
        };

        // On Unix, the other signals before anything binds, as in
        // `run_hosted`: a SIGINT or SIGTERM sent once the relay or the
        // coordinator says it is up reaches its arm in the loop below, not the
        // default disposition, which ends the process. A service manager stops
        // agora with SIGTERM; unheard, the stop after the loop never runs. The
        // interrupt's listener lives as long as the loop, so one sent while
        // another arm runs is kept for the next poll; an arm that blocks, such
        // as a SIGHUP re-read whose file read stalls, holds it until that arm
        // returns. A non-Unix build registers nothing before the bind and
        // makes tokio's ctrl_c() in the loop on each pass.
        #[cfg(unix)]
        let mut interrupt =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
        #[cfg(unix)]
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;

        // The relay half.
        let gate = Arc::new(MeshAccessControl::new(
            shared.clone(),
            config.events_jsonl.clone(),
        ));
        let mut server = match &config.relay {
            Some(section) => {
                let server = crate::relay::spawn(section, gate.clone()).await?;
                crate::relay::log_relay_up(
                    server.http_addr(),
                    server.https_addr(),
                    server.quic_addr(),
                    "; access control ON from first accept",
                );
                Some(server)
            }
            None => None,
        };
        let relay_service = server.as_ref().map(|s| {
            s.relay_service()
                .expect("relay service was configured")
                .clone()
        });

        // The coordinator half.
        let shutdown = CancellationToken::new();
        let sweep_interval = Duration::from_secs(config.sweep_secs.max(1));
        let mut coord_task = None;
        if let Some((section, key)) = coordinator {
            let endpoint_id = key.endpoint_id();
            let transport = match crate::coord::bind_single_mesh(
                &key,
                &section.relay_urls,
                shared.clone(),
                false,
                section.lan_discovery.unwrap_or(true),
            )
            .await
            {
                Ok(transport) => transport,
                // The relay serves already: a client it admitted would
                // outlive this error without its shutdown (owed t9/108).
                Err(e) => return Err(crate::relay::stopped_by(server, e.into()).await),
            };
            tracing::info!(
                coordinator_id = %hex(&endpoint_id),
                epoch = state.epoch(),
                policy = ?policy,
                "agora coordinator up (proxenos/coord/1, ordinary-member admission)"
            );
            coord_task = Some(tokio::spawn(crate::coord::serve(
                state.clone(),
                transport,
                shutdown.child_token(),
            )));
        }

        // The certificate check starts after the last setup step that can
        // fail, so no early return leaves it running.
        if let (Some(section), Some(server)) = (&config.relay, &server) {
            crate::cert::spawn(section, server.https_addr(), shutdown.child_token());
        }
        let mut epoch_rx = state.subscribe();
        let _ = *epoch_rx.borrow_and_update();
        let mut tick = tokio::time::interval(sweep_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut relay_ended = false;
        let mut coord_ended = false;
        loop {
            #[cfg(unix)]
            let hup = hangup.recv();
            #[cfg(not(unix))]
            let hup = std::future::pending::<Option<()>>();
            #[cfg(unix)]
            let int = interrupt.recv();
            #[cfg(not(unix))]
            let int = tokio::signal::ctrl_c();
            #[cfg(unix)]
            let term = terminate.recv();
            #[cfg(not(unix))]
            let term = std::future::pending::<Option<()>>();
            tokio::select! {
                biased;
                res = async { server.as_mut().expect("guarded by is_some").join().await },
                    if server.is_some() =>
                {
                    tracing::error!(?res, "relay server task ended");
                    // Its task is joined: the stop below does not shut it
                    // down again, which would poll the joined task, and
                    // agora ends with an error once the stop has run. Polled
                    // first, so a stop signal ready on the same poll does
                    // not hide a relay that has already ended.
                    server.take();
                    relay_ended = true;
                    break;
                }
                _ = async { coord_task.as_mut().expect("guarded by is_some").await },
                    if coord_task.is_some() =>
                {
                    // Before a stop it ends when its endpoint has closed by
                    // itself, or by a panic. Nothing replaces the endpoint of a
                    // one-mesh relay. Its task is joined, as the relay's above.
                    tracing::error!("the coordinator's task ended on its own");
                    coord_task.take();
                    coord_ended = true;
                    break;
                }
                _ = int => break,
                _ = term => break,
                _ = hup => {
                    // The deploy channel: re-read the read-only boot file
                    // through the ONE install gate. Byte-identical re-reads
                    // are the idempotent AlreadyCurrent arm; failures keep
                    // the installed state (fail closed).
                    match std::fs::read(&config.boot_snapshot) {
                        Ok(bytes) => {
                            // Installed/refused outcomes are logged by the
                            // gate; only the idempotent arm needs a voice.
                            if let InstallOutcome::AlreadyCurrent { epoch } =
                                state.install(&bytes, IngestSource::Boot)
                            {
                                tracing::info!(epoch, "SIGHUP: boot snapshot already current");
                            }
                        }
                        Err(e) => tracing::warn!(
                            error = %e,
                            "boot snapshot re-read failed; keeping installed state"
                        ),
                    }
                }
                res = epoch_rx.changed() => {
                    if res.is_err() { break; }
                    let _ = *epoch_rx.borrow_and_update();
                    // Relay lockstep: sweep immediately on every install
                    // (each coord connection's serve task closes/notifies
                    // on the same watch signal — byzantion/5.4).
                    if let Some(service) = &relay_service {
                        let swept = gate.sweep(service.clients());
                        if swept.iter().any(|(_, found)| *found) {
                            tracing::info!(
                                count = swept.iter().filter(|(_, found)| *found).count(),
                                "install sweep disconnected revoked-live connection(s)"
                            );
                        }
                    }
                }
                _ = tick.tick() => {
                    // The ceiling heal first, so a member it removes is swept
                    // by this tick (release-readiness T8 D2(b)).
                    state.reevaluate(crate::boot::now_unix());
                    // Periodic re-sweep against the installed set — every
                    // tick, never only on change (the admit-vs-register race).
                    if let Some(service) = &relay_service {
                        let swept = gate.sweep(service.clients());
                        if swept.iter().any(|(_, found)| *found) {
                            tracing::info!(
                                count = swept.iter().filter(|(_, found)| *found).count(),
                                "periodic re-sweep disconnected revoked-live connection(s)"
                            );
                        }
                    }
                }
            }
        }

        shutdown.cancel();
        if let Some(task) = coord_task {
            let _ = task.await;
        }
        if let Some(server) = server.take() {
            server.shutdown().await?;
        }
        if relay_ended {
            anyhow::bail!("the relay server task ended on its own; agora stopped");
        }
        if coord_ended {
            anyhow::bail!("the coordinator's task ended on its own; agora stopped");
        }
        Ok(())
    }

    /// Load and validate the pinned issuer public keys — raw 65-byte SEC1
    /// files, plural for rotation and (`future/0057`) for deployment rings.
    ///
    /// Validated HERE, at startup, and loudly, because [`verify_voucher`]
    /// deliberately will not: it SKIPS a pinned key that does not parse, since
    /// the 8-byte `issuer_key_id` is a hint and an 8-byte collision with a
    /// junk pin must never deny a mesh whose real issuer is also pinned. That
    /// is right for verification and wrong for configuration. A malformed pin
    /// — a trailing newline making the file 66 bytes, a 130-character hex
    /// paste where raw bytes belong, a compressed 33-byte key (P24) — is
    /// otherwise silently inert: every seat denied `entitlement: invalid
    /// voucher (unknown_issuer)` while startup logged success. The empty-list
    /// bail's own message, "no voucher could ever verify", describes exactly
    /// the state it failed to catch.
    ///
    /// Each accepted pin logs its `issuer_key_id`, which is the value a
    /// voucher's selector is matched against — the one line that makes an
    /// `unknown_issuer` denial diagnosable without a debugger, and the one
    /// that says which RING this relay belongs to.
    ///
    /// [`verify_voucher`]: proxenos_mesh_cert::verify_voucher
    fn load_issuer_pins(paths: &[std::path::PathBuf]) -> anyhow::Result<Vec<Vec<u8>>> {
        let mut issuers: Vec<Vec<u8>> = Vec::with_capacity(paths.len());
        for path in paths {
            let bytes = std::fs::read(path)
                .map_err(|e| anyhow::anyhow!("read issuer_pub {}: {e}", path.display()))?;
            if !proxenos_mesh_cert::valid_pub_sec1(&bytes) {
                anyhow::bail!(
                    "issuer_pub {} is not a 65-byte uncompressed SEC1 point ({} bytes): \
                     no voucher signed by it could ever verify",
                    path.display(),
                    bytes.len()
                );
            }
            tracing::info!(
                issuer_pub = %path.display(),
                issuer_key_id = %hex(&proxenos_mesh_cert::issuer_key_id_of(&bytes)),
                "issuer pin loaded"
            );
            issuers.push(bytes);
        }
        if issuers.is_empty() {
            anyhow::bail!("[relay.entitlement] issuer_pubs is empty: no voucher could ever verify");
        }
        Ok(issuers)
    }

    /// SIGUSR1 on a hosted relay: re-read `[transport]`'s two per-source caps
    /// from the config file and set both, touching nothing else (no slot, no
    /// epoch floor, no connection). The log line naming the shares in force is
    /// the only confirmation; a file that does not read or parse keeps both
    /// current shares and says so.
    pub(crate) fn reread_source_caps(
        path: Option<&std::path::Path>,
        caps: &crate::config::BoxCaps,
    ) {
        let Some(path) = path else {
            tracing::warn!(
                coordinator_per_source_live_conns = caps.coordinator.share(),
                door_per_source_live_conns = caps.door.share(),
                "SIGUSR1: no config file to re-read; the per-source caps are unchanged (0 = off)"
            );
            return;
        };
        match Config::load(path) {
            Ok(fresh) => {
                let (coordinator, door) =
                    (fresh.coordinator_cap().share(), fresh.door_cap().share());
                caps.coordinator.set_share(coordinator);
                caps.door.set_share(door);
                tracing::info!(
                    coordinator_per_source_live_conns = coordinator,
                    door_per_source_live_conns = door,
                    "SIGUSR1: per-source caps re-read (0 = off)"
                );
            }
            Err(e) => tracing::warn!(
                error = %e,
                coordinator_per_source_live_conns = caps.coordinator.share(),
                door_per_source_live_conns = caps.door.share(),
                "SIGUSR1: config re-read failed; the per-source caps are unchanged (0 = off)"
            ),
        }
    }

    /// What the hosted loop serves next, by [`tick_or_install`].
    #[derive(Debug, PartialEq, Eq)]
    enum Due {
        /// The periodic tick: the ceiling heal, the sweep and the prune.
        Tick,
        /// An install to sweep after.
        Install,
    }

    /// Waits for the hosted loop's tick or an install's wake, and serves a due
    /// tick first: installs that keep the wake ready would otherwise hold the
    /// tick back for as long as they come (owed t9/102). The tick is due at
    /// most once per interval, so it cannot hold an install back in turn, and
    /// a wake it goes ahead of is kept for the next call.
    async fn tick_or_install(tick: &mut tokio::time::Interval, wake: &tokio::sync::Notify) -> Due {
        tokio::select! {
            biased;
            _ = tick.tick() => Due::Tick,
            () = wake.notified() => Due::Install,
        }
    }

    /// The hosted multi-tenant run path (byzantion/10.2, ADR 0028): an N-slot
    /// gate keyed by `root_pub_hash`. The operator's own mesh is a boot-seeded
    /// slot (membership bootstrap — still voucher-gated, no exempt path);
    /// paying meshes create slots on a verified voucher; the gate's one
    /// structural self-admission is the relay's OWN colocated coordinator
    /// endpoint (hardening H2 — never an operator exempt-root). Startup is the SAME
    /// hard gate (a verifying boot snapshot required before anything binds);
    /// the loop sweeps the registry on every install AND the periodic tick, and
    /// one mesh when a connection of it is marked for closing, and prunes dead
    /// slots on the tick. `[relay]` and `[coordinator]` are both guaranteed
    /// present by the caller.
    async fn run_hosted(
        config: Config,
        policy: VerifierPolicy,
        root_pub: Vec<u8>,
    ) -> anyhow::Result<()> {
        let relay_section = config.relay.as_ref().expect("hosted mode requires [relay]");
        let ent = relay_section
            .entitlement
            .as_ref()
            .expect("guarded: entitlement is Some");
        let coord_section = config
            .coordinator
            .as_ref()
            .expect("guarded: coordinator is Some");

        // Pin the issuer public keys (raw SEC1 bytes, loaded like root_pub).
        let issuers = load_issuer_pins(&ent.issuer_pubs)?;

        // ONE operational event sink shared by the gate and the registry.
        let events = Arc::new(EventLog::new(config.events_jsonl.clone()));
        let registry = Arc::new(SlotRegistry::new(
            policy,
            ent.warming_secs,
            ent.sweep_slack_secs,
            events.clone(),
        ));

        // On Unix, SIGHUP before the snapshot is read: a reload sent from here on
        // reaches its arm in the loop below, which reads the file again.
        // Registered after the read, one sent in between would be lost: `main`
        // holds a listener from the clock's wait on, and nothing polls it.
        #[cfg(unix)]
        let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;

        // Boot intake: the operator's boot-seeded slot — pre-created + pre-filled
        // (never warms). The SAME hard startup gate as single-mesh: verify AND
        // install, or refuse to start.
        let boot_bytes = std::fs::read(&config.boot_snapshot).map_err(|e| {
            anyhow::anyhow!("read boot snapshot {}: {e}", config.boot_snapshot.display())
        })?;
        match registry.seed_boot_slot(&root_pub, &boot_bytes, crate::boot::now_unix()) {
            InstallOutcome::Installed { epoch, members, .. } => {
                if members == 0 {
                    tracing::warn!(
                        boot_snapshot = %config.boot_snapshot.display(),
                        "boot snapshot yields ZERO authorized endpoints — the operator slot admits nobody"
                    );
                }
                tracing::info!(members, epoch, policy = ?policy, "boot-seeded slot loaded (hosted)");
            }
            InstallOutcome::Invalid { reason } => anyhow::bail!(
                "boot snapshot {} failed verification: {reason}",
                config.boot_snapshot.display()
            ),
            other => anyhow::bail!(
                "boot snapshot {} did not install cleanly: {other:?}",
                config.boot_snapshot.display()
            ),
        }

        // The coordinator's own transport identity, loaded BEFORE the relay
        // gate: the gate self-admits exactly this endpoint (hardening H2 —
        // the colocated coordinator dials this relay voucher-less over
        // `coord.relay_urls`; the relay recognizing ITSELF, never an
        // operator exempt-root).
        let key = proxenos_mesh::load_transport_key(&coord_section.transport_key)?;
        let endpoint_id = key.endpoint_id();

        // On Unix, the other signals before anything binds: a SIGUSR1, SIGINT
        // or SIGTERM sent once the relay or the coordinator says it is up
        // reaches its arm in the loop below, not the default disposition,
        // which ends the process. SIGTERM is a service manager's stop: its arm
        // runs the same stop as an interrupt. The interrupt's listener lives
        // as long as the loop, so one sent while another arm runs is kept for
        // the next poll; an arm that blocks, such as a SIGHUP or SIGUSR1
        // re-read whose file read stalls, holds it until that arm returns. A
        // non-Unix build registers nothing before the bind and makes tokio's
        // ctrl_c() in the loop on each pass.
        #[cfg(unix)]
        let mut user1 =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined1())?;
        #[cfg(unix)]
        let mut interrupt =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
        #[cfg(unix)]
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;

        // One token for every task started below. A setup step that fails
        // after one of them started returns early, and the guard cancels
        // those tasks on the way out. The relay server is not under it: the
        // one step that can return an error after it serves, the coordinator's
        // bind, shuts it down on its error arm before returning.
        let shutdown = CancellationToken::new();
        let _cancel_on_return = shutdown.clone().drop_guard();
        // Two counts, one per endpoint (rr-door-cap-split-1): a source's
        // coordinator connections never spend its allowance at the door.
        let caps = crate::config::BoxCaps::from_config(&config);
        tracing::info!(
            coordinator_per_source_live_conns = caps.coordinator.share(),
            door_per_source_live_conns = caps.door.share(),
            "per-source caps (0 = off)"
        );

        // The snapshot door (ADR 0028's door amendment): only when its table
        // is present. Its own key, its own fixed address, no relay and no
        // discovery; its own per-source count, apart from the coordinator's.
        // Bound BEFORE the relay and the coordinator serve, so a door
        // misconfiguration (its key, its address) refuses start-up while
        // nothing serves yet. It serves only once both are up, below: a
        // submission answered before a later step failed would be lost with
        // the process. A failure between the two drops it unserved.
        let door = crate::door::bind(
            ent.door.as_ref(),
            endpoint_id,
            registry.clone(),
            issuers.clone(),
            events.clone(),
            caps.door.clone(),
        )
        .await?;
        let mut door_counts = (0u64, 0u64, 0u64);

        // The relay half — the hosted entitlement gate (voucher + membership).
        let gate = Arc::new(MeshAccessControl::with_entitlement(
            events.clone(),
            registry.clone(),
            issuers,
            ent.warming_secs,
            endpoint_id,
        ));
        let mut server = crate::relay::spawn(relay_section, gate.clone()).await?;
        crate::relay::log_relay_up(
            server.http_addr(),
            server.https_addr(),
            server.quic_addr(),
            " (hosted multi-tenant); voucher+membership admission ON from first accept",
        );
        let relay_service = server
            .relay_service()
            .expect("relay service was configured")
            .clone();

        // The coordinator half — admission over the registry view (any slot ∪
        // warming), served via the slot-resolving router. One closure binds
        // its endpoint: here for the first, and in `crate::replace` for each
        // one that replaces it, so every endpoint is bound alike, under the
        // same key and with the same per-source count.
        let bind_coordinator = {
            let key = Arc::new(key);
            let relay_urls = coord_section.relay_urls.clone();
            let lan_discovery = coord_section.lan_discovery;
            let view: Arc<dyn MembershipView> = registry.clone();
            let caps = caps.clone();
            move || {
                let (key, relay_urls) = (key.clone(), relay_urls.clone());
                let (view, caps) = (view.clone(), caps.clone());
                async move {
                    proxenos_mesh::endpoint::bind_endpoint_view(
                        proxenos_ipc::RegistrationExemption::HostedCoordinator,
                        &key,
                        &relay_urls,
                        view,
                        false,
                        lan_discovery.unwrap_or(false),
                        caps.coordinator.clone(),
                    )
                    .await
                }
            }
        };
        let transport = match bind_coordinator().await {
            Ok(transport) => transport,
            // The relay serves already and is not under the token: a client
            // it admitted would outlive this error without its shutdown. The
            // library's shutdown is not a drain: a client still registering
            // as it runs can outlive it, in a caller that keeps its runtime
            // (owed t9/108).
            Err(e) => {
                let _ = server.shutdown().await;
                return Err(e.into());
            }
        };
        tracing::info!(
            coordinator_id = %hex(&endpoint_id),
            policy = ?policy,
            "agora coordinator up (hosted; slot-resolving router)"
        );
        let mut coord_task = tokio::spawn(crate::replace::serve_hosted(
            registry.clone(),
            gate.clone(),
            relay_service.clients().clone(),
            transport,
            bind_coordinator,
            crate::replace::Policy::hosted(coord_section.relay_urls.len()),
            shutdown.child_token(),
        ));
        // The relay and the coordinator are up: the door serves.
        let door = door.map(|bound| bound.serve(shutdown.child_token()));

        // Sweep drivers: the registry wake (every install → sweep-on-fill +
        // per-slot revocation), the mark (a connection marked at a ceiling → its
        // close, by a sweep of its mesh) and the periodic tick (sweep + prune).
        let wake = registry.wake_handle();
        let marked = registry.marked_handle();
        let sweep_interval = Duration::from_secs(config.sweep_secs.max(1));
        let mut tick = tokio::time::interval(sweep_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // After the last setup step that can fail, as in `run`.
        crate::cert::spawn(relay_section, server.https_addr(), shutdown.child_token());

        let mut relay_ended = false;
        let mut coord_ended = false;
        loop {
            #[cfg(unix)]
            let hup = hangup.recv();
            #[cfg(not(unix))]
            let hup = std::future::pending::<Option<()>>();
            #[cfg(unix)]
            let usr1 = user1.recv();
            #[cfg(not(unix))]
            let usr1 = std::future::pending::<Option<()>>();
            #[cfg(unix)]
            let int = interrupt.recv();
            #[cfg(not(unix))]
            let int = tokio::signal::ctrl_c();
            #[cfg(unix)]
            let term = terminate.recv();
            #[cfg(not(unix))]
            let term = std::future::pending::<Option<()>>();
            tokio::select! {
                biased;
                res = server.join() => {
                    tracing::error!(?res, "relay server task ended");
                    // Its task is joined: the stop below does not shut it
                    // down again, which would poll the joined task, and
                    // agora ends with an error once the stop has run. Polled
                    // first, so a stop signal ready on the same poll does
                    // not hide a relay that has already ended.
                    relay_ended = true;
                    break;
                }
                _ = &mut coord_task => {
                    // `crate::replace` binds a new endpoint for one that closed,
                    // so before a stop this task ends only by a panic there.
                    tracing::error!("the coordinator's task ended on its own");
                    coord_ended = true;
                    break;
                }
                _ = int => break,
                _ = term => break,
                _ = usr1 => {
                    // The per-source caps' own re-read (rr-door-cap-reread-1):
                    // it touches nothing but the two caps.
                    reread_source_caps(config.path.as_deref(), &caps);
                }
                _ = hup => {
                    // Re-read the boot file into the boot-seeded slot ONLY;
                    // voucher-created slots persist (SIGHUP-preserved). A
                    // byte-identical re-read is the idempotent AlreadyCurrent arm.
                    match std::fs::read(&config.boot_snapshot) {
                        Ok(bytes) => {
                            if let InstallOutcome::AlreadyCurrent { epoch } =
                                registry.seed_boot_slot(&root_pub, &bytes, crate::boot::now_unix())
                            {
                                tracing::info!(epoch, "SIGHUP: boot snapshot already current");
                            }
                        }
                        Err(e) => tracing::warn!(
                            error = %e,
                            "boot snapshot re-read failed; keeping installed state"
                        ),
                    }
                    // And clear the H3 epoch floors — the operator's in-band
                    // recovery from a tenant stranded behind a stale floor
                    // (`future/0058` / audit P32), without dropping every other
                    // tenant's connections the way the restart that already
                    // clears them does.
                    let forgotten = registry.clear_epoch_floors();
                    tracing::info!(forgotten, "SIGHUP: epoch floors cleared");
                }
                due = tick_or_install(&mut tick, &wake) => if due == Due::Tick {
                    let now = crate::boot::now_unix();
                    // The ceiling heal first, per slot (release-readiness T8
                    // D2(b)). It runs beside this loop, which does not wait for
                    // it: a member it removes is swept when its install wakes
                    // the sweep, or by this tick if it has ended by then.
                    registry.reevaluate(now);
                    let swept = registry.sweep(relay_service.clients(), now);
                    let count = crate::slots::closes_to_log(&swept);
                    if count > 0 {
                        tracing::info!(count, "periodic re-sweep disconnected connection(s)");
                    }
                    let pruned = registry.prune(now);
                    if !pruned.is_empty() {
                        tracing::debug!(count = pruned.len(), "pruned idle slots");
                    }
                    // At `info`, the door's counts only, when they moved.
                    if let Some(running) = &door {
                        let c = running.door.counters();
                        let now_counts = (c.installed(), c.already_current(), c.refused_total());
                        if now_counts != door_counts {
                            door_counts = now_counts;
                            tracing::info!(
                                installed = now_counts.0,
                                already_current = now_counts.1,
                                refused = now_counts.2,
                                "door counts"
                            );
                        }
                    }
                } else {
                    let swept = registry.sweep(relay_service.clients(), crate::boot::now_unix());
                    let count = crate::slots::closes_to_log(&swept);
                    if count > 0 {
                        tracing::info!(count, "install sweep disconnected connection(s)");
                    }
                },
                // Last: a sweep of all meshes closes what was marked too.
                () = marked.notified() => {
                    let now = crate::boot::now_unix();
                    let swept = registry.sweep_marked(relay_service.clients(), now);
                    let count = crate::slots::closes_to_log(&swept);
                    if count > 0 {
                        tracing::info!(count, "ceiling sweep disconnected connection(s)");
                    }
                }
            }
        }

        shutdown.cancel();
        if let Some(running) = door {
            let _ = running.task.await;
        }
        if !coord_ended {
            let _ = coord_task.await;
        }
        if relay_ended {
            anyhow::bail!("the relay server task ended on its own; agora stopped");
        }
        server.shutdown().await?;
        if coord_ended {
            anyhow::bail!("the coordinator's task ended on its own; agora stopped");
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use std::path::PathBuf;

        /// The ceiling heal's tick wiring (release-readiness T8 D2(b)): both
        /// run loops — `run` and `run_hosted` — re-evaluate on every tick at
        /// the REAL clock, BEFORE that tick's sweep. Scraped, because no test
        /// rig runs the loops; the heal itself is pinned in `store` and
        /// `slots`. Comment lines are dropped first, and the calls are matched
        /// exactly, clock argument included.
        #[test]
        fn both_tick_arms_reevaluate_before_they_sweep() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let [single, hosted] = [
                concat!("_ = tick", ".tick() => {"),
                concat!("if due == Due::", "Tick {"),
            ]
            .map(|start| {
                let arms: Vec<&str> = code.split(start).skip(1).collect();
                assert_eq!(arms.len(), 1, "`{start}` starts one loop's tick arm");
                &arms[0][..arms[0].find("sweep(").expect("each tick arm sweeps")]
            });
            assert!(
                single.contains(concat!("state.reevaluate(crate::boot::", "now_unix());")),
                "the single-mesh tick sweeps without re-evaluating at the real clock:{single}"
            );
            assert!(
                hosted.contains(concat!("let now = crate::boot::", "now_unix();"))
                    && hosted.contains(concat!("registry.reevaluate(", "now);")),
                "the hosted tick sweeps without re-evaluating at the real clock:{hosted}"
            );
        }

        /// Owed t9/102: a due tick goes before a waiting install, and the
        /// install it goes ahead of is served next. With no tick due, the
        /// install is served at once. The hosted loop's one call of it goes
        /// unobserved here.
        #[tokio::test(start_paused = true)]
        async fn a_due_tick_is_served_before_a_waiting_install() {
            let every = std::time::Duration::from_secs(60);
            let mut tick = tokio::time::interval(every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let wake = tokio::sync::Notify::new();
            for round in ["the first tick", "a later tick"] {
                wake.notify_one();
                let mut served = vec![];
                for _ in 0..2 {
                    served.push(tick_or_install(&mut tick, &wake).await);
                }
                assert_eq!(served, [Due::Tick, Due::Install], "{round}");
                let started = tokio::time::Instant::now();
                wake.notify_one();
                assert_eq!(
                    tick_or_install(&mut tick, &wake).await,
                    Due::Install,
                    "{round}: an install with no tick due"
                );
                assert_eq!(started.elapsed(), std::time::Duration::ZERO, "{round}");
                tokio::time::advance(every).await;
            }
        }

        /// SIGUSR1 re-reads the per-source cap and touches nothing else
        /// (rr-door-cap-reread-1); SIGHUP keeps its meaning and does not
        /// re-read the cap. Scraped, as the tick pin above: the hosted
        /// loop's SIGUSR1 arm is exactly one call, and that call's body names
        /// no slot registry, floor or connection.
        #[test]
        fn sigusr1_re_reads_the_cap_and_nothing_else() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let arm_start = code
                .find(concat!("_ = usr1", " => {"))
                .expect("the hosted loop has a SIGUSR1 arm");
            let arm = &code[arm_start..];
            let arm = &arm[..arm.find("\n                }").expect("the arm closes")];
            let body: Vec<&str> = arm.lines().skip(1).map(str::trim).collect();
            assert_eq!(
                body,
                [concat!(
                    "reread_source_caps(config.path.as_deref(), ",
                    "&caps);"
                )],
                "the SIGUSR1 arm does more than re-read the caps:{arm}"
            );
            let f_start = code
                .find(concat!("fn reread_source", "_caps("))
                .expect("the re-read function");
            let f = &code[f_start..];
            let f = &f[..f.find("\n    }\n").expect("the function closes")];
            for touched in ["registry", "floor", "clear_epoch", "sweep", "slot"] {
                assert!(
                    !f.contains(touched),
                    "the cap's re-read names `{touched}`:{f}"
                );
            }
            let hup_start = code
                .rfind(concat!("_ = hup", " => {"))
                .expect("the hosted loop's SIGHUP arm");
            let hup = &code[hup_start..];
            let hup = &hup[..hup
                .find(concat!("due = tick_or_", "install("))
                .expect("the next arm")];
            assert!(
                !hup.contains(concat!("reread_source", "_caps")),
                "SIGHUP re-reads the cap:{hup}"
            );
        }

        /// The re-read itself: two shares from one file, then "off" for each,
        /// then a file that does not parse and no file (both shares in force
        /// are kept).
        #[test]
        fn the_cap_re_read_sets_the_share_and_keeps_it_on_a_bad_file() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("agora.toml");
            let base = "root_pub = \"/r\"\nboot_snapshot = \"/s\"\n";
            let caps = crate::config::BoxCaps {
                coordinator: proxenos_ipc::SourceCap::new(1),
                door: proxenos_ipc::SourceCap::new(1),
            };
            let shares = |c: &crate::config::BoxCaps| (c.coordinator.share(), c.door.share());
            std::fs::write(
                &path,
                format!(
                    "{base}[transport]\ncoordinator_per_source_live_conns = 3\n\
                     door_per_source_live_conns = 5\n"
                ),
            )
            .unwrap();
            super::reread_source_caps(Some(&path), &caps);
            assert_eq!(shares(&caps), (3, 5), "each key sets its own share");
            std::fs::write(
                &path,
                format!(
                    "{base}[transport]\ncoordinator_per_source_live_conns = \"off\"\n\
                     door_per_source_live_conns = \"off\"\n"
                ),
            )
            .unwrap();
            super::reread_source_caps(Some(&path), &caps);
            assert_eq!(shares(&caps), (0, 0));
            caps.coordinator.set_share(2);
            caps.door.set_share(6);
            std::fs::write(&path, "not toml [").unwrap();
            super::reread_source_caps(Some(&path), &caps);
            assert_eq!(
                shares(&caps),
                (2, 6),
                "a bad file keeps both shares in force"
            );
            super::reread_source_caps(None, &caps);
            assert_eq!(shares(&caps), (2, 6), "no file keeps both shares in force");
        }

        /// Two keys, two counts (rr-door-cap-split-1): each share is its own
        /// key's, an absent door key is 4 (rr-door-cap-default-1), and the two
        /// counts are separate objects, so re-setting one leaves the other.
        #[test]
        fn box_caps_read_two_keys_and_an_absent_door_key_is_four() {
            let base = "root_pub = \"/r\"\nboot_snapshot = \"/s\"\n[transport]\n";
            let read = |keys: &str| {
                let cfg: crate::config::Config = toml::from_str(&format!("{base}{keys}")).unwrap();
                crate::config::BoxCaps::from_config(&cfg)
            };
            let caps = read("coordinator_per_source_live_conns = 2\n");
            assert_eq!(
                (caps.coordinator.share(), caps.door.share()),
                (2, 4),
                "an absent door key is 4"
            );
            let caps =
                read("coordinator_per_source_live_conns = 3\ndoor_per_source_live_conns = 7\n");
            assert_eq!((caps.coordinator.share(), caps.door.share()), (3, 7));
            caps.door.set_share(1);
            assert_eq!(
                (caps.coordinator.share(), caps.door.share()),
                (3, 1),
                "re-setting the door's share moved the coordinator's"
            );
        }

        /// `run_hosted` gives each endpoint its own count. No test drives
        /// `run_hosted` past its snapshot (tests/coord/local_twin.rs says why),
        /// so this reads its text, as the SIGUSR1 pin does: weaker than a run,
        /// and said so.
        #[test]
        fn run_hosted_gives_each_endpoint_its_own_count() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let start = code
                .find(concat!("async fn run_", "hosted("))
                .expect("run_hosted");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run_hosted closes")];
            let bind = &f[f
                .find(concat!("bind_endpoint", "_view("))
                .expect("the coordinator's bind")..];
            let bind = &bind[..bind.find(".await").expect("the bind's await")];
            assert!(
                bind.contains(concat!("caps.coordinator", ".clone()"))
                    && !bind.contains(concat!("caps.door", ".")),
                "the coordinator does not bind with its own count:{bind}"
            );
            let door = &f[f
                .find(concat!("crate::door::", "bind("))
                .expect("the door's bind")..];
            let door = &door[..door.find(".await").expect("the bind's await")];
            assert!(
                door.contains(concat!("caps.door", ".clone()"))
                    && !door.contains(concat!("caps.coordinator", ".")),
                "the door does not bind with its own count:{door}"
            );
            assert_eq!(
                f.matches(concat!("BoxCaps::", "from_config(")).count(),
                1,
                "run_hosted builds its counts once"
            );
        }

        /// An absent `lan_discovery` is off on a hosted relay, whose
        /// coordinator's port stays closed, and on for a single mesh. Scraped,
        /// as above.
        #[test]
        fn only_a_single_mesh_coordinator_defaults_to_lan_discovery() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            for (run, bind, default) in [
                (
                    concat!("async fn run_", "hosted("),
                    concat!("bind_endpoint", "_view("),
                    "lan_discovery.unwrap_or(false),",
                ),
                (
                    concat!("pub async fn ", "run("),
                    concat!("bind_single", "_mesh("),
                    "lan_discovery.unwrap_or(true),",
                ),
            ] {
                let f = &code[code.find(run).expect(run)..];
                let f = &f[..f.find("\n    }\n").expect("the fn closes")];
                let bind = &f[f.find(bind).expect(bind)..];
                let bind = &bind[..bind.find(".await").expect("the bind's await")];
                assert!(bind.contains(default), "{run} no `{default}`:{bind}");
            }
        }

        /// `run_hosted`'s start-up order (#867's first review round and its
        /// first delta review): its signals are registered and the door is
        /// bound before the relay spawns and before the coordinator binds,
        /// the door serves only after both, and the token every task is
        /// started under is cancelled on any early return. Scraped, as
        /// above: no test rig runs the hosted loop.
        #[test]
        fn run_hosted_starts_its_signals_and_the_door_before_anything_serves() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let start = code
                .find(concat!("async fn run_", "hosted("))
                .expect("run_hosted");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run_hosted closes")];
            let at = |needle: &str| f.find(needle).unwrap_or_else(|| panic!("no `{needle}`"));
            let relay = at(concat!("crate::relay::", "spawn("));
            let coordinator = at(concat!("bind_endpoint", "_view("));
            let first_bind = relay.min(coordinator);
            for (what, needle) in [
                ("the SIGHUP listener", concat!("SignalKind::", "hangup()")),
                (
                    "the SIGUSR1 listener",
                    concat!("SignalKind::", "user_defined1()"),
                ),
                (
                    "the SIGINT listener",
                    concat!("SignalKind::", "interrupt()"),
                ),
                (
                    "the SIGTERM listener",
                    concat!("SignalKind::", "terminate()"),
                ),
                ("the door's bind", concat!("crate::door::", "bind(")),
                ("the cancel-on-return guard", concat!(".drop", "_guard()")),
            ] {
                assert!(
                    at(needle) < first_bind,
                    "{what} comes after something serves"
                );
            }
            assert!(
                at(concat!("bound.", "serve(")) > relay.max(coordinator),
                "the door serves before the relay and the coordinator are up"
            );
        }

        /// `run`'s signals are registered before anything serves (#867's
        /// security review, its local rounds): a SIGTERM, SIGINT or SIGHUP sent once
        /// the relay or the coordinator is up reaches its arm in the loop,
        /// not the default disposition, which ends the process before the
        /// stop runs. Scraped, as above.
        #[test]
        fn run_registers_its_signals_before_anything_serves() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let start = code.find(concat!("pub async fn ", "run(")).expect("run");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run closes")];
            let at = |needle: &str| f.find(needle).unwrap_or_else(|| panic!("no `{needle}`"));
            let first_serve = at(concat!("crate::relay::", "spawn("))
                .min(at(concat!("crate::coord::", "bind_single_mesh(")));
            for (what, needle) in [
                ("the SIGHUP listener", concat!("SignalKind::", "hangup()")),
                (
                    "the SIGINT listener",
                    concat!("SignalKind::", "interrupt()"),
                ),
                (
                    "the SIGTERM listener",
                    concat!("SignalKind::", "terminate()"),
                ),
            ] {
                assert!(
                    at(needle) < first_serve,
                    "{what} comes after something serves"
                );
            }
        }

        /// Owed t9/108: a coordinator key that cannot be loaded ends `run`
        /// before its relay binds. The relay's port is taken here, so a relay
        /// started first would end `run` with its own error instead.
        #[tokio::test]
        async fn a_missing_coordinator_key_ends_run_before_the_relay_binds() {
            use prost::Message as _;

            let dir = tempfile::tempdir().unwrap();
            let root = proxenos_mesh_cert::MeshRoot::generate();
            std::fs::write(dir.path().join("root.pub"), root.root_public_sec1()).unwrap();
            let snapshot = root.sign_snapshot(1, &[], &[]).unwrap().encode_to_vec();
            std::fs::write(dir.path().join("boot.snapshot"), snapshot).unwrap();
            let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let config = |coordinator: bool| {
                let at = |name: &str| toml::Value::from(dir.path().join(name).to_str().unwrap());
                let mut text = format!(
                    "root_pub = {}\nboot_snapshot = {}\nverifier_policy = \"allow-dev-software\"\n\
                     [relay]\nhttp_bind = \"{}\"\n",
                    at("root.pub"),
                    at("boot.snapshot"),
                    taken.local_addr().unwrap(),
                );
                if coordinator {
                    text += &format!("[coordinator]\ntransport_key = {}\n", at("no.key"));
                }
                toml::from_str::<crate::config::Config>(&text).unwrap()
            };
            let is_key_error =
                |e: &anyhow::Error| e.downcast_ref::<proxenos_mesh::KeyfileError>().is_some();

            let relay_alone = super::run(config(false))
                .await
                .expect_err("the port is taken");
            assert!(!is_key_error(&relay_alone), "the control: {relay_alone:#}");
            let both = super::run(config(true)).await.expect_err("no key");
            assert!(is_key_error(&both), "the relay came first: {both:#}");
        }

        /// A service manager's stop (SIGTERM) ends both run loops as an
        /// interrupt does, so the ordered stop after each loop runs (#867's
        /// security review). Scraped, as above: in each loop the interrupt's
        /// arm is followed at once by a `break` on the terminate listener,
        /// and both listeners are registered once per mode and polled by its
        /// loop (an interrupt listener made inside the loop misses one sent
        /// before the loop's first poll or while another arm runs). This test
        /// only counts them; the two start-up pins above hold their place
        /// before anything serves.
        #[test]
        fn both_run_loops_stop_on_sigterm_as_on_an_interrupt() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let arms: Vec<&str> = code
                .split(concat!("_ = int", " => break,"))
                .skip(1)
                .collect();
            assert_eq!(
                arms.len(),
                2,
                "the single-mesh and the hosted interrupt arm"
            );
            for arm in &arms {
                assert!(
                    arm.trim_start()
                        .starts_with(concat!("_ = term", " => break,")),
                    "a loop's interrupt arm is not followed by its SIGTERM arm"
                );
            }
            for needle in [
                concat!("SignalKind::", "interrupt()"),
                concat!("let int = ", "interrupt.recv();"),
                concat!("SignalKind::", "terminate()"),
                concat!("let term = ", "terminate.recv();"),
            ] {
                assert_eq!(code.matches(needle).count(), 2, "`{needle}` in each mode");
            }
        }

        /// `run_hosted`'s stop after its loop (#867's security review): the
        /// token is cancelled, then the door's task is joined (its handlers
        /// and its bounded endpoint close), then the coordinator's, and only
        /// then is the relay shut down. Scraped, as above, from the last
        /// occurrence of each: the coordinator-bind error arm shuts the relay
        /// down earlier in the function.
        #[test]
        fn run_hosted_stops_the_door_then_the_coordinator_then_the_relay() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let start = code
                .find(concat!("async fn run_", "hosted("))
                .expect("run_hosted");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run_hosted closes")];
            let last = |needle: &str| f.rfind(needle).unwrap_or_else(|| panic!("no `{needle}`"));
            let steps = [
                last(concat!("shutdown.", "cancel();")),
                last(concat!("running.task", ".await")),
                last(concat!("coord_task", ".await")),
                last(concat!("server.shutdown()", ".await")),
            ];
            assert!(
                steps.windows(2).all(|w| w[0] < w[1]),
                "the stop is not cancel, door, coordinator, relay: {steps:?}"
            );
        }

        /// `run`'s stop after its loop (#867's security review, its local
        /// round): the token is cancelled, then the coordinator's task is
        /// joined, and only then is the relay shut down. Scraped, as above,
        /// from the last occurrence of each.
        #[test]
        fn run_stops_the_coordinator_then_the_relay() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let start = code.find(concat!("pub async fn ", "run(")).expect("run");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run closes")];
            let last = |needle: &str| f.rfind(needle).unwrap_or_else(|| panic!("no `{needle}`"));
            let steps = [
                last(concat!("shutdown.", "cancel();")),
                last(concat!("let _ = ", "task.await;")),
                last(concat!("server.shutdown()", ".await")),
            ];
            assert!(
                steps.windows(2).all(|w| w[0] < w[1]),
                "the stop is not cancel, coordinator, relay: {steps:?}"
            );
        }

        /// A relay task that ends on its own is not shut down again by the
        /// stop, and agora still ends with an error (#867's security review,
        /// its local round): its handle is already joined, and shutting the
        /// relay down polls it a second time; a service manager restarts on
        /// a failure status. Scraped, as above: each loop's relay-ended arm
        /// comes before its interrupt and terminate arms in the biased
        /// select, so a stop signal ready on the same poll does not hide an
        /// ended relay (#867's fifth outside review); it sets the mark before
        /// it breaks (`run` also takes the relay), each
        /// mode returns an error on the mark after its stop's last join (the
        /// coordinator's task in both), and `run_hosted` returns it before
        /// shutting the relay down.
        #[test]
        fn a_relay_that_ended_is_not_shut_down_again() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let arms: Vec<&str> = code
                .split(concat!("\"relay server task ", "ended\");"))
                .skip(1)
                .map(|arm| &arm[..arm.find("break;").expect("the arm breaks")])
                .collect();
            let [single, hosted] = arms.as_slice() else {
                panic!(
                    "the single-mesh and the hosted relay-ended arm, got {}",
                    arms.len()
                );
            };
            for (mode, arm) in [("single-mesh", single), ("hosted", hosted)] {
                assert!(
                    arm.contains(concat!("relay_ended = ", "true;")),
                    "the {mode} arm does not mark the relay as ended:{arm}"
                );
            }
            assert!(
                single.contains(concat!("server.", "take();")),
                "the single-mesh arm leaves its relay for the stop:{single}"
            );
            for (mode, sig, last_join) in [
                (
                    "single-mesh",
                    concat!("pub async fn ", "run("),
                    concat!("let _ = ", "task.await;"),
                ),
                (
                    "hosted",
                    concat!("async fn run_", "hosted("),
                    concat!("coord_task", ".await"),
                ),
            ] {
                let start = code.find(sig).expect(sig);
                let f = &code[start..];
                let f = &f[..f.find("\n    }\n").expect("the mode closes")];
                let ended = f
                    .find(concat!("\"relay server task ", "ended\");"))
                    .expect("the relay-ended arm");
                let select = f[..ended]
                    .rfind(concat!("tokio::", "select! {"))
                    .unwrap_or_else(|| panic!("the {mode} loop's select"));
                assert!(
                    f[select..ended].contains(concat!("biased", ";")),
                    "the {mode} loop's select is not biased, so its arm order is not its poll order"
                );
                for (arm, name) in [
                    (concat!("_ = int", " => break,"), "interrupt"),
                    (concat!("_ = term", " => break,"), "terminate"),
                ] {
                    assert!(
                        ended < f.find(arm).unwrap_or_else(|| panic!("the {name} arm")),
                        "the {mode} loop polls its {name} arm before the relay's end"
                    );
                }
                let mark = f
                    .rfind(concat!("if relay_", "ended {"))
                    .unwrap_or_else(|| panic!("the {mode} stop does not read the mark"));
                assert!(
                    f[mark..]
                        .split_once('{')
                        .expect("the mark's block")
                        .1
                        .trim_start()
                        .starts_with(concat!("anyhow::", "bail!(")),
                    "the {mode} stop returns Ok after the relay ended"
                );
                assert!(
                    mark > f.rfind(last_join).expect("the stop's last join"),
                    "the {mode} stop's error comes before the joins"
                );
            }
            let start = code
                .find(concat!("async fn run_", "hosted("))
                .expect("run_hosted");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run_hosted closes")];
            assert!(
                f.rfind(concat!("if relay_", "ended {")).expect("the mark")
                    < f.rfind(concat!("server.shutdown()", ".await?;"))
                        .expect("the relay's shutdown"),
                "the hosted stop shuts an ended relay down again"
            );
        }

        /// Only a count, because no test rig runs the loops: four texts of an end
        /// with an error, when the coordinator's task has ended, stand twice each
        /// in this file. That each mode has one of the two, the order of the arms
        /// and what the stop then does are not pinned.
        #[test]
        fn both_modes_end_with_an_error_when_the_coordinators_task_ends() {
            let code = include_str!("lib.rs");
            for text in [
                concat!("error!(\"the coordinator's task ended ", "on its own\")"),
                concat!("coord_ended = ", "true;"),
                concat!("if coord_", "ended {"),
                concat!(
                    "bail!(\"the coordinator's task ended ",
                    "on its own; agora stopped\")"
                ),
            ] {
                assert_eq!(code.matches(text).count(), 2, "{text}");
            }
        }

        /// A coordinator bind that fails after the relay serves shuts the
        /// relay down before it returns: the relay is not under the start-up
        /// token, so a client it admitted would outlive the error. Scraped,
        /// as above: the bind's error arm, up to its return, awaits the
        /// relay's shutdown (the loop's own shutdown is past `serve_hosted(`).
        #[test]
        fn run_hosted_shuts_the_relay_down_when_the_coordinator_bind_fails() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let start = code
                .find(concat!("async fn run_", "hosted("))
                .expect("run_hosted");
            let f = &code[start..];
            let f = &f[..f.find("\n    }\n").expect("run_hosted closes")];
            let bind = &f[f
                .find(concat!("bind_endpoint", "_view("))
                .expect("the coordinator's bind")..];
            let bind = &bind[..bind
                .find(concat!("serve_", "hosted("))
                .expect("the coordinator serves")];
            let arm = &bind[bind.find("Err(").expect("the bind's error arm")..];
            let arm = &arm[..arm.find("return ").expect("the error arm returns")];
            assert!(
                arm.contains(concat!("server.", "shutdown().await")),
                "the coordinator bind's error returns with the relay serving:{arm}"
            );
        }

        /// The coordinator of the hosted run is served by the replacing loop
        /// with the hosted policy, and its endpoints ask the live registry who
        /// is a member. Two fixed pieces of this file's text, each there once;
        /// this does not show that they stand inside `run_hosted`. No test rig
        /// runs `run_hosted`, and the loop's own tests give it a policy and a
        /// bind of their own.
        #[test]
        fn run_hosted_serves_its_coordinator_by_the_replacing_loop() {
            let text = include_str!("lib.rs").replace("\r\n", "\n");
            let task = concat!(
                "        let mut coord_task = tokio::spawn(crate::replace::serve_hosted(\n",
                "            registry.clone(),\n",
                "            gate.clone(),\n",
                "            relay_service.clients().clone(),\n",
                "            transport,\n",
                "            bind_coordinator,\n",
                "            crate::replace::Policy::hosted(coord_section.relay_urls.len()),\n",
                "            shutdown.child_token(),\n",
                "        ));\n",
            );
            assert_eq!(text.matches(task).count(), 1, "the coordinator's task");
            let view = concat!(
                "            let view: Arc<dyn MembershipView> = registry.clone();\n",
                "            let caps = caps.clone();\n",
            );
            assert_eq!(text.matches(view).count(), 1, "the endpoints' member view");
        }

        /// Both run loops start the certificate check (owed
        /// release-readiness/t8/16); `cert::target` decides it is a no-op
        /// for a plain-HTTP relay. Scraped, as above: no test rig runs the
        /// loops.
        #[test]
        fn both_run_loops_start_the_certificate_check() {
            let code: String = include_str!("lib.rs")
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let call = concat!("crate::cert::", "spawn(");
            let (single, hosted) = code
                .split_once(concat!("async fn run_", "hosted("))
                .expect("the hosted run loop");
            assert_eq!(single.matches(call).count(), 1, "the single-mesh run loop");
            assert_eq!(hosted.matches(call).count(), 1, "the hosted run loop");
        }

        use proxenos_mesh_cert::{VoucherIssuerKey, issuer_key_id_of};

        use super::{Due, load_issuer_pins, tick_or_install};

        /// Write `bytes` into `dir` as `name` and return the path.
        fn pin_file(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).expect("write pin");
            path
        }

        #[test]
        fn a_valid_pin_loads_and_its_key_id_is_the_voucher_selector() {
            let dir = tempfile::tempdir().unwrap();
            let a = VoucherIssuerKey::from_seed(&[7u8; 32]).unwrap();
            let b = VoucherIssuerKey::from_seed(&[9u8; 32]).unwrap();
            let paths = [
                pin_file(&dir, "a.sec1", &a.public_sec1()),
                pin_file(&dir, "b.sec1", &b.public_sec1()),
            ];

            let loaded = load_issuer_pins(&paths).expect("both pins load");
            assert_eq!(loaded, vec![a.public_sec1(), b.public_sec1()]);
            // What the startup line reports is exactly what a voucher's
            // `issuer_key_id` is matched against.
            assert_eq!(issuer_key_id_of(&loaded[0]), a.issuer_key_id());
            assert_eq!(issuer_key_id_of(&loaded[1]), b.issuer_key_id());
        }

        #[test]
        fn a_malformed_pin_bails_naming_the_path_and_the_length() {
            // Each of these is a real way to produce the file, each yields an
            // `issuer_key_id` no voucher can carry, and each was previously
            // accepted at startup and then silently skipped at every verify.
            let key = VoucherIssuerKey::from_seed(&[7u8; 32]).unwrap();
            let sec1 = key.public_sec1();
            let mut trailing_newline = sec1.clone();
            trailing_newline.push(b'\n');
            let hex_paste = proxenos_types::hex(&sec1).into_bytes();
            let compressed = {
                // The 33-byte form: parses as a point, hashes differently.
                let mut c = vec![0x02u8];
                c.extend_from_slice(&sec1[1..33]);
                c
            };

            let cases: &[(&str, Vec<u8>, usize)] = &[
                ("newline.sec1", trailing_newline, 66),
                ("hex.sec1", hex_paste, 130),
                ("compressed.sec1", compressed, 33),
                ("empty.sec1", Vec::new(), 0),
            ];
            for (name, bytes, want_len) in cases {
                let dir = tempfile::tempdir().unwrap();
                let path = pin_file(&dir, name, bytes);
                let err = match load_issuer_pins(std::slice::from_ref(&path)) {
                    Ok(_) => panic!("{name} must not load"),
                    Err(e) => e.to_string(),
                };
                assert!(err.contains(&path.display().to_string()), "{name}: {err}");
                assert!(
                    err.contains(&format!("({want_len} bytes)")),
                    "{name}: {err}"
                );
            }
        }

        #[test]
        fn a_missing_pin_and_an_empty_list_both_bail() {
            let dir = tempfile::tempdir().unwrap();
            let missing = dir.path().join("nope.sec1");
            let err = load_issuer_pins(std::slice::from_ref(&missing))
                .expect_err("a missing file is fatal")
                .to_string();
            assert!(err.contains("read issuer_pub"), "{err}");
            assert!(err.contains(&missing.display().to_string()), "{err}");

            let err = load_issuer_pins(&[])
                .expect_err("an empty list is fatal")
                .to_string();
            assert!(err.contains("no voucher could ever verify"), "{err}");
        }
    }
}

#[cfg(feature = "mesh")]
pub use run_loop::run;
