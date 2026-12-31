// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Endpoint binding over the transport seam — shared by the daemon
//! supervisor and agora's coordinator half (byzantion/2.1), so the iroh
//! `SecretKey` never leaves this crate ([`TransportKey`]'s custody
//! discipline: no secret accessor outside the crate).

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use proxenos_ipc::{
    AdmissionHook, BindAddr, ExemptTransport, IrohTransport, MembershipView, Registrar,
    RegistrationExemption, SourceCap,
};
use proxenos_mesh_cert::AuthorizedSet;

use crate::keyfile::TransportKey;
use crate::supervisor::MeshStartError;

/// Bind an iroh endpoint on `alpns` with the mandatory [`AdmissionHook`]
/// over `authorized` (symmetric admission is structural — freeze item ④).
/// Empty `relay_urls` → `RelayMode::Disabled`; never the n0 default. The
/// caller chooses the posture source (byzantion/5.3): the supervisor passes
/// the installed effective ceiling — config `relay_urls` is bootstrap-only,
/// honored at installed epoch 0.
/// `lan_discovery = true` adds mDNS address lookup under
/// [`LAN_DISCOVERY_SERVICE_NAME`](crate::LAN_DISCOVERY_SERVICE_NAME) — the
/// ONE production service name (addressing only; admission unchanged).
///
/// `auth` is the byzantion/10.5a relay credential: the cached entitlement
/// voucher plus the managed-relay suffixes it applies to. It attaches to
/// suffix-matching URLs ONLY — a BYO or third-party relay in the same ceiling
/// never receives the seat's voucher.
pub async fn bind_endpoint(
    key: &TransportKey,
    alpns: Vec<Vec<u8>>,
    relay_urls: &[String],
    authorized: Arc<RwLock<AuthorizedSet>>,
    loopback_only: bool,
    lan_discovery: bool,
    auth: RelayAuth<'_>,
) -> Result<(IrohTransport, Registrar), MeshStartError> {
    let relay = relay_mode(relay_urls, auth)?;
    Ok(IrohTransport::bind(
        key.secret(),
        alpns,
        relay,
        AdmissionHook::new(authorized),
        loopback_only,
        lan_discovery.then_some(crate::LAN_DISCOVERY_SERVICE_NAME),
    )
    .await?)
}

/// Bind an iroh endpoint gated by an arbitrary [`MembershipView`] rather than a
/// single [`AuthorizedSet`] — the hosted multi-slot relay's coordinator
/// endpoint (byzantion/10.2), whose admission widens to "member of any
/// registered slot ∪ any endpoint while a slot warms" (ADR 0028 decision 7),
/// and agora's single-mesh coordinator endpoint. Each such view names its
/// exemption from the keyless rule, and `exemption` names why the endpoint's
/// accepted connections need no registration (coordinator-roles part 1).
/// Otherwise it differs from [`bind_endpoint`] in three things: it offers its
/// exemption's one protocol, it carries no relay credential, and it takes a
/// per-source cap (`source_cap`: the relay box's own for the hosted endpoint,
/// [`SourceCap::off`] for the single-mesh one). Agora passes its own config
/// list as `relay_urls`. The seat's path (seats,
/// supervisor) stays on [`bind_endpoint`], uncapped, which carries the rule
/// and returns a [`Registrar`].
pub async fn bind_endpoint_view(
    exemption: RegistrationExemption,
    key: &TransportKey,
    relay_urls: &[String],
    view: Arc<dyn MembershipView>,
    loopback_only: bool,
    lan_discovery: bool,
    source_cap: SourceCap,
) -> Result<ExemptTransport, MeshStartError> {
    // The hosted relay's own coordinator endpoint holds no voucher (it is
    // self-admitted structurally — hardening H2), so this half never carries
    // relay auth.
    let relay = relay_mode(relay_urls, RelayAuth::NONE)?;
    Ok(IrohTransport::bind_exempt(
        exemption,
        key.secret(),
        relay,
        view,
        if loopback_only {
            BindAddr::LoopbackOnly
        } else {
            BindAddr::Default
        },
        lan_discovery.then_some(crate::LAN_DISCOVERY_SERVICE_NAME),
        source_cap,
    )
    .await?)
}

/// Bind the hosted relay's snapshot door (ADR 0028's door amendment): its
/// own key, a fixed `bind` address, ONE protocol name, no relay and no
/// discovery (it is reached directly, and a member of no mesh), the relay
/// box's per-source cap, and `view` (the door admits any handshake). Its QUIC
/// limits fit a request of at most `request_cap` bytes, and it maps no port
/// ([`IrohTransport::bind_door`]).
pub async fn bind_door_endpoint(
    key: &TransportKey,
    view: Arc<dyn MembershipView>,
    bind: SocketAddr,
    source_cap: SourceCap,
    request_cap: usize,
) -> Result<ExemptTransport, MeshStartError> {
    Ok(IrohTransport::bind_door(key.secret(), view, bind, source_cap, request_cap).await?)
}

