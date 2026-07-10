// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Agora's own config file (`proxenos-agora --config <agora.toml>`).
//!
//! Roles are config-toggled (the fork-1 shape): a `[relay]` section enables
//! the embedded relay; the coordinator section arrives with the
//! `proxenos/coord/1` half. A pure relay and a relay-less LAN coordinator are
//! both just configs; enabling NO role is a startup error.
//!
//! `verifier_policy` ABSENT = `Production` — the proxd rule (agora is a
//! product binary, not dev infra); the explicit dev/evidence opt-in is
//! `"allow-dev-software"`, WARN-logged at startup. This deliberately differs
//! from the spike relay's REQUIRED key, which existed to make evidence runs
//! name their posture.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use proxenos_mesh_cert::VerifierPolicy;
use serde::Deserialize;

/// The parsed agora config. See the module docs for the role model.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The pinned SEC1 P-256 root public key (the single trust anchor agora
    /// verifies ingest against — hygiene, not trust; consumers re-verify).
    pub root_pub: PathBuf,
    /// The read-only, deployment/operator-authored boot snapshot — the ZDR
    /// intake channel (a). Re-read on SIGHUP; the service NEVER writes it.
    pub boot_snapshot: PathBuf,
    /// Verifier strictness. Absent = `Production`.
    verifier_policy: Option<PolicyChoice>,
    /// Race-closing re-sweep cadence, seconds (default 2, clamped ≥ 1 at
    /// use). The tick only sweeps — boot-file re-reads are SIGHUP-driven.
    #[serde(default = "default_sweep_secs")]
    pub sweep_secs: u64,
    /// The operational event stream (JSONL), deployment-configurable — a
    /// strict-ZDR deployment ships it off-box or leaves it unset. Never the
    /// seat's tamper-evident chain.
    pub events_jsonl: Option<PathBuf>,
    /// The relay role. Absent = relay off.
    pub relay: Option<RelaySection>,
    /// The coordinator role (`proxenos/coord/1`). Absent = coordinator off.
    pub coordinator: Option<CoordinatorSection>,
}

/// The config spelling of [`VerifierPolicy`].
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum PolicyChoice {
    Production,
    AllowDevSoftware,
}

fn default_sweep_secs() -> u64 {
    2
}

/// The relay role's listener config (migrated from the spike relay's shape).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelaySection {
    /// Plain-HTTP bind. With `[relay.tls]` set this serves only the non-relay
    /// HTTP services (probe endpoint); without it, the relay itself (the LAN
    /// de-risk posture only — WARN-logged).
    pub http_bind: SocketAddr,
    /// HTTPS with built-in ACME/Let's Encrypt (TLS-ALPN-01) — the real deploy.
    pub tls: Option<TlsSection>,
}

/// The relay's ACME/TLS config.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsSection {
    pub https_bind: SocketAddr,
    /// The relay's public DNS name (what peers put in their RelayUrl).
    pub domain: String,
    /// ACME contact email.
    pub contact: String,
    /// Let's Encrypt production directory (staging certs won't verify in iroh
    /// clients — production is what a real deploy wants).
    #[serde(default)]
    pub prod_acme: bool,
    /// Where ACME account + certs are cached across restarts.
    pub cache_dir: PathBuf,
}

/// The coordinator role's endpoint config.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorSection {
    /// The deployment-INJECTED transport key (64 hex chars, mode 0600).
    /// Load-only: agora never generates its own identity — a fresh box
    /// silently minting a key would mint an identity nobody certified.
    pub transport_key: PathBuf,
    /// Home-relay URLs for the coordinator endpoint (typically agora's own
    /// relay half's public URL, so members reach the coord service through
    /// it). Empty = relays disabled (the LAN-coordinator config).
    #[serde(default)]
    pub relay_urls: Vec<String>,
    /// mDNS LAN discovery for the coordinator endpoint. Absent = ON (the
    /// relay-less LAN coordinator must be dialable without hints — members
    /// resolve it by mDNS); a public deploy (fsn1) sets `false`.
    pub lan_discovery: Option<bool>,
}

