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
    /// use). The tick runs the ceiling re-evaluate (on the installed bytes,
    /// in RAM) and the sweep — boot-file re-reads are SIGHUP-driven.
    #[serde(default = "default_sweep_secs")]
    pub sweep_secs: u64,
    /// The operational event stream (JSONL), deployment-configurable. When
    /// set, it records device ids and, on a hosted relay, each tenant's
    /// `root_pub_hash`, so a strict-ZDR deployment leaves it unset or ships
    /// it off-box. Never the seat's tamper-evident chain.
    ///
    /// Every event is ALSO traced, set or unset: at `debug`, slot or no slot
    /// (`future/0188`), so the default `info` filter keeps it off the journal.
    /// With `RUST_LOG` widened to `debug` the line prints without those ids:
    /// the journal's field allow-list (`JOURNAL_FIELDS` in `logging.rs`)
    /// drops them at every level.
    pub events_jsonl: Option<PathBuf>,
    /// The relay role. Absent = relay off.
    pub relay: Option<RelaySection>,
    /// The coordinator role (`proxenos/coord/1`). Absent = coordinator off.
    pub coordinator: Option<CoordinatorSection>,
    /// The hosted relay box's transport settings: the per-source caps, one
    /// for the coordinator endpoint and one for the snapshot door, settings
    /// of their OWN, independent of the snapshot door's table (ADR 0028's
    /// door amendment, rule 7; rr-door-cap-split-1). Hosted mode only.
    pub transport: Option<TransportSection>,
    /// The file this config was read from, when it was read from one: the
    /// hosted run loop re-reads `[transport]`'s two caps from it on SIGUSR1.
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

/// `[transport]`: the per-source caps of the endpoints a hosted relay box
/// binds. Each endpoint counts a source's live connections SEPARATELY
/// (rr-door-cap-split-1), so connections one address holds on the
/// coordinator never spend its allowance at the door, nor the reverse.
///
/// Each key is the live connections one source may hold on that endpoint
/// before its next DIRECT connection there is refused, before any
/// handshake: an integer of 1 or more, or `"off"`. A source is one IPv4
/// address or one IPv6 /64, so every machine behind one address (one NAT,
/// one prefix) SHARES that endpoint's allowance: a busy household or office
/// counts as one source, and one flooding machine there also refuses its
/// neighbours. A relayed connection is not counted. A refused client sees
/// its connection attempt refused before any handshake (a QUIC connection
/// refusal: the dial fails; nothing names the cap). Both keys are read at
/// start and re-read on SIGUSR1, which touches nothing else
/// (rr-door-cap-reread-1). A cap turned on by a re-read counts only the
/// connections accepted after it: those a source already holds from while
/// it was off are not counted, so until they close that source can hold
/// them plus its share.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransportSection {
    /// The coordinator endpoint's cap. Absent: see
    /// [`COORDINATOR_CAP_WHEN_ABSENT`] (off).
    pub coordinator_per_source_live_conns: Option<CapSetting>,
    /// The snapshot door's cap; it matters only when the door's table is
    /// present. Absent: [`DOOR_CAP_WHEN_ABSENT`] (4).
    pub door_per_source_live_conns: Option<CapSetting>,
}

/// The per-source cap's setting: a share, or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapSetting {
    /// Live connections per source (1 or more).
    Share(std::num::NonZeroUsize),
    /// `"off"`: the accept path is the uncapped one.
    Off,
}

/// A bad value names what is allowed (an untagged enum's own error does not).
impl<'de> Deserialize<'de> for CapSetting {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Int(i64),
            Word(String),
        }
        const WANT: &str =
            "a per-source live-connection count is an integer of 1 or more, or \"off\"";
        match Raw::deserialize(d) {
            Ok(Raw::Int(n)) => usize::try_from(n)
                .ok()
                .and_then(std::num::NonZeroUsize::new)
                .map(Self::Share)
                .ok_or_else(|| D::Error::custom(format!("{WANT}; got {n}"))),
            Ok(Raw::Word(w)) if w == "off" => Ok(Self::Off),
            Ok(Raw::Word(w)) => Err(D::Error::custom(format!("{WANT}; got {w:?}"))),
            Err(_) => Err(D::Error::custom(WANT)),
        }
    }
}

