// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The seat's relay-entitlement half (byzantion/10.5a, ADR 0028): fetch a
//! voucher for this mesh's root, cache it, and hand it to the supervisor,
//! which attaches it to Proxenos-managed relays only.
//!
//! **Dormancy is the default posture.** The task makes ZERO HTTP calls unless
//! a managed-suffix relay is actually in play — either in the seat's effective
//! ceiling, or (contract resolution 1) in config `relay_urls` while the
//! bootstrap window is open, because at installed epoch 0 the ceiling is not
//! yet active and `effective` is empty. Without that clause a fresh seat would
//! stay dormant forever and never fetch the voucher it needs to reach its
//! coordinator. A LAN-only or pure-BYO seat names no managed relay in either
//! place and therefore still makes no call at all (contract 8).
//!
//! **The failure posture SPLITS** (ADR 0028 decision 7). A TYPED refusal —
//! the service answered, and the answer is "this root has no active
//! subscription" — backs off to the ordinary daily cadence, quietly: that is
//! the steady state of every non-subscriber whose ceiling happens to contain a
//! managed relay, and hourly logging of it would be noise about a settled
//! fact. A TRANSPORT failure retries hourly, because a paying mesh needs the
//! headroom: 7-day vouchers against hourly retries is roughly six days of
//! entitlement-service outage before a paying mesh blips.
//!
//! The voucher is a bearer credential, not a secret in the signing-key sense —
//! it entitles relay transit for one mesh and nothing else — so the cache is
//! an ordinary file. It is still written atomically (temp + rename): a
//! half-written cache read at the next startup would bind with a malformed
//! token and eat a deny.

use std::path::{Path, PathBuf};
use std::time::Duration;

use proxenos_mesh::RelayAuthClient;
use tokio_util::sync::CancellationToken;

use crate::config::MeshEntitlementConfig;

/// Where the fetched voucher is cached, under `<state_dir>/mesh/`.
const VOUCHER_CACHE_FILE: &str = "voucher.b64";

/// The default entitlement service. Configuration, not a compiled-in
/// dependency: a self-hoster points this at their own.
const DEFAULT_ENTITLEMENT_URL: &str = "https://entitlement.proxenos.systems";

/// The default managed-relay suffix — the relays Proxenos operates.
const DEFAULT_MANAGED_SUFFIX: &str = "relay.proxenos.systems";

/// Steady-state refresh cadence (ADR 0028 decision 7's daily half).
const DEFAULT_REFRESH_SECS: u64 = 86_400;

/// Floor on the refresh cadence — a misconfigured `refresh_secs = 1` must not
/// turn a fleet into a flood.
const MIN_REFRESH_SECS: u64 = 60;

/// Retry cadence after a TRANSPORT failure (the service was unreachable).
const TRANSPORT_RETRY_SECS: u64 = 3_600;

/// Request/response timeout for one fetch. Generous — this is a background
/// refresh with a week of validity behind it, so a slow answer beats a retry.
const FETCH_TIMEOUT_SECS: u64 = 30;

/// The resolved `[mesh.entitlement]` table. Pure — no I/O, no clock.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub url: String,
    pub managed_suffixes: Vec<String>,
    pub refresh_secs: u64,
}

impl Settings {
    /// Resolve the table's defaults. An ABSENT table resolves identically to a
    /// present-and-empty one: the table selects a service and names suffixes,
    /// it does not switch the feature on. What switches the feature on is a
    /// managed relay actually appearing in the seat's posture.
    pub fn resolve(table: Option<&MeshEntitlementConfig>) -> Self {
        let url = table
            .and_then(|t| t.url.clone())
            .unwrap_or_else(|| DEFAULT_ENTITLEMENT_URL.to_string());
        let managed_suffixes = table
            .and_then(|t| t.managed_suffixes.clone())
            .unwrap_or_else(|| vec![DEFAULT_MANAGED_SUFFIX.to_string()]);
        let refresh_secs = table
            .and_then(|t| t.refresh_secs)
            .unwrap_or(DEFAULT_REFRESH_SECS)
            .max(MIN_REFRESH_SECS);
        Self {
            url,
            managed_suffixes,
            refresh_secs,
        }
    }
}