impl Config {
    /// Read and parse the config file.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("read config {}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| anyhow::anyhow!("parse {}: {e}", path.display()))
    }

    /// The resolved verifier policy (absent = `Production`).
    pub fn policy(&self) -> VerifierPolicy {
        match self.verifier_policy {
            None | Some(PolicyChoice::Production) => VerifierPolicy::Production,
            Some(PolicyChoice::AllowDevSoftware) => VerifierPolicy::AllowDevSoftware,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
root_pub = "/etc/proxenos-agora/root-pub.sec1"
boot_snapshot = "/etc/proxenos-agora/snapshot.bin"

[relay]
http_bind = "0.0.0.0:3340"
"#;

    #[test]
    fn minimal_config_defaults_to_production_policy() {
        let cfg: Config = toml::from_str(MINIMAL).unwrap();
        assert_eq!(cfg.policy(), VerifierPolicy::Production);
        assert_eq!(cfg.sweep_secs, 2);
        assert!(cfg.events_jsonl.is_none());
        let relay = cfg.relay.expect("relay role on");
        assert!(relay.tls.is_none());
        assert!(cfg.coordinator.is_none(), "coordinator role off");
    }

    #[test]
    fn coordinator_section_parses_with_and_without_relays() {
        // Both roles on — the fsn1 shape.
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:3340"
[coordinator]
transport_key = "/etc/proxenos-agora/transport.key"
relay_urls = ["https://relay.example.org"]
"#,
        )
        .unwrap();
        let coord = cfg.coordinator.expect("coordinator on");
        assert_eq!(coord.relay_urls, vec!["https://relay.example.org"]);

        // Relay-less LAN coordinator — just a config (fork 1); the
        // FORMALIZED coordinator-only mode as of byzantion/5.4 (`future/0043`
        // §6 item 1): the LAN-only membership-distribution answer, named in
        // the README.
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[coordinator]
transport_key = "/k"
"#,
        )
        .unwrap();
        assert!(cfg.relay.is_none());
        let coord = cfg.coordinator.expect("coordinator on");
        assert!(coord.relay_urls.is_empty(), "relays default off");
    }

    #[test]
    fn full_config_parses_with_explicit_dev_policy_and_tls() {
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/etc/proxenos-agora/root-pub.sec1"
boot_snapshot = "/etc/proxenos-agora/snapshot.bin"
verifier_policy = "allow-dev-software"
sweep_secs = 1
events_jsonl = "/var/lib/proxenos-agora/events.jsonl"

[relay]
http_bind = "0.0.0.0:3340"

[relay.tls]
https_bind = "0.0.0.0:443"
domain = "relay.example.org"
contact = "ops@example.org"
prod_acme = true
cache_dir = "/var/lib/proxenos-agora/acme"
"#,
        )
        .unwrap();
        assert_eq!(cfg.policy(), VerifierPolicy::AllowDevSoftware);
        assert_eq!(cfg.sweep_secs, 1);
        let tls = cfg.relay.unwrap().tls.unwrap();
        assert_eq!(tls.domain, "relay.example.org");
        assert!(tls.prod_acme);
    }

    #[test]
    fn roles_may_all_be_absent_in_the_parse() {
        // Enabling no role is a STARTUP error (run refuses), not a parse
        // error — the parse/enable split keeps config errors precise.
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
"#,
        )
        .unwrap();
        assert!(cfg.relay.is_none());
        assert!(cfg.coordinator.is_none());
    }

    #[test]
    fn unknown_keys_are_rejected_everywhere() {
        for bad in [
            // top level
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
surprise = true
"#,
            // relay section
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:1"
surprise = true
"#,
            // tls section
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:1"
[relay.tls]
https_bind = "0.0.0.0:2"
domain = "d"
contact = "c"
cache_dir = "/x"
surprise = true
"#,
            // coordinator section
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[coordinator]
transport_key = "/k"
surprise = true
"#,
        ] {
            assert!(
                toml::from_str::<Config>(bad).is_err(),
                "unknown key must be rejected: {bad}"
            );
        }
    }

    #[test]
    fn explicit_production_policy_parses() {
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
verifier_policy = "production"
"#,
        )
        .unwrap();
        assert_eq!(cfg.policy(), VerifierPolicy::Production);
    }
}