/// What an ABSENT `coordinator_per_source_live_conns` means: off. A hosted
/// box's firewall keeps the coordinator's port closed, and the starvation run
/// of owed release-readiness/t9/43 did not support a share (ADR 0028's door
/// amendment, rule 7).
pub const COORDINATOR_CAP_WHEN_ABSENT: CapSetting = CapSetting::Off;

/// What an ABSENT `door_per_source_live_conns` means: on at 4
/// (rr-door-cap-default-1). Computed, not measured: a quarter of the door's
/// box-wide bound of 16 live connections ([`crate::door::DoorBounds`]),
/// where a join holds one connection for about 17 s of the door's own
/// deadlines (the 10 s read and 5 s answer deadlines, then up to 2 s
/// waiting for the submitter to close), plus its handshake and the door's
/// decision, which the door's deadlines do not cover.
pub const DOOR_CAP_WHEN_ABSENT: CapSetting =
    CapSetting::Share(std::num::NonZeroUsize::new(4).unwrap());

impl CapSetting {
    /// The transport's share (0 = off).
    pub fn share(self) -> usize {
        match self {
            Self::Share(n) => n.get(),
            Self::Off => 0,
        }
    }
}

/// The hosted box's two per-source counts, one per endpoint
/// (rr-door-cap-split-1): the coordinator endpoint binds with `coordinator`,
/// the snapshot door with `door`, so one address's connections on one never
/// spend its allowance on the other. Built once at start; SIGUSR1 re-sets
/// both shares in place.
#[derive(Debug, Clone)]
pub struct BoxCaps {
    /// The coordinator endpoint's count.
    pub coordinator: proxenos_ipc::SourceCap,
    /// The snapshot door's count.
    pub door: proxenos_ipc::SourceCap,
}

impl BoxCaps {
    /// Two separate counts, each at its key's share in force.
    pub fn from_config(config: &Config) -> Self {
        Self {
            coordinator: proxenos_ipc::SourceCap::new(config.coordinator_cap().share()),
            door: proxenos_ipc::SourceCap::new(config.door_cap().share()),
        }
    }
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

fn default_warming_secs() -> u64 {
    120
}

fn default_sweep_slack_secs() -> u64 {
    86_400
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
    /// Hosted multi-tenant entitlement mode (byzantion/10.2, ADR 0028). Absent
    /// ⇒ the single-mesh relay, byte-identical to pre-10.2. Present ⇒ the relay
    /// admits N phone-rooted meshes, each gated by a paid relay-voucher AND
    /// membership; requires `[coordinator]` (the slot-fill channel — enforced at
    /// startup in `run`).
    pub entitlement: Option<EntitlementSection>,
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

/// Hosted multi-tenant entitlement config (byzantion/10.2, ADR 0028). Present
/// on `[relay.entitlement]` turns the relay into a paid N-slot gate: admission
/// is a valid `tier=paid` relay-voucher for a phone-rooted mesh AND membership
/// in that mesh's verified snapshot. Absent ⇒ single-mesh, byte-identical.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntitlementSection {
    /// The pinned issuer public keys — raw 65-byte SEC1 P-256 files, loaded the
    /// same way as [`Config::root_pub`]. Plural for rotation: a voucher is
    /// admitted if ANY pinned issuer signed it.
    ///
    /// SOVEREIGNTY / FOOTGUN: this pins WHATEVER issuer the operator trusts,
    /// never a Proxenos-hardcoded one. Pinning your OWN issuer (with your own
    /// entitlement service) makes this the sovereign twin of the managed tier —
    /// own issuer, own service, zero Proxenos involvement. But pinning the
    /// Proxenos issuer key makes your box free infrastructure for every paying
    /// Proxenos mesh — pin your own.
    pub issuer_pubs: Vec<PathBuf>,
    /// Seconds a slot with EMPTY membership provisionally admits any
    /// voucher-valid connection so a seat can ride a relay connection to
    /// (re)publish its snapshot — the "warming" window (ADR 0028 decision 7).
    /// Default 120.
    #[serde(default = "default_warming_secs")]
    pub warming_secs: u64,
    /// Seconds past a slot's ratcheted entitlement horizon before the sweep
    /// disconnects its connections — the 24 h slack that absorbs one missed
    /// seat refresh cycle (ADR 0028 decision 7's {7 d / daily / 24 h} triple).
    /// Default 86400.
    #[serde(default = "default_sweep_slack_secs")]
    pub sweep_slack_secs: u64,
    /// The snapshot door (ADR 0028's door amendment). Absent ⇒ no door
    /// listener starts and nothing else changes. The per-source cap is NOT
    /// behind this table: it is `[transport]`'s.
    pub door: Option<DoorSection>,
}

/// `[relay.entitlement.door]`: the snapshot door's own endpoint.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorSection {
    /// The one UDP address the door binds (`0.0.0.0:<port>`), and no other.
    /// A joining machine dials the relay host's resolved address at the
    /// door's fixed port, the one the join step uses, so this port must be
    /// that port (not chosen yet: ADR 0028's door amendment records it when it
    /// is): port 0 is refused at load, and at the hosted relay's start for a
    /// `Config` built another way. The address serves its own family only (iroh's IPv6 sockets are
    /// v6-only; owed t9/59).
    pub bind: SocketAddr,
    /// The door's own deployment-INJECTED transport key (64 hex chars, mode
    /// 0600, owned by the user agora runs as), distinct from the
    /// coordinator's. Load-only, as the
    /// coordinator's: agora never generates an identity.
    pub transport_key: PathBuf,
}