/// Read the cached voucher, if one is there and looks like a token.
///
/// Deliberately not verified: the seat pins no issuer key, so it could not
/// verify one, and a token the relay rejects is not the seat's mistake to
/// diagnose. The only screening is emptiness — an empty file would attach an
/// empty bearer credential, which reads to the relay as a malformed voucher
/// rather than as none.
pub fn read_cached_voucher(mesh_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(mesh_dir.join(VOUCHER_CACHE_FILE)).ok()?;
    let token = raw.trim().to_string();
    (!token.is_empty()).then_some(token)
}

/// Write the voucher cache atomically (temp + rename within the same
/// directory, so the rename is a same-filesystem swap).
pub fn write_cached_voucher(mesh_dir: &Path, token: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(mesh_dir)?;
    let final_path = mesh_dir.join(VOUCHER_CACHE_FILE);
    let temp_path = mesh_dir.join(format!("{VOUCHER_CACHE_FILE}.tmp"));
    std::fs::write(&temp_path, token)?;
    std::fs::rename(&temp_path, &final_path)
}

/// The seat's relay posture, as far as the dormancy gate cares.
#[derive(Debug, Clone, PartialEq)]
pub struct Posture {
    /// Installed epoch 0 — the ceiling is not active and config `relay_urls`
    /// governs the bind.
    pub bootstrap_active: bool,
    /// The effective ceiling's relay URLs (authorized ∩ selected).
    pub effective: Vec<String>,
    /// Config `relay_urls` — consulted ONLY while `bootstrap_active`.
    pub bootstrap_urls: Vec<String>,
}

/// Contract resolution 1: does any Proxenos-managed relay appear where this
/// seat would actually bind?
///
/// The suffix rule is `proxenos_mesh`'s, not a second copy — the supervisor
/// decides where a voucher ATTACHES with the same function, so the gate and
/// the attach can never disagree about what "managed" means.
pub fn should_fetch(posture: &Posture, managed_suffixes: &[String]) -> bool {
    let candidates: &[String] = if posture.bootstrap_active {
        &posture.bootstrap_urls
    } else {
        &posture.effective
    };
    candidates
        .iter()
        .any(|url| proxenos_mesh::relay_url_is_managed(url, managed_suffixes))
}

