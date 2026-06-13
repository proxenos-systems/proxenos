// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Daemon launch-defaults config file (v1.0/8.6).
//!
//! The bundled launchd helper (the v1.0/8.6 distribution build) runs a
//! bare `proxd` with no flags; its non-default launch settings — above
//! all `--http-listen`, which must be **on** for the app/CLI to reach
//! the loopback inference endpoint — come from an operator-editable
//! `<state_dir>/config.toml` instead of being hardcoded into the signed
//! plist's `ProgramArguments` (editing those would force an app update
//! or a hand-edit of a system file).
//!
//! Precedence is **flag ▸ env ▸ config file ▸ built-in default**: the
//! file only supplies a setting that neither a CLI flag nor an
//! environment variable set, so the dev loop (today's flags +
//! `PROXENOS_*` env) keeps working byte-for-byte. The file lives beside
//! the rest of the daemon's state (`node-name`, `socket-path`,
//! `state.db`) so it honours `--state-dir` and never fragments config
//! away from state — and the app's own UI preferences deliberately stay
//! client-side (the state-dir override can't live in a state-dir file:
//! the app needs the state dir to find it — chicken-and-egg).
//!
//! This is the one sanctioned daemon-behaviour addition of the
//! distribution milestone (design-notes decision 6; the recorded
//! acceptance-#10 brush — a deliberate, planned-up-front decision).

use crate::cli::{Args, BackendChoice};
use anyhow::Context;
use clap::ArgMatches;
use clap::parser::ValueSource;
use serde::Deserialize;
use std::path::Path;

/// The on-disk `<state_dir>/config.toml` shape: every field optional, so
/// an absent key falls through to the flag/env/built-in default. Mirrors
/// exactly the launch settings in [`Args`] — no app UI preferences
/// (those stay in the app's localStorage). `deny_unknown_fields` turns a
/// typo'd key into a startup error rather than a silently-ignored
/// setting.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    /// Inference-endpoint host listener address (the launchd helper's
    /// primary use — must be on for the app/CLI). Loopback-only;
    /// validated downstream exactly like the flag.
    pub http_listen: Option<String>,
    /// Seconds between pool-registry probe passes.
    pub pool_probe_interval_secs: Option<u64>,
    /// Default routing preset.
    pub route_policy: Option<String>,
    /// `tracing_subscriber::EnvFilter` directive.
    pub log_level: Option<String>,
    /// Credential storage backend (`keyring` | `memory`).
    pub backend: Option<BackendChoice>,
}

/// Load `<state_dir>/config.toml`. An absent file is the ordinary case
/// (returns all-`None`); a present-but-malformed file is a startup error
/// — the operator wrote something, so we honour it or fail loudly,
/// never silently drop it.
pub fn load(state_dir: &Path) -> anyhow::Result<FileConfig> {
    let path = state_dir.join("config.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(FileConfig::default()),
        Err(e) => {
            return Err(e).with_context(|| format!("read daemon config at {}", path.display()));
        }
    };
    toml::from_str(&text).with_context(|| format!("parse daemon config at {}", path.display()))
}

/// The launch defaults after layering flag ▸ env ▸ file ▸ default.
#[derive(Debug)]
pub struct ResolvedLaunchDefaults {
    pub http_listen: Option<String>,
    pub pool_probe_interval_secs: u64,
    pub route_policy: String,
    pub log_level: String,
    pub backend: BackendChoice,
}

/// True iff the operator set this arg explicitly (a CLI flag or an
/// environment variable) — i.e. it must win over the config file. A
/// `DefaultValue` source (or no source at all, for an unset `Option`
/// arg) means the file may supply it.
fn explicitly_set(matches: &ArgMatches, id: &str) -> bool {
    matches
        .value_source(id)
        .is_some_and(|s| matches!(s, ValueSource::CommandLine | ValueSource::EnvVariable))
}