/// The coordinator role's endpoint config.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoordinatorSection {
    /// The deployment-INJECTED transport key (64 hex chars, mode 0600, owned
    /// by the user agora runs as).
    /// Load-only: agora never generates its own identity — a fresh box
    /// silently minting a key would mint an identity nobody certified.
    pub transport_key: PathBuf,
    /// Home-relay URLs for the coordinator endpoint (typically agora's own
    /// relay half's public URL, so members reach the coord service through
    /// it). Empty = relays disabled (the LAN-coordinator config). A hosted
    /// relay takes at most one entry, its own: more are refused.
    #[serde(default)]
    pub relay_urls: Vec<String>,
    /// mDNS LAN discovery for the coordinator endpoint. Absent = ON for a
    /// single mesh (the relay-less LAN coordinator must be dialable without
    /// hints — members resolve it by mDNS); a public deploy (fsn1) sets
    /// `false`. Absent = OFF on a hosted relay, whose members come by the relay
    /// and whose coordinator's port stays closed (the README's rule).
    pub lan_discovery: Option<bool>,
}

impl Config {
    /// Read and parse the config file.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("read config {}: {e}", path.display()))?;
        let mut config: Self =
            toml::from_str(&text).map_err(|e| anyhow::anyhow!("parse {}: {e}", path.display()))?;
        config.path = Some(path.to_path_buf());
        config.refuse_a_door_at_port_0()?;
        config.refuse_a_second_hosted_relay_address()?;
        Ok(config)
    }

    /// The door's bind must be a fixed port: port 0 is refused. Called at
    /// load, so a loaded or re-read file is refused there, and at the hosted
    /// relay's start, so a `Config` built another way is refused before
    /// anything binds. The refusal names the file when there is one.
    pub(crate) fn refuse_a_door_at_port_0(&self) -> anyhow::Result<()> {
        if let Some(door) = self
            .relay
            .as_ref()
            .and_then(|r| r.entitlement.as_ref())
            .and_then(|e| e.door.as_ref())
            && door.bind.port() == 0
        {
            let file = self
                .path
                .as_ref()
                .map(|p| format!("{}: ", p.display()))
                .unwrap_or_default();
            anyhow::bail!(
                "{file}[relay.entitlement.door] bind = {}: the door needs a fixed port, the one \
                 joining machines dial; port 0 picks a new port at every start",
                door.bind
            );
        }
        Ok(())
    }

    /// A hosted relay names one relay address, its own: more than one entry
    /// in `[coordinator] relay_urls` is refused. The coordinator's endpoint
    /// is replaced by a count of what passes this box's own relay
    /// ([`crate::replace`]); what reaches it over a second relay is not
    /// counted. Called at load and at the hosted relay's start, like
    /// [`Self::refuse_a_door_at_port_0`]. A single-mesh relay is not asked.
    pub(crate) fn refuse_a_second_hosted_relay_address(&self) -> anyhow::Result<()> {
        let hosted = self.relay.as_ref().is_some_and(|r| r.entitlement.is_some());
        let entries = self.coordinator.as_ref().map_or(0, |c| c.relay_urls.len());
        if hosted && entries > 1 {
            let file = self
                .path
                .as_ref()
                .map(|p| format!("{}: ", p.display()))
                .unwrap_or_default();
            anyhow::bail!(
                "{file}[coordinator] relay_urls has {entries} entries: a hosted relay names one \
                 relay address, its own"
            );
        }
        Ok(())
    }

    /// The coordinator endpoint's cap in force: its `[transport]` key, or
    /// [`COORDINATOR_CAP_WHEN_ABSENT`] when the table or the key is absent.
    pub fn coordinator_cap(&self) -> CapSetting {
        self.transport
            .as_ref()
            .and_then(|t| t.coordinator_per_source_live_conns)
            .unwrap_or(COORDINATOR_CAP_WHEN_ABSENT)
    }

    /// The snapshot door's cap in force: its `[transport]` key, or
    /// [`DOOR_CAP_WHEN_ABSENT`] when the table or the key is absent.
    pub fn door_cap(&self) -> CapSetting {
        self.transport
            .as_ref()
            .and_then(|t| t.door_per_source_live_conns)
            .unwrap_or(DOOR_CAP_WHEN_ABSENT)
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
        assert!(
            relay.entitlement.is_none(),
            "entitlement absent = single-mesh, byte-identical"
        );
        assert!(cfg.coordinator.is_none(), "coordinator role off");
    }

    #[test]
    fn entitlement_section_parses_with_defaults_and_overrides() {
        // Defaults: warming 120, slack 86400 (ADR 0028 decision 7).
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:3340"
[relay.entitlement]
issuer_pubs = ["/etc/proxenos-agora/issuer.sec1"]
[coordinator]
transport_key = "/k"
"#,
        )
        .unwrap();
        let ent = cfg.relay.unwrap().entitlement.expect("entitlement on");
        assert_eq!(ent.issuer_pubs.len(), 1);
        assert_eq!(ent.warming_secs, 120);
        assert_eq!(ent.sweep_slack_secs, 86_400);

        // Explicit overrides + plural issuers (rotation).
        let cfg: Config = toml::from_str(
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:3340"
[relay.entitlement]
issuer_pubs = ["/a.sec1", "/b.sec1"]
warming_secs = 60
sweep_slack_secs = 172800
[coordinator]
transport_key = "/k"
"#,
        )
        .unwrap();
        let ent = cfg.relay.unwrap().entitlement.unwrap();
        assert_eq!(ent.issuer_pubs.len(), 2);
        assert_eq!(ent.warming_secs, 60);
        assert_eq!(ent.sweep_slack_secs, 172_800);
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
            // entitlement section
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:1"
[relay.entitlement]
issuer_pubs = ["/i.sec1"]
surprise = true
"#,
            // door section
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:1"
[relay.entitlement]
issuer_pubs = ["/i.sec1"]
[relay.entitlement.door]
bind = "0.0.0.0:443"
transport_key = "/d"
surprise = true
"#,
            // transport section
            r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[transport]