/// Bind loopback-only with explicit-hints dialing (the hermetic-test
/// posture; relays disabled).
pub async fn bind_endpoint_local(
    key: &TransportKey,
    alpns: Vec<Vec<u8>>,
    authorized: Arc<RwLock<AuthorizedSet>>,
) -> Result<(IrohTransport, Registrar), MeshStartError> {
    Ok(IrohTransport::bind_local(key.secret(), alpns, AdmissionHook::new(authorized)).await?)
}

/// The seat's relay credential (byzantion/10.5a) — the cached entitlement
/// voucher and the suffixes naming which relays are Proxenos-managed.
///
/// Borrowed rather than owned: the token lives in the supervisor's config for
/// the length of a bind call, and a voucher is not a secret the way a signing
/// key is (it is a bearer credential the relay itself minted a proof for), but
/// it is still narrow-scoped by construction — one call, one attachment.
#[derive(Debug, Clone, Copy, Default)]
pub struct RelayAuth<'a> {
    /// The base64url voucher token, absent when none is cached.
    pub token: Option<&'a str>,
    /// Host suffixes identifying Proxenos-managed relays. Empty ⇒ the token
    /// attaches nowhere, which is the correct fail-closed reading: a seat that
    /// cannot name a managed relay must not hand its voucher to an arbitrary
    /// one.
    pub managed_suffixes: &'a [String],
}

impl RelayAuth<'_> {
    /// No credential — every non-seat bind (agora's coordinator half, the
    /// hermetic helpers) and any seat with no cached voucher.
    pub const NONE: Self = Self {
        token: None,
        managed_suffixes: &[],
    };

    /// Whether `url` names a Proxenos-managed relay this token may ride.
    pub(crate) fn attaches_to(&self, url: &iroh::RelayUrl) -> bool {
        self.token.is_some_and(|token| !token.is_empty())
            && url
                .host_str()
                .is_some_and(|host| host_under_suffix(host, self.managed_suffixes))
    }
}

/// Whether `host` IS, or sits beneath, one of `suffixes`.
///
/// The ONE managed-relay matching rule (byzantion/10.5a) — shared by the
/// supervisor's attach decision and the daemon's dormancy gate, because two
/// copies of a security-relevant boundary rule drift.
///
/// Matching is on the HOST, so a lookalike path or query can never smuggle a
/// suffix in, and it is label-anchored: `relay.example` matches both itself
/// (mint publishes bare-suffix relays) and `fsn1.relay.example`, but NOT
/// `evilrelay.example` — the character before the suffix must be a label
/// separator. An empty suffix matches nothing, so an empty configured list is
/// the fail-closed "no managed relays" posture rather than a wildcard.
pub fn host_under_suffix(host: &str, suffixes: &[String]) -> bool {
    let host = host.to_ascii_lowercase();
    suffixes.iter().any(|suffix| {
        let suffix = suffix.trim_start_matches('.').to_ascii_lowercase();
        !suffix.is_empty()
            && (host == suffix
                || host
                    .strip_suffix(&suffix)
                    .is_some_and(|head| head.ends_with('.')))
    })
}

/// [`host_under_suffix`] over a raw relay URL string — the daemon's entry
/// point, where relay URLs are still config text rather than parsed
/// [`iroh::RelayUrl`]s. An unparseable URL matches nothing (fail closed).
pub fn relay_url_is_managed(raw: &str, suffixes: &[String]) -> bool {
    raw.parse::<iroh::RelayUrl>()
        .ok()
        .and_then(|url| url.host_str().map(|h| host_under_suffix(h, suffixes)))
        .unwrap_or(false)
}

/// A relay voucher's payload, decoded WITHOUT verification (byzantion/10.5a).
/// The seat pins no issuer key, so it cannot verify one and does not pretend
/// to: nothing read from this is authority. Its readers are the tier badge,
/// [`CachedVoucher::of`] and the supervisor's rule for an endpoint rebind.
pub(crate) fn decode_voucher_payload(
    token: &str,
) -> Option<proxenos_mesh_cert::RelayVoucherPayload> {
    use prost::Message as _;
    let voucher = proxenos_mesh_cert::decode_token(token).ok()?;
    proxenos_mesh_cert::RelayVoucherPayload::decode(voucher.payload.as_slice()).ok()
}