/// What one fetch attempt produced.
#[derive(Debug, PartialEq)]
enum FetchOutcome {
    /// A voucher was minted for this root.
    Minted(String),
    /// The service answered and declined — no active subscription for this
    /// root, or the root is unknown to it. A settled fact, not an error.
    Refused(&'static str),
    /// The service could not be reached, or answered unusably.
    Unreachable(String),
}

impl FetchOutcome {
    /// The delay before the next attempt (ADR 0028 decision 7's split).
    fn next_delay(&self, settings: &Settings) -> Duration {
        match self {
            // A mint and a typed refusal are both ANSWERS: the subscription
            // state is what it is, and the next scheduled refresh is when it
            // could next differ.
            Self::Minted(_) | Self::Refused(_) => Duration::from_secs(settings.refresh_secs),
            // Unreachable is not an answer. Retry sooner — a paying mesh is
            // burning voucher validity while the service is down.
            Self::Unreachable(_) => {
                Duration::from_secs(TRANSPORT_RETRY_SECS.min(settings.refresh_secs))
            }
        }
    }
}

/// POST the full SEC1 root key and read back a voucher.
async fn fetch_once(client: &reqwest::Client, url: &str, root_pub_sec1: &[u8]) -> FetchOutcome {
    // The full 65-byte key, never the hash: the hash preimage IS the auth bar
    // at this endpoint (a leaked bare fingerprint cannot fetch), and the
    // service derives the store key itself with the one recorded recipe.
    let body = serde_json::json!({ "root_pub_sec1": proxenos_types::hex(root_pub_sec1) });
    let endpoint = format!("{}/v1/voucher", url.trim_end_matches('/'));
    let response = match client.post(&endpoint).json(&body).send().await {
        Ok(r) => r,
        Err(e) => return FetchOutcome::Unreachable(e.to_string()),
    };
    let status = response.status();
    if status.is_success() {
        #[derive(serde::Deserialize)]
        struct VoucherResponse {
            token: String,
        }
        return match response.json::<VoucherResponse>().await {
            Ok(v) if !v.token.is_empty() => FetchOutcome::Minted(v.token),
            Ok(_) => FetchOutcome::Unreachable("empty token in a 200 response".into()),
            Err(e) => FetchOutcome::Unreachable(format!("undecodable voucher response: {e}")),
        };
    }
    match status.as_u16() {
        // The two typed refusal arms entitlementd distinguishes: the root is
        // unknown to the store (404), or rows exist but none entitles now
        // (403). Both are settled answers.
        404 => FetchOutcome::Refused("unknown_root"),
        403 => FetchOutcome::Refused("subscription_inactive"),
        // Everything else — 429, 5xx, a proxy's error page — is a transport
        // problem wearing an HTTP status. Retry on the short cadence.
        other => FetchOutcome::Unreachable(format!("HTTP {other}")),
    }
}

/// The daemon's periodic voucher refresh (byzantion/10.5a).
///
/// `posture` reads the seat's live relay posture each pass — the dormancy gate
/// must track a ceiling that changes under it, so it is re-evaluated per pass
/// rather than decided once at startup. `forced` is H7's wake channel: an
/// `entitlement:` deny observed by the supervisor lands here and skips the
/// remaining backoff exactly once per relay per 10 minutes.
pub async fn refresh_task<F, Fut>(
    settings: Settings,
    mesh_dir: PathBuf,
    root_pub_sec1: Vec<u8>,
    relay_auth: RelayAuthClient,
    posture: F,
    mut forced: tokio::sync::mpsc::Receiver<()>,
    shutdown: CancellationToken,
) where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Option<Posture>>,
{
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(target: "mesh", error = %e, "entitlement client unavailable; no voucher refresh");
            return;
        }
    };
    // The immediate-first-pass idiom (reconcile_pools' shape): a seat that
    // just restarted with an expiring cached voucher should refresh now, not
    // in a day.
    let mut delay = Duration::from_secs(0);
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = tokio::time::sleep(delay) => {}
            // H7: a deny cuts the wait short. The supervisor already
            // rate-limited it per relay, so this arm needs no bookkeeping.
            got = forced.recv() => {
                if got.is_none() {
                    break;
                }
                tracing::debug!(target: "mesh", "voucher refresh forced by an entitlement deny");
            }
        }
        delay = Duration::from_secs(settings.refresh_secs);

        // Dormancy (contract resolution 1). Re-checked every pass: a ceremony
        // that adds a managed relay must start the fetches, and one that
        // removes the last managed relay must stop them.
        let Some(posture) = posture().await else {
            // The supervisor is gone or not answering; nothing to serve a
            // voucher to.
            continue;
        };
        if !should_fetch(&posture, &settings.managed_suffixes) {
            tracing::debug!(
                target: "mesh",
                bootstrap = posture.bootstrap_active,
                "no managed relay in this seat's posture; entitlement dormant"
            );
            continue;
        }

        match fetch_once(&client, &settings.url, &root_pub_sec1).await {
            FetchOutcome::Minted(token) => {
                if let Err(e) = write_cached_voucher(&mesh_dir, &token) {
                    // The live install still happens: a seat that cannot
                    // write its cache should relay TODAY and merely lose the
                    // credential across a restart.
                    tracing::warn!(target: "mesh", error = %e, "voucher cache write failed");
                }
                relay_auth.set(Some(token)).await;
                tracing::info!(target: "mesh", "relay voucher refreshed");
            }
            FetchOutcome::Refused(reason) => {
                // Quiet and daily: this is the settled state of an unpaid
                // mesh, not an incident.
                tracing::debug!(target: "mesh", reason, "entitlement service declined; no voucher");
                delay = FetchOutcome::Refused(reason).next_delay(&settings);
            }
            FetchOutcome::Unreachable(why) => {
                let outcome = FetchOutcome::Unreachable(why);
                delay = outcome.next_delay(&settings);
                let FetchOutcome::Unreachable(why) = outcome else {
                    unreachable!()
                };
                tracing::warn!(
                    target: "mesh",
                    error = %why,
                    retry_secs = delay.as_secs(),
                    "entitlement fetch failed; retrying"
                );
            }
        }
    }
    tracing::debug!(target: "mesh", "voucher refresh task stopped");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suffixes() -> Vec<String> {
        vec!["relay.proxenos.systems".to_string()]
    }

    #[test]
    fn an_absent_table_resolves_to_the_documented_defaults() {
        let s = Settings::resolve(None);
        assert_eq!(s.url, DEFAULT_ENTITLEMENT_URL);
        assert_eq!(s.managed_suffixes, vec![DEFAULT_MANAGED_SUFFIX.to_string()]);
        assert_eq!(s.refresh_secs, DEFAULT_REFRESH_SECS);
    }

    #[test]
    fn a_present_table_overrides_and_the_cadence_is_floored() {
        let s = Settings::resolve(Some(&MeshEntitlementConfig {
            url: Some("https://ent.example".into()),
            managed_suffixes: Some(vec!["relay.example".into()]),
            refresh_secs: Some(1),
        }));
        assert_eq!(s.url, "https://ent.example");
        assert_eq!(s.managed_suffixes, vec!["relay.example".to_string()]);
        assert_eq!(s.refresh_secs, MIN_REFRESH_SECS, "a flood is clamped away");

        // An EMPTY suffix list is the explicit no-managed-relays posture, and
        // must not fall back to the default (which would attach a voucher the
        // operator asked not to send).
        let s = Settings::resolve(Some(&MeshEntitlementConfig {
            url: None,
            managed_suffixes: Some(vec![]),
            refresh_secs: None,
        }));
        assert!(s.managed_suffixes.is_empty());
    }

    /// Contract 8: a LAN-only or pure-BYO seat makes zero entitlement calls.
    #[test]
    fn a_seat_with_no_managed_relay_stays_dormant() {
        let lan_only = Posture {
            bootstrap_active: false,
            effective: vec![],
            bootstrap_urls: vec!["https://fsn1.relay.proxenos.systems".into()],
        };
        assert!(
            !should_fetch(&lan_only, &suffixes()),
            "an installed LAN-only ceiling ignores config relay_urls entirely"
        );

        let byo = Posture {
            bootstrap_active: false,
            effective: vec!["https://relay.example.org".into()],
            bootstrap_urls: vec![],
        };
        assert!(!should_fetch(&byo, &suffixes()));

        // No configured suffixes: nothing can ever match.
        let managed = Posture {
            bootstrap_active: false,
            effective: vec!["https://fsn1.relay.proxenos.systems".into()],
            bootstrap_urls: vec![],
        };
        assert!(!should_fetch(&managed, &[]));
    }

    /// Contract resolution 1: the bootstrap clause. Without it a fresh seat
    /// stays dormant forever — at installed epoch 0 the ceiling is inactive
    /// and `effective` is empty, so the ceiling test alone can never fire.
    #[test]
    fn the_bootstrap_window_reads_config_relay_urls() {
        let fresh = Posture {
            bootstrap_active: true,
            effective: vec![],
            bootstrap_urls: vec!["https://fsn1.relay.proxenos.systems".into()],
        };
        assert!(should_fetch(&fresh, &suffixes()));

        // Bootstrapping against a BYO relay is still dormant.
        let fresh_byo = Posture {
            bootstrap_active: true,
            effective: vec![],
            bootstrap_urls: vec!["https://relay.example.org".into()],
        };
        assert!(!should_fetch(&fresh_byo, &suffixes()));
    }

    #[test]
    fn an_installed_ceiling_with_a_managed_relay_fetches() {
        let installed = Posture {
            bootstrap_active: false,
            effective: vec![
                "https://relay.example.org".into(),
                "https://fsn1.relay.proxenos.systems".into(),
            ],
            bootstrap_urls: vec![],
        };
        assert!(should_fetch(&installed, &suffixes()));
    }

    #[test]
    fn suffix_matching_respects_the_label_boundary() {
        let lookalike = Posture {
            bootstrap_active: false,
            effective: vec!["https://evilrelay.proxenos.systems".into()],
            bootstrap_urls: vec![],
        };
        assert!(!should_fetch(&lookalike, &suffixes()));

        // The bare suffix is itself a managed relay.
        let bare = Posture {
            bootstrap_active: false,
            effective: vec!["https://relay.proxenos.systems".into()],
            bootstrap_urls: vec![],
        };
        assert!(should_fetch(&bare, &suffixes()));
    }

    /// ADR 0028 decision 7: a typed refusal is an ANSWER (daily, quiet); an
    /// unreachable service is not (hourly, so a paying mesh keeps its
    /// headroom).
    #[test]
    fn the_backoff_splits_typed_refusal_from_transport_failure() {
        let settings = Settings::resolve(None);
        assert_eq!(
            FetchOutcome::Refused("subscription_inactive").next_delay(&settings),
            Duration::from_secs(DEFAULT_REFRESH_SECS)
        );
        assert_eq!(
            FetchOutcome::Minted("tok".into()).next_delay(&settings),
            Duration::from_secs(DEFAULT_REFRESH_SECS)
        );
        assert_eq!(
            FetchOutcome::Unreachable("connection refused".into()).next_delay(&settings),
            Duration::from_secs(TRANSPORT_RETRY_SECS)
        );

        // The retry never OVERSHOOTS a deliberately short cadence: a test or
        // dev loop asking for 60 s must not be pushed out to an hour.
        let brisk = Settings {
            refresh_secs: 60,
            ..Settings::resolve(None)
        };
        assert_eq!(
            FetchOutcome::Unreachable("down".into()).next_delay(&brisk),
            Duration::from_secs(60)
        );
    }

    #[test]
    fn the_cache_round_trips_and_screens_empties() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        assert_eq!(
            read_cached_voucher(&mesh_dir),
            None,
            "absent = no credential"
        );

        write_cached_voucher(&mesh_dir, "dG9rZW4").unwrap();
        assert_eq!(read_cached_voucher(&mesh_dir).as_deref(), Some("dG9rZW4"));
        assert!(
            !mesh_dir.join(format!("{VOUCHER_CACHE_FILE}.tmp")).exists(),
            "the temp file is renamed away, never left behind"
        );

        // A trailing newline (an operator's editor) is not a different token.
        std::fs::write(mesh_dir.join(VOUCHER_CACHE_FILE), "dG9rZW4\n").unwrap();
        assert_eq!(read_cached_voucher(&mesh_dir).as_deref(), Some("dG9rZW4"));

        // An empty cache is NO credential, not an empty one: an empty bearer
        // token reads to the relay as a malformed voucher.
        std::fs::write(mesh_dir.join(VOUCHER_CACHE_FILE), "   \n").unwrap();
        assert_eq!(read_cached_voucher(&mesh_dir), None);
    }

    #[test]
    fn a_rewrite_replaces_the_previous_cache() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        write_cached_voucher(&mesh_dir, "first").unwrap();
        write_cached_voucher(&mesh_dir, "second").unwrap();
        assert_eq!(read_cached_voucher(&mesh_dir).as_deref(), Some("second"));
    }
}
