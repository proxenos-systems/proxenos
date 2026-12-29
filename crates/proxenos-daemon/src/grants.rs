// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's factor-grant plane wiring (gortyn/1.1 Chunk C, ADR 0029).
//!
//! Config resolution for the `[grants]` table lives here; the plane itself is
//! `proxenos_kernel::GrantPlane`, constructed in `main` from these settings
//! plus the store pool and the shared membership handle. Grant-set install and
//! its file poller are `install`, gated on the `mesh` feature for the reason
//! its module docs give. The ledger's prune sweep lives here too, and is not
//! gated: the use ledger is seat-local state that a seat can still be holding
//! from a mesh-enabled run, so its cleanup must not depend on the mesh.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

// The mesh arm's `.context` — and only it; the mesh-less twin has nothing to
// annotate, so the import is cfg'd rather than left to warn the opt-out build's
// `-D warnings` clippy lane into failure.
#[cfg(feature = "mesh")]
use anyhow::Context as _;
use proxenos_kernel::{EnforcePosture, SqliteGrantLedger};
use tokio_util::sync::CancellationToken;

use crate::config::GrantsFileConfig;

#[cfg(feature = "mesh")]
mod install;
#[cfg(feature = "mesh")]
mod kept;
#[cfg(feature = "mesh")]
pub(crate) use install::{PeerSets, grant_set_file_task, refuse_grant_set_out_of_custody};
#[cfg(feature = "mesh")]
pub(crate) use kept::{
    KEPT_SET_FILE, KEPT_SET_TEMP, SetRecord, keep_grant_set, read_kept_grant_set,
};

// The gortyn/1.1 increment-0 spike's live leg (Chunk D): the G3 teardown
// instrument — test-only, and mesh-gated like the installer it drives.
#[cfg(all(test, feature = "mesh"))]
mod spike;

// The hosted-egress enforcement point. NOT mesh-gated, unlike [`install`]: the
// endpoint's dispatch path exists on every build, and an armed seat on a
// mesh-less build is already refused at config resolution ([`Settings::resolve`])
// rather than here — so gating this module would trade a compile-time
// impossibility for a second, weaker guard.
mod egress;
// The key-holding seat's refusal-row budget (gortyn/4.2). Compiled on EVERY
// platform, as its consumers are since gortyn/8.2 (the mesh agent handler and
// `grants::signing`): the logic is platform-neutral, and a `cfg(unix)` gate
// would leave its table tests unrun on the Windows lane for no gain.
// It keys on a bare `[u8; 32]` rather than importing `proxenos_ipc::MeshId`
// for the same reason: that alias is behind the mesh feature, and importing it
// would have tied this module's table tests to a feature the logic does not
// need. `MeshId` IS `[u8; 32]`, so the mesh handler passes its ids through
// unchanged.
pub(crate) mod refusal_budget;
pub(crate) mod signing;
pub(crate) use egress::GrantEgressAuthorizer;

/// The `[grants]` table resolved against `<state_dir>` defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Settings {
    /// What this seat does with a verdict.
    pub posture: EnforcePosture,
    /// The seat's own staleness ceiling, before signer narrowing.
    pub max_set_staleness_secs: u64,
    /// The grant-set artifact this seat reads.
    pub set_path: PathBuf,
}