/// Layer the config file under the already-parsed flag/env values.
/// `args` carries clap's flag ▸ env ▸ default result; for any field clap
/// fell back to its built-in default, the file value (if present) takes
/// over. `log_level` and `backend` have no env var, so for them this is
/// flag ▸ file ▸ default (env simply never participates).
pub fn resolve(matches: &ArgMatches, args: &Args, file: FileConfig) -> ResolvedLaunchDefaults {
    // `http_listen` is an `Option` with no built-in default: an unset arg
    // has no value source, so `explicitly_set` is false and the file wins.
    let http_listen = if explicitly_set(matches, "http_listen") {
        args.http_listen.clone()
    } else {
        file.http_listen
    };

    // The remaining four have built-in defaults, so when not explicitly
    // set `args.<field>` already equals that default — `file.unwrap_or`
    // therefore yields exactly "file ▸ default".
    let pool_probe_interval_secs = if explicitly_set(matches, "pool_probe_interval_secs") {
        args.pool_probe_interval_secs
    } else {
        file.pool_probe_interval_secs
            .unwrap_or(args.pool_probe_interval_secs)
    };
    let route_policy = if explicitly_set(matches, "route_policy") {
        args.route_policy.clone()
    } else {
        file.route_policy
            .unwrap_or_else(|| args.route_policy.clone())
    };
    let log_level = if explicitly_set(matches, "log_level") {
        args.log_level.clone()
    } else {
        file.log_level.unwrap_or_else(|| args.log_level.clone())
    };
    let backend = if explicitly_set(matches, "backend") {
        args.backend
    } else {
        file.backend.unwrap_or(args.backend)
    };

    ResolvedLaunchDefaults {
        http_listen,
        pool_probe_interval_secs,
        route_policy,
        log_level,
        backend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    fn matches_from(argv: &[&str]) -> ArgMatches {
        Args::command().get_matches_from(argv)
    }

    fn args_from(m: &ArgMatches) -> Args {
        Args::from_arg_matches(m).unwrap()
    }

    fn full_file() -> FileConfig {
        FileConfig {
            http_listen: Some("127.0.0.1:9000".into()),
            pool_probe_interval_secs: Some(15),
            route_policy: Some("prefer_fastest".into()),
            log_level: Some("debug".into()),
            backend: Some(BackendChoice::Memory),
        }
    }

    #[test]
    fn file_supplies_unset_values() {
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let r = resolve(&m, &a, full_file());
        assert_eq!(r.http_listen.as_deref(), Some("127.0.0.1:9000"));
        assert_eq!(r.pool_probe_interval_secs, 15);
        assert_eq!(r.route_policy, "prefer_fastest");
        assert_eq!(r.log_level, "debug");
        assert_eq!(r.backend, BackendChoice::Memory);
    }

    #[test]
    fn flag_beats_file() {
        let m = matches_from(&[
            "proxd",
            "--http-listen",
            "127.0.0.1:8645",
            "--pool-probe-interval-secs",
            "5",
            "--route-policy",
            "prefer_cheapest",
            "--log-level",
            "trace",
            "--backend",
            "keyring",
        ]);
        let a = args_from(&m);
        let r = resolve(&m, &a, full_file());
        assert_eq!(r.http_listen.as_deref(), Some("127.0.0.1:8645"));
        assert_eq!(r.pool_probe_interval_secs, 5);
        assert_eq!(r.route_policy, "prefer_cheapest");
        assert_eq!(r.log_level, "trace");
        assert_eq!(r.backend, BackendChoice::Keyring);
    }

    #[test]
    fn absent_file_yields_builtin_defaults() {
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let r = resolve(&m, &a, FileConfig::default());
        assert!(r.http_listen.is_none());
        assert_eq!(r.pool_probe_interval_secs, 30);
        assert_eq!(r.route_policy, "prefer_local");
        assert_eq!(r.log_level, "info");
        assert_eq!(r.backend, BackendChoice::Keyring);
    }

    #[test]
    fn load_absent_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = load(dir.path()).unwrap();
        assert!(cfg.http_listen.is_none());
        assert!(cfg.backend.is_none());
    }

    #[test]
    fn load_parses_toml() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "http_listen = \"127.0.0.1:8645\"\n\
             pool_probe_interval_secs = 20\n\
             backend = \"memory\"\n",
        )
        .unwrap();
        let cfg = load(dir.path()).unwrap();
        assert_eq!(cfg.http_listen.as_deref(), Some("127.0.0.1:8645"));
        assert_eq!(cfg.pool_probe_interval_secs, Some(20));
        assert_eq!(cfg.backend, Some(BackendChoice::Memory));
    }

    #[test]
    fn load_rejects_malformed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "http_listen = \n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn load_rejects_unknown_key() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "bogus_key = true\n").unwrap();
        assert!(load(dir.path()).is_err());
    }
}