door_per_source_live_conns = 4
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

    const HOSTED: &str = r#"
root_pub = "/r.sec1"
boot_snapshot = "/s.bin"
[relay]
http_bind = "0.0.0.0:3340"
[relay.entitlement]
issuer_pubs = ["/i.sec1"]
[coordinator]
transport_key = "/k"
"#;

    /// The door's fixed port is refused as 0 (an ephemeral port is one no
    /// joining machine can dial, and start-up would succeed on it): at load,
    /// with the file's name, as before; and at the hosted relay's start for
    /// a `Config` built from text, which names no file (#867's first delta
    /// review).
    #[tokio::test]
    async fn a_door_bind_at_port_0_is_refused_at_load_and_at_the_hosted_start() {
        let dir = tempfile::tempdir().unwrap();
        let root_pub = dir.path().join("r.sec1");
        std::fs::write(&root_pub, b"r").unwrap();
        let door = |bind: &str| {
            format!(
                "root_pub = {root_pub:?}\nboot_snapshot = \"/s.bin\"\n[relay]\n\
                 http_bind = \"0.0.0.0:3340\"\n[relay.entitlement]\n\
                 issuer_pubs = [\"/i.sec1\"]\n[coordinator]\ntransport_key = \"/k\"\n\
                 [relay.entitlement.door]\nbind = \"{bind}\"\ntransport_key = \"/d\"\n"
            )
        };
        let refusal = "[relay.entitlement.door] bind = 0.0.0.0:0: the door needs a fixed port, \
                       the one joining machines dial; port 0 picks a new port at every start";
        let path = dir.path().join("agora.toml");
        std::fs::write(&path, door("0.0.0.0:0")).unwrap();
        let err = Config::load(&path).expect_err("port 0").to_string();
        assert_eq!(err, format!("{}: {refusal}", path.display()));
        let built: Config = toml::from_str(&door("0.0.0.0:0")).unwrap();
        let started = tokio::time::timeout(std::time::Duration::from_secs(10), crate::run(built))
            .await
            .expect("start-up returns before anything serves")
            .expect_err("port 0")
            .to_string();
        assert_eq!(started, refusal);
        std::fs::write(&path, door("0.0.0.0:443")).unwrap();
        Config::load(&path).expect("a fixed port loads");
    }

    /// A hosted relay names one relay address, its own: more than one entry
    /// in `[coordinator] relay_urls` is refused, the same one twice too. At
    /// load the refusal names the file; at the hosted relay's start, for a
    /// `Config` built from text, it names none. No entry and one entry load,
    /// and a single-mesh relay keeps its two.
    #[tokio::test]
    async fn a_hosted_relay_with_two_relay_addresses_is_refused_at_load_and_at_the_start() {
        const HOSTED_MODE: &str = "[relay.entitlement]\nissuer_pubs = [\"/i.sec1\"]\n";
        const OWN: &str = "\"https://relay.example.org\"";
        const TWO: &str = "\"https://relay.example.org\", \"https://other.example.org\"";
        const TWICE: &str = "\"https://relay.example.org\", \"https://relay.example.org\"";
        let dir = tempfile::tempdir().unwrap();
        let root_pub = dir.path().join("r.sec1");
        std::fs::write(&root_pub, b"r").unwrap();
        let config = |entitlement: &str, relay_urls: &str| {
            format!(
                "root_pub = {root_pub:?}\nboot_snapshot = \"/s.bin\"\n[relay]\n\
                 http_bind = \"0.0.0.0:3340\"\n{entitlement}[coordinator]\n\
                 transport_key = \"/k\"\nrelay_urls = [{relay_urls}]\n"
            )
        };
        let refusal = "[coordinator] relay_urls has 2 entries: a hosted relay names one relay \
                       address, its own";
        let path = dir.path().join("agora.toml");
        for two in [TWO, TWICE] {
            std::fs::write(&path, config(HOSTED_MODE, two)).unwrap();
            let err = Config::load(&path).expect_err("two entries").to_string();
            assert_eq!(err, format!("{}: {refusal}", path.display()));
        }
        let built: Config = toml::from_str(&config(HOSTED_MODE, TWO)).unwrap();
        let started = tokio::time::timeout(std::time::Duration::from_secs(10), crate::run(built))
            .await
            .expect("start-up returns before anything serves")
            .expect_err("two entries")
            .to_string();
        assert_eq!(started, refusal);
        for one_or_none in [OWN, ""] {
            std::fs::write(&path, config(HOSTED_MODE, one_or_none)).unwrap();
            Config::load(&path).expect("no entry and one entry load");
        }
        std::fs::write(&path, config("", TWO)).unwrap();
        Config::load(&path).expect("a single-mesh relay keeps its two");
    }

    #[test]
    fn the_door_table_is_absent_unless_written_and_parses_when_it_is() {
        let cfg: Config = toml::from_str(HOSTED).unwrap();
        let ent = cfg.relay.unwrap().entitlement.unwrap();
        assert!(ent.door.is_none(), "an existing hosted config has no door");
        let cfg: Config = toml::from_str(&format!(
            "{HOSTED}\n[relay.entitlement.door]\nbind = \"0.0.0.0:443\"\ntransport_key = \"/d\"\n"
        ))
        .unwrap();
        let door = cfg
            .relay
            .unwrap()
            .entitlement
            .unwrap()
            .door
            .expect("door on");
        assert_eq!(door.bind, "0.0.0.0:443".parse().unwrap());
        assert_eq!(door.transport_key, PathBuf::from("/d"));
        assert!(
            cfg.transport.is_none(),
            "the door's table does not set the cap"
        );
    }

    #[test]
    fn the_cap_is_its_own_key_a_share_or_off() {
        let with = |v: &str| toml::from_str::<Config>(&format!("{HOSTED}\n[transport]\n{v}\n"));
        let caps = |v: &str| {
            let cfg = with(v).unwrap();
            (cfg.coordinator_cap().share(), cfg.door_cap().share())
        };
        for key in [
            "coordinator_per_source_live_conns",
            "door_per_source_live_conns",
        ] {
            for bad in ["0", "-1", "\"on\"", "\"OFF\"", "2.5"] {
                let line = format!("{key} = {bad}");
                let err = with(&line).expect_err(&line).to_string();
                assert!(
                    err.contains("an integer of 1 or more, or \"off\""),
                    "{line}: the refusal does not say what is allowed: {err}"
                );
            }
        }
        // Each key sets its own endpoint's share, and only that one.
        assert_eq!(
            caps("coordinator_per_source_live_conns = 3\ndoor_per_source_live_conns = 7"),
            (3, 7)
        );
        assert_eq!(
            caps(
                "coordinator_per_source_live_conns = \"off\"\ndoor_per_source_live_conns = \"off\""
            ),
            (0, 0)
        );
        // An absent key: the door's is 4 (rr-door-cap-default-1); the
        // coordinator's is off (owed t9/43).
        assert_eq!(
            caps("coordinator_per_source_live_conns = 2"),
            (2, 4),
            "an absent door key means 4"
        );
        assert_eq!(
            caps("door_per_source_live_conns = 2"),
            (COORDINATOR_CAP_WHEN_ABSENT.share(), 2),
            "an absent coordinator key means COORDINATOR_CAP_WHEN_ABSENT"
        );
        assert_eq!(DOOR_CAP_WHEN_ABSENT.share(), 4);
        // The one key the two replace is refused, naming the two.
        let err = with("per_source_live_conns = 4")
            .expect_err("the old key")
            .to_string();
        assert!(
            err.contains("coordinator_per_source_live_conns")
                && err.contains("door_per_source_live_conns"),
            "the old key's refusal does not name the two keys: {err}"
        );
        let cfg: Config = toml::from_str(HOSTED).unwrap();
        assert!(cfg.transport.is_none());
        assert_eq!(
            (cfg.coordinator_cap(), cfg.door_cap()),
            (COORDINATOR_CAP_WHEN_ABSENT, DOOR_CAP_WHEN_ABSENT),
            "no [transport] table: both defaults"
        );
        assert!(
            cfg.relay.unwrap().entitlement.unwrap().door.is_none(),
            "the cap's table does not start a door"
        );
    }

    /// The beta ring's relay template loads through the real loader. Every
    /// table denies unknown keys, so a typo in the template would otherwise
    /// surface as a startup refusal on the beta relay host. Also pins the ring
    /// boundary the template exists for: hosted mode, with the beta issuer as
    /// its ONLY pin (`docs/future/0057`).
    #[test]
    fn beta_ring_template_loads() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/beta/agora-beta.toml");
        let cfg = Config::load(&path).unwrap();
        assert_eq!(cfg.policy(), VerifierPolicy::Production);
        assert!(
            cfg.coordinator.is_some(),
            "hosted mode requires [coordinator]"
        );
        let relay = cfg.relay.expect("relay role on");
        assert!(relay.tls.is_some(), "the beta relay serves ACME TLS");
        let ent = relay.entitlement.expect("hosted mode");
        assert_eq!(
            ent.issuer_pubs,
            vec![PathBuf::from("/etc/proxenos-agora-beta/issuer.pub")],
            "the beta relay pins the beta issuer and nothing else"
        );
    }
}
