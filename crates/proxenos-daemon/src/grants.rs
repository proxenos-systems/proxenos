// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's factor-grant plane wiring (gortyn/1.1 Chunk C, ADR 0029).
//!
//! Config resolution for the `[grants]` table lives here; the plane itself is
//! `proxenos_kernel::GrantPlane`, constructed in `main` from these settings
//! plus the store pool and the shared membership handle. Grant-set install and
//! its file poller are [`install`], gated on the `mesh` feature for the reason
//! its module docs give.

use std::path::{Path, PathBuf};

// The mesh arm's `.context` — and only it; the mesh-less twin has nothing to
// annotate, so the import is cfg'd rather than left to warn the opt-out build's
// `-D warnings` clippy lane into failure.
#[cfg(feature = "mesh")]
use anyhow::Context as _;
use proxenos_kernel::EnforcePosture;

use crate::config::GrantsFileConfig;

#[cfg(feature = "mesh")]
mod install;
#[cfg(feature = "mesh")]
pub(crate) use install::grant_set_file_task;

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
    /// `mesh_present` is the `[mesh]` table's presence. Arming without it is a
    /// **startup refusal**, not a warning, on the `refuse_mesh_config_if_unbuilt`
    /// precedent: ADR 0029 decision 3 makes current fleet enrollment a
    /// precondition for EVERY class, the purely local `inference-egress`
    /// included, because a seat absent from the installed snapshot resolves no
    /// `device_uuid` and therefore authorizes nothing. `enforce = "on"` there
    /// could only ever deny, and `"audit"` could only ever log
    /// `subject_seat_not_member` on every request forever, which is noise
    /// rather than information. Honour the intent or refuse it loudly; never
    /// accept it and do nothing.
    ///
    /// A mesh-less BUILD needs no separate arm: `[mesh]` cannot be present
    /// there (`refuse_mesh_config_if_unbuilt` has already failed startup), so
    /// `mesh_present` is false and this same guard fires.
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
                "[grants] enforce = {:?} requires a [mesh] table on a mesh-enabled build: \
                 every grant class requires current fleet enrollment (ADR 0029 decision 3), \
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

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(err.contains("requires a [mesh] table"), "{text}: {err}");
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