impl Settings {
    /// Resolve the table, refusing an operator intent this seat cannot honour.
    ///
    /// `mesh_present`: a `[mesh]` table or the join's file is there. Arming
    /// without either is a **startup refusal**, not a warning, on the
    /// `refuse_mesh_config_if_unbuilt` precedent: ADR 0029 decision 3 makes
    /// current fleet enrollment a precondition for EVERY class, the purely
    /// local `inference-egress` included, because a seat absent from the
    /// installed snapshot resolves no `device_uuid` and therefore authorizes
    /// nothing. `enforce = "on"` there could only ever deny, and `"audit"`
    /// could only ever log `subject_seat_not_member` on every request forever,
    /// which is noise rather than information. Honour the intent or refuse it
    /// loudly; never accept it and do nothing.
    ///
    /// A mesh-less BUILD needs no separate arm: neither can be present there
    /// (startup has already refused both), so `mesh_present` is false and this
    /// same guard fires.
    ///
    /// `enforce = "off"` is always legal, with or without mesh — it is the
    /// default and it asks for nothing.
    pub fn resolve(
        file: Option<&GrantsFileConfig>,
        state_dir: &Path,
        mesh_present: bool,
    ) -> anyhow::Result<Self> {
        let posture = match file.and_then(|g| g.enforce.as_deref()) {
            None | Some("off") => EnforcePosture::Off,
            Some("audit") => EnforcePosture::Audit,
            Some("on") => EnforcePosture::On,
            Some(other) => anyhow::bail!(
                "[grants] enforce must be \"off\", \"audit\" or \"on\" (got {other:?})"
            ),
        };

        if posture.evaluates() && !mesh_present {
            anyhow::bail!(
                "[grants] enforce = {:?} requires the mesh to be on (`proxd join`, or a [mesh] table) \
                 on a mesh-enabled build: every grant class requires current fleet enrollment (ADR 0029 decision 3), \
                 and a seat with no membership snapshot resolves no device_uuid and so \
                 authorizes nothing. Use enforce = \"off\" (the default) or enroll this seat.",
                posture.as_str()
            );
        }

        let max_set_staleness_secs = match file.and_then(|g| g.max_set_staleness_secs) {
            // Refused, not clamped: a zero ceiling declares every set stale at
            // birth, which is what a typo produces and never what an operator
            // means. The `refresh_interval_secs` mint guard reasons identically.
            Some(0) => anyhow::bail!(
                "[grants] max_set_staleness_secs must be nonzero: zero would declare every \
                 installed set stale the moment it arrives"
            ),
            Some(secs) => secs,
            None => proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
        };

        let set_path = file
            .and_then(|g| g.set_path.clone())
            .unwrap_or_else(|| state_dir.join("mesh").join("grant-set.bin"));
        #[cfg(feature = "mesh")]
        if mesh_present {
            crate::kept_list::refuse_own_file(
                "[grants] set_path",
                &set_path,
                &state_dir.join("mesh"),
            )?;
        }

        Ok(Self {
            posture,
            max_set_staleness_secs,
            set_path,
        })
    }
}

/// This seat's transport `EndpointId`, or all zeroes when mesh is not
/// configured.
///
/// Resolved BEFORE `Kernel::new` because the grant plane needs it at
/// construction, where the supervisor's own load happens hundreds of lines
/// later. The load is idempotent and enforces the same custody checks on both
/// calls (`keyfile` creates 0600 on first use and refuses a widened file), so
/// reading it early neither weakens nor duplicates the supervisor's own gate —
/// and doing it here means a malformed or world-readable key fails startup at
/// the same point it always did.
///
/// All zeroes is the honest mesh-less value: no snapshot binds it, so the plane
/// names no seat and every verdict denies `subject_seat_not_member`.
#[cfg(feature = "mesh")]
pub(crate) fn local_endpoint_id(state_dir: &Path, mesh_present: bool) -> anyhow::Result<[u8; 32]> {
    if !mesh_present {
        return Ok([0u8; 32]);
    }
    let path = state_dir.join("mesh").join("transport.key");
    Ok(proxenos_mesh::load_or_create_transport_key(&path)
        .context("load the mesh transport key")?
        .endpoint_id())
}

/// The mesh-less build's twin: no transport key exists, so no endpoint id does.
#[cfg(not(feature = "mesh"))]
pub(crate) fn local_endpoint_id(_: &Path, _: bool) -> anyhow::Result<[u8; 32]> {
    Ok([0u8; 32])
}

