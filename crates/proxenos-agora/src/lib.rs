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
pub mod boot;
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
pub mod relay;
#[cfg(feature = "mesh")]
pub mod slots;
#[cfg(feature = "mesh")]
pub mod store;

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
    use proxenos_mesh::COORD_ALPN;
    use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
    use proxenos_types::hex;
    use tokio_util::sync::CancellationToken;

    use crate::access::MeshAccessControl;
    use crate::config::Config;
    use crate::events::EventLog;
    use crate::slots::SlotRegistry;
    use crate::store::{AgoraState, IngestSource, InstallOutcome};

    /// Bring agora up from a parsed config and serve until ctrl-c.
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

        // The relay half.
        let gate = Arc::new(MeshAccessControl::new(
            shared.clone(),
            config.events_jsonl.clone(),
        ));
        let mut server = match &config.relay {
            Some(section) => {
                let server = crate::relay::spawn(section, gate.clone()).await?;
                tracing::info!(
                    http = ?server.http_addr(),
                    https = ?server.https_addr(),
                    "agora relay up; access control ON from first accept"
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
        if let Some(section) = &config.coordinator {
            let key = proxenos_mesh::load_transport_key(&section.transport_key)?;
            let endpoint_id = key.endpoint_id();
            let transport = Arc::new(
                proxenos_mesh::endpoint::bind_endpoint(
                    &key,
                    vec![COORD_ALPN.to_vec()],
                    &section.relay_urls,
                    shared.clone(),
                    false,
                    section.lan_discovery.unwrap_or(true),
                    // A coordinator holds no entitlement voucher: this half
                    // dials the relay as an ordinary client, and in hosted
                    // mode the relay self-admits its OWN colocated
                    // coordinator structurally (hardening H2), never by
                    // credential.
                    proxenos_mesh::endpoint::RelayAuth::NONE,
                )
                .await?,
            );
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

        #[cfg(unix)]
        let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;
        let mut epoch_rx = state.subscribe();
        let _ = *epoch_rx.borrow_and_update();
        let mut tick = tokio::time::interval(sweep_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            #[cfg(unix)]
            let hup = hangup.recv();
            #[cfg(not(unix))]
            let hup = std::future::pending::<Option<()>>();
            tokio::select! {
                biased;
                _ = tokio::signal::ctrl_c() => break,
                res = async { server.as_mut().expect("guarded by is_some").join().await },
                    if server.is_some() =>
                {
                    tracing::error!(?res, "relay server task ended");
                    break;
                }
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

    /// SIGUSR1 on a hosted relay: re-read `[transport]`'s per-source cap from
    /// the config file and set it, touching nothing else (no slot, no epoch
    /// floor, no connection). The log line naming the share in force is the
    /// only confirmation; a file that does not read or parse keeps the
    /// current share and says so.
    pub(crate) fn reread_source_cap(path: Option<&std::path::Path>, cap: &proxenos_ipc::SourceCap) {
        let Some(path) = path else {
            tracing::warn!(
                per_source_live_conns = cap.share(),
                "SIGUSR1: no config file to re-read; the per-source cap is unchanged (0 = off)"
            );
            return;
        };
        match Config::load(path) {
            Ok(fresh) => {
                let share = fresh.source_cap().share();
                cap.set_share(share);
                tracing::info!(
                    per_source_live_conns = share,
                    "SIGUSR1: per-source cap re-read (0 = off)"
                );
            }
            Err(e) => tracing::warn!(
                error = %e,
                per_source_live_conns = cap.share(),
                "SIGUSR1: config re-read failed; the per-source cap is unchanged (0 = off)"
            ),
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
    /// prunes dead slots on the tick. `[relay]` and `[coordinator]` are both
    /// guaranteed present by the caller.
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

        // The relay half — the hosted entitlement gate (voucher + membership).
        let door_issuers = issuers.clone();
        let gate = Arc::new(MeshAccessControl::with_entitlement(
            events.clone(),
            registry.clone(),
            issuers,
            ent.warming_secs,
            endpoint_id,
        ));
        let mut server = crate::relay::spawn(relay_section, gate.clone()).await?;
        tracing::info!(
            http = ?server.http_addr(),
            https = ?server.https_addr(),
            "agora relay up (hosted multi-tenant); voucher+membership admission ON from first accept"
        );
        let relay_service = server
            .relay_service()
            .expect("relay service was configured")
            .clone();

        // The coordinator half — admission over the registry view (any slot ∪
        // warming), served via the slot-resolving router.
        let shutdown = CancellationToken::new();
        let view: Arc<dyn MembershipView> = registry.clone();
        // ONE cap for every endpoint this box binds, so the relay's one
        // setting reaches the coordinator and the door alike.
        let source_cap = proxenos_ipc::SourceCap::new(config.source_cap().share());
        tracing::info!(
            per_source_live_conns = source_cap.share(),
            "per-source cap (0 = off)"
        );
        let transport = Arc::new(
            proxenos_mesh::endpoint::bind_endpoint_view(
                &key,
                vec![COORD_ALPN.to_vec()],
                &coord_section.relay_urls,
                view,
                false,
                coord_section.lan_discovery.unwrap_or(true),
                source_cap.clone(),
            )
            .await?,
        );
        tracing::info!(
            coordinator_id = %hex(&endpoint_id),
            policy = ?policy,
            "agora coordinator up (hosted; slot-resolving router)"
        );
        let coord_task = tokio::spawn(crate::coord::serve_hosted(
            registry.clone(),
            transport,
            shutdown.child_token(),
        ));

        // The snapshot door (ADR 0028's door amendment): only when its table
        // is present. Its own key, its own fixed address, no relay and no
        // discovery; the same per-source cap as the coordinator.
        let door = match &ent.door {
            None => None,
            Some(section) => {
                let door_key = proxenos_mesh::load_transport_key(&section.transport_key)?;
                if door_key.endpoint_id() == endpoint_id {
                    anyhow::bail!(
                        "[relay.entitlement.door] transport_key is the coordinator's: the door \
                         runs under a key of its own"
                    );
                }
                let door_transport = Arc::new(
                    proxenos_mesh::endpoint::bind_door_endpoint(
                        &door_key,
                        proxenos_mesh::SUBMIT_ALPN,
                        Arc::new(crate::door::AdmitAny),
                        section.bind,
                        source_cap.clone(),
                    )
                    .await?,
                );
                let door = crate::door::SnapshotDoor::with_events(
                    registry.clone(),
                    door_issuers,
                    crate::door::DoorBounds::PROVISIONAL,
                    Arc::new(crate::boot::now_unix),
                    events.clone(),
                );
                tracing::info!(
                    door_id = %hex(&door_key.endpoint_id()),
                    bind = %section.bind,
                    "agora snapshot door up (proxenos/submit/1)"
                );
                let task = tokio::spawn(door.clone().serve(door_transport, shutdown.child_token()));
                Some((door, task))
            }
        };
        let mut door_counts = (0u64, 0u64, 0u64);

        // Sweep drivers: the registry wake (every install → sweep-on-fill +
        // per-slot revocation) and the periodic tick (sweep + prune).
        let wake = registry.wake_handle();
        let sweep_interval = Duration::from_secs(config.sweep_secs.max(1));
        let mut tick = tokio::time::interval(sweep_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        #[cfg(unix)]
        let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;
        #[cfg(unix)]
        let mut user1 =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined1())?;

        loop {
            #[cfg(unix)]
            let hup = hangup.recv();
            #[cfg(not(unix))]
            let hup = std::future::pending::<Option<()>>();
            #[cfg(unix)]
            let usr1 = user1.recv();
            #[cfg(not(unix))]
            let usr1 = std::future::pending::<Option<()>>();
            tokio::select! {
                biased;
                _ = tokio::signal::ctrl_c() => break,
                res = server.join() => {
                    tracing::error!(?res, "relay server task ended");
                    break;
                }
                _ = usr1 => {
                    // The per-source cap's own re-read (rr-door-cap-reread-1):
                    // it touches nothing but the cap.
                    reread_source_cap(config.path.as_deref(), &source_cap);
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
                _ = wake.notified() => {
                    let swept = registry.sweep(relay_service.clients(), crate::boot::now_unix());
                    if swept.iter().any(|s| s.found) {
                        tracing::info!(count = swept.len(), "install sweep disconnected connection(s)");
                    }
                }
                _ = tick.tick() => {
                    let now = crate::boot::now_unix();
                    // The ceiling heal first, per slot, so a member it removes
                    // is swept by this tick (release-readiness T8 D2(b)).
                    registry.reevaluate(now);
                    let swept = registry.sweep(relay_service.clients(), now);
                    if swept.iter().any(|s| s.found) {
                        tracing::info!(count = swept.len(), "periodic re-sweep disconnected connection(s)");
                    }
                    let pruned = registry.prune(now);
                    if !pruned.is_empty() {
                        tracing::debug!(count = pruned.len(), "pruned idle slots");
                    }
                    // At `info`, the door's counts only, when they moved.
                    if let Some((door, _)) = &door {
                        let c = door.counters();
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
                }
            }
        }

        shutdown.cancel();
        if let Some((_, task)) = door {
            let _ = task.await;
        }
        let _ = coord_task.await;
        server.shutdown().await?;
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
            let arms: Vec<&str> = code
                .split(concat!("_ = tick", ".tick() => {"))
                .skip(1)
                .map(|arm| &arm[..arm.find("sweep(").expect("each tick arm sweeps")])
                .collect();
            let [single, hosted] = arms.as_slice() else {
                panic!(
                    "the single-mesh and the hosted tick arm, got {}",
                    arms.len()
                );
            };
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
                    "reread_source_cap(config.path.as_deref(), ",
                    "&source_cap);"
                )],
                "the SIGUSR1 arm does more than re-read the cap:{arm}"
            );
            let f_start = code
                .find(concat!("fn reread_source", "_cap("))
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
                .find(concat!("_ = wake", ".notified()"))
                .expect("the next arm")];
            assert!(
                !hup.contains(concat!("reread_source", "_cap")),
                "SIGHUP re-reads the cap:{hup}"
            );
        }

        /// The re-read itself: a share, then "off", then a file that does not
        /// parse (the share in force is kept).
        #[test]
        fn the_cap_re_read_sets_the_share_and_keeps_it_on_a_bad_file() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("agora.toml");
            let base = "root_pub = \"/r\"\nboot_snapshot = \"/s\"\n";
            let cap = proxenos_ipc::SourceCap::new(1);
            std::fs::write(
                &path,
                format!("{base}[transport]\nper_source_live_conns = 4\n"),
            )
            .unwrap();
            super::reread_source_cap(Some(&path), &cap);
            assert_eq!(cap.share(), 4);
            std::fs::write(
                &path,
                format!("{base}[transport]\nper_source_live_conns = \"off\"\n"),
            )
            .unwrap();
            super::reread_source_cap(Some(&path), &cap);
            assert_eq!(cap.share(), 0);
            cap.set_share(3);
            std::fs::write(&path, "not toml [").unwrap();
            super::reread_source_cap(Some(&path), &cap);
            assert_eq!(cap.share(), 3, "a bad file keeps the share in force");
            super::reread_source_cap(None, &cap);
            assert_eq!(cap.share(), 3, "no file keeps the share in force");
        }

        use proxenos_mesh_cert::{VoucherIssuerKey, issuer_key_id_of};

        use super::load_issuer_pins;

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