/// What a seat's cached relay voucher is to this mesh (R4b,
/// `docs/future/0215`) — judged ONCE, by `MeshSupervisor::start` against the
/// root bytes it pinned. Only [`Kept`](Self::Kept) rides the first bind; the
/// daemon acts on the verdict ([`VoucherJudgment`]) and never judges again, so
/// the credential presented and the cache file kept cannot disagree.
///
/// Decode-only, NOT verification: a forged token can claim any root and is
/// judged `Kept`. That is safe because the verdict only ever NARROWS what a
/// seat presents — it keeps a credential that cannot be for this mesh off the
/// wire, and admits nothing; the relay stays the verifier.
///
/// The root match is byte equality, the exact join: agora seats a voucher in
/// the slot keyed by `root_pub_hash` of the payload's root and resolves a
/// seat's coordinator fetch by `root_pub_hash` of the seat's pinned root, so
/// equal bytes are the one case in which the slot the voucher opens is the
/// slot the fetch finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachedVoucher {
    /// No voucher is cached (an empty or whitespace-only token is none, as the
    /// daemon's cache read and the attach treat it).
    Absent,
    /// It names the pinned root, and rides the first bind.
    Kept,
    /// It decodes and names another root (or none) — what a root switch that
    /// kept the endpoint key leaves behind. Never presented.
    OtherRoot,
    /// It does not decode, so it claims no root. Never presented.
    Undecodable,
}

impl CachedVoucher {
    /// Judge the cached `token` against the pinned `root_pub_sec1`.
    pub fn of(token: Option<&str>, root_pub_sec1: &[u8]) -> Self {
        let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
            return Self::Absent;
        };
        match decode_voucher_payload(token) {
            None => Self::Undecodable,
            Some(payload) if payload.root_pub_sec1 == root_pub_sec1 => Self::Kept,
            Some(_) => Self::OtherRoot,
        }
    }
}

/// What `MeshSupervisor::start` settled about the cached relay voucher, for the
/// daemon's voucher refresh (R4b, `docs/future/0215`): ONE value from ONE
/// supervisor (`MeshSupervisor::voucher_judgment`), so the root the refresh
/// fetches for, the verdict and the token it judged never come from two
/// places.
#[derive(Clone, PartialEq, Eq)]
pub struct VoucherJudgment {
    /// The pinned root (SEC1) `start` read: the bytes the verdict was judged
    /// against, and the root the refresh task fetches a voucher for.
    pub root_pub_sec1: Vec<u8>,
    /// The verdict on the cached voucher.
    pub verdict: CachedVoucher,
    /// The token judged, trimmed, kept ONLY for a verdict that is not
    /// presented ([`OtherRoot`](CachedVoucher::OtherRoot),
    /// [`Undecodable`](CachedVoucher::Undecodable)). The daemon removes the
    /// cache file only while it still holds exactly this token — removal by
    /// identity, not by a second judgment — so a cache rewritten since start
    /// is never deleted on another file's verdict.
    pub judged_token: Option<String>,
}