/// How often the use ledger is swept.
///
/// **Six hours, deliberately not daily.** A row is only eligible once its grant
/// has been expired for `GRANT_LEDGER_ACCOUNTING_TAIL_SECS` (30 days), so the
/// sweep's LATENCY genuinely does not matter — what matters is that it fires at
/// all. A daily tick on a laptop that is asleep 23 hours out of 24 may simply
/// never come up at the moment it is due, and the ledger then grows without
/// bound on exactly the machines least able to notice. Four chances a day costs
/// four indexed `DELETE`s that usually match nothing.
pub(crate) const GRANT_PRUNE_INTERVAL: Duration = Duration::from_secs(6 * 3600);

/// Wall-clock unix seconds. The `stoa`/`inference` helper, restated rather than
/// shared because both of those modules are mesh-gated and this one is not.
pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Periodically delete ledger rows whose grants expired past the accounting
/// tail (ADR 0029 decision 9's retention half).
///
/// A free function taking its handles rather than an inline closure in `main`,
/// on the `entitlement::refresh_task` precedent: an inline background loop
/// cannot be tested, which is precisely why the pool-probe block beside it has
/// no tests at all.
///
/// The clock is read per pass and is the WALL clock. The row's prune key is the
/// grant's own `expires_at_unix` — a real unix timestamp signed by the phone —
/// so a monotonic or process-relative clock would compare two different time
/// bases and either delete nothing forever or delete a live budget's row, which
/// re-arms it (the decision-9 defect class).
///
/// A failed pass warns and waits for the next one. Prune is pure cleanup: the
/// correct response to a locked or unavailable database is to try again in six
/// hours, never to take the daemon down over it.
pub(crate) async fn prune_task(
    ledger: Arc<SqliteGrantLedger>,
    interval: Duration,
    shutdown: CancellationToken,
) {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = ticker.tick() => {
                match ledger.prune_expired(now_unix()).await {
                    // The steady state on every healthy seat, four times a day
                    // forever. Silent by design.
                    Ok(0) => {}
                    Ok(rows) => tracing::info!(target: "grants", rows, "grant use-ledger pruned"),
                    Err(e) => tracing::warn!(
                        target: "grants",
                        error = %e,
                        "grant use-ledger prune failed; retrying next pass"
                    ),
                }
            }
        }
    }
    tracing::debug!(target: "grants", "grant use-ledger prune task stopped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_grants::GrantLedger as _;
    use proxenos_kernel::grant_ledger::GRANT_LEDGER_ACCOUNTING_TAIL_SECS;
    use proxenos_store::Store;

    /// The prune task's three properties in one run, because they are one
    /// behaviour: the first tick is immediate, the clock it hands the ledger is
    /// the WALL clock (so the 30-day accounting tail means 30 real days), and
    /// the shutdown arm exits.
    ///
    /// Deliberately NOT `start_paused`. The waits here are SQLite round trips,
    /// not timers; a paused clock cannot make them deterministic, and it would
    /// invite auto-advance to fire extra ticks while sqlx is off the runtime.
    /// The cadence is set past any plausible test runtime instead, so exactly
    /// one tick can fire and the assertions are about that tick.
    #[tokio::test]
    async fn the_prune_task_sweeps_on_its_immediate_first_tick_and_exits_on_shutdown() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = Store::open(tmp.path()).await.unwrap();
        let ledger = Arc::new(SqliteGrantLedger::new(store.pool().clone()));
        let now = now_unix();

        // Two rows on either side of the accounting tail. Both grants are long
        // expired; only one is past the incident-review window.
        ledger
            .try_spend(
                "g-ancient",
                5,
                now,
                now - GRANT_LEDGER_ACCOUNTING_TAIL_SECS - 1,
            )
            .await
            .unwrap();
        ledger
            .try_spend("g-recent", 5, now, now - 86_400)
            .await
            .unwrap();

        let rows = async |id: &str| -> i64 {
            sqlx::query_scalar("SELECT COUNT(*) FROM grant_use_ledger WHERE grant_id = ?1")
                .bind(id)
                .fetch_one(store.pool())
                .await
                .unwrap()
        };
        assert_eq!(rows("g-ancient").await, 1, "seeded");

        let shutdown = CancellationToken::new();
        let task = tokio::spawn(prune_task(
            ledger.clone(),
            Duration::from_secs(3600),
            shutdown.clone(),
        ));
        for _ in 0..1000 {
            if rows("g-ancient").await == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(
            rows("g-ancient").await,
            0,
            "the first tick is immediate, and it uses the wall clock"
        );
        assert_eq!(
            rows("g-recent").await,
            1,
            "a grant expired a day ago keeps its row for the 30-day review window"
        );

        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the prune task exits on shutdown rather than outliving the daemon")
            .expect("the prune task does not panic");
    }

    fn table(
        enforce: Option<&str>,
        staleness: Option<u64>,
        set_path: Option<&str>,
    ) -> GrantsFileConfig {
        GrantsFileConfig {
            enforce: enforce.map(str::to_owned),
            max_set_staleness_secs: staleness,
            set_path: set_path.map(PathBuf::from),
        }
    }

    #[test]
    fn an_absent_table_is_off_with_the_crate_default_ceiling() {
        let s = Settings::resolve(None, Path::new("/tmp/sd"), false).unwrap();
        assert_eq!(s.posture, EnforcePosture::Off);
        assert_eq!(
            s.max_set_staleness_secs,
            proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS
        );
        assert_eq!(s.set_path, Path::new("/tmp/sd/mesh/grant-set.bin"));
    }

    #[test]
    fn the_three_postures_parse_and_nothing_else_does() {
        for (text, want) in [
            ("off", EnforcePosture::Off),
            ("audit", EnforcePosture::Audit),
            ("on", EnforcePosture::On),
        ] {
            let s = Settings::resolve(Some(&table(Some(text), None, None)), Path::new("/x"), true)
                .unwrap();
            assert_eq!(s.posture, want, "{text}");
        }
        let err = Settings::resolve(Some(&table(Some("ON"), None, None)), Path::new("/x"), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("must be"), "{err}");
        assert!(err.contains("\"ON\""), "the refusal names the value: {err}");
    }

    #[test]
    fn arming_without_a_mesh_table_refuses_startup_and_off_never_does() {
        // Honour the intent or refuse it loudly. A silently-inert enforcement
        // config is the worst outcome available: an operator who asked for a
        // control, got nothing, and has a green log saying so.
        for text in ["audit", "on"] {
            let err =
                Settings::resolve(Some(&table(Some(text), None, None)), Path::new("/x"), false)
                    .unwrap_err()
                    .to_string();
            for way in ["[mesh] table", "`proxd join`"] {
                assert!(err.contains(way), "{text}, both ways on: {err}");
            }
            assert!(err.contains("decision 3"), "the refusal cites why: {err}");
        }
        assert!(
            Settings::resolve(
                Some(&table(Some("off"), None, None)),
                Path::new("/x"),
                false
            )
            .is_ok(),
            "off asks for nothing and is legal everywhere"
        );
        assert!(
            Settings::resolve(None, Path::new("/x"), false).is_ok(),
            "and so is an absent table"
        );
    }

    #[test]
    fn a_zero_staleness_ceiling_is_refused_rather_than_clamped() {
        let err = Settings::resolve(Some(&table(None, Some(0), None)), Path::new("/x"), true)
            .unwrap_err()
            .to_string();
        assert!(err.contains("must be nonzero"), "{err}");
        assert_eq!(
            Settings::resolve(Some(&table(None, Some(3600), None)), Path::new("/x"), true)
                .unwrap()
                .max_set_staleness_secs,
            3600
        );
    }

    #[test]
    fn an_explicit_set_path_overrides_the_state_dir_default() {
        let s = Settings::resolve(
            Some(&table(None, None, Some("/srv/grants.bin"))),
            Path::new("/tmp/sd"),
            true,
        )
        .unwrap();
        assert_eq!(s.set_path, Path::new("/srv/grants.bin"));
    }
}