impl std::fmt::Debug for VoucherJudgment {
    /// Redacts the token: it is a bearer credential, never log material.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoucherJudgment")
            .field("root_pub_sec1", &proxenos_types::hex(&self.root_pub_sec1))
            .field("verdict", &self.verdict)
            .field(
                "judged_token",
                &self.judged_token.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// Parse configured relay URLs into the iroh relay posture. Relay names are
/// configuration, never compiled in. `auth`'s token attaches per-URL to
/// managed relays only (byzantion/10.5a).
pub(crate) fn relay_mode(
    relay_urls: &[String],
    auth: RelayAuth<'_>,
) -> Result<iroh::RelayMode, MeshStartError> {
    if relay_urls.is_empty() {
        return Ok(iroh::RelayMode::Disabled);
    }
    let mut configs = Vec::with_capacity(relay_urls.len());
    for raw in relay_urls {
        let url: iroh::RelayUrl = raw
            .parse()
            .map_err(|e| MeshStartError::RelayUrl(format!("{raw:?}: {e}")))?;
        let config = iroh::RelayConfig::from(url.clone());
        configs.push(match auth.token {
            Some(token) if auth.attaches_to(&url) => config.with_auth_token(token),
            _ => config,
        });
    }
    Ok(iroh::RelayMode::Custom(iroh::RelayMap::from_iter(configs)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> iroh::RelayUrl {
        s.parse().expect("test relay url")
    }

    fn auth<'a>(token: &'a str, suffixes: &'a [String]) -> RelayAuth<'a> {
        RelayAuth {
            token: Some(token),
            managed_suffixes: suffixes,
        }
    }

    #[test]
    fn the_token_attaches_to_managed_relays_only() {
        let suffixes = vec!["relay.proxenos.systems".to_string()];
        let a = auth("tok", &suffixes);
        assert!(a.attaches_to(&url("https://fsn1.relay.proxenos.systems")));
        // The bare suffix is itself a managed relay.
        assert!(a.attaches_to(&url("https://relay.proxenos.systems")));
        // Case is normalized on both sides (mint signs canonical, hosts are
        // case-insensitive).
        assert!(a.attaches_to(&url("https://FSN1.Relay.Proxenos.Systems")));
        // A BYO relay in the same ceiling never receives the voucher.
        assert!(!a.attaches_to(&url("https://relay.example.org")));
    }

    #[test]
    fn suffix_matching_respects_the_label_boundary() {
        let suffixes = vec!["relay.proxenos.systems".to_string()];
        let a = auth("tok", &suffixes);
        // The trap a naive `ends_with` falls into: an attacker-registered host
        // that merely ENDS with the suffix bytes.
        assert!(!a.attaches_to(&url("https://evilrelay.proxenos.systems")));
        assert!(!a.attaches_to(&url("https://notrelay.proxenos.systems")));
    }

    #[test]
    fn an_absent_or_empty_credential_attaches_nowhere() {
        let suffixes = vec!["relay.proxenos.systems".to_string()];
        let managed = url("https://fsn1.relay.proxenos.systems");
        assert!(!RelayAuth::NONE.attaches_to(&managed));
        assert!(!auth("", &suffixes).attaches_to(&managed));
        // A token with no configured suffixes has nowhere legitimate to go;
        // fail closed rather than attach broadly.
        assert!(!auth("tok", &[]).attaches_to(&managed));
    }

    #[test]
    fn relay_mode_attaches_per_url_and_leaves_byo_bare() {
        let suffixes = vec!["relay.proxenos.systems".to_string()];
        let urls = vec![
            "https://fsn1.relay.proxenos.systems".to_string(),
            "https://byo.example.org".to_string(),
        ];
        let mode = relay_mode(&urls, auth("tok", &suffixes)).expect("relay mode");
        let iroh::RelayMode::Custom(map) = mode else {
            panic!("expected a custom relay map");
        };
        let managed = map
            .get(&url("https://fsn1.relay.proxenos.systems"))
            .expect("managed relay present");
        assert_eq!(managed.auth_token.as_deref(), Some("tok"));
        let byo = map
            .get(&url("https://byo.example.org"))
            .expect("byo relay present");
        assert_eq!(byo.auth_token, None, "a BYO relay never carries the token");
    }

    #[test]
    fn no_relays_is_disabled_and_a_bad_url_refuses() {
        assert!(matches!(
            relay_mode(&[], RelayAuth::NONE),
            Ok(iroh::RelayMode::Disabled)
        ));
        assert!(matches!(
            relay_mode(&["not a url".to_string()], RelayAuth::NONE),
            Err(MeshStartError::RelayUrl(_))
        ));
    }

    /// The verdict and the tier badge read one payload out of a token: both go
    /// through `decode_voucher_payload`, which is exactly the public mesh-cert
    /// decode (the `root_screen` binary judges through the public API).
    #[test]
    fn the_verdict_and_the_tier_badge_share_one_decoder() {
        use prost::Message as _;
        let root = proxenos_mesh_cert::MeshRoot::generate().root_public_sec1();
        let minted = proxenos_mesh_cert::encode_token(
            &proxenos_mesh_cert::mint_voucher(
                &proxenos_mesh_cert::VoucherIssuerKey::generate(),
                proxenos_mesh_cert::RelayVoucherPayload {
                    format_version: 0, // stamped by mint
                    root_pub_sec1: root.clone(),
                    tier: proxenos_mesh_cert::VOUCHER_TIER_PREMIUM,
                    issued_at_unix: 1_000,
                    expires_at_unix: 2_000,
                    issuer_key_id: vec![], // stamped by mint
                },
            )
            .unwrap(),
        );
        let decoded = decode_voucher_payload(&minted).expect("minted decodes");
        assert_eq!(decoded.root_pub_sec1, root);
        assert_eq!(
            proxenos_mesh_cert::RelayVoucherPayload::decode(
                proxenos_mesh_cert::decode_token(&minted)
                    .unwrap()
                    .payload
                    .as_slice()
            )
            .unwrap(),
            decoded
        );
        assert_eq!(CachedVoucher::of(Some(&minted), &root), CachedVoucher::Kept);
    }
}
