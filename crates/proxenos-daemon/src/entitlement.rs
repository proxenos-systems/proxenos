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
//! it entitles relay transit for one mesh and nothing else — so a cache that
//! others can read never stops the seat. On Windows it is closed to them at
//! start and at each write (`docs/future/0306`); elsewhere the state directory's
//! `0700` does that. It is written atomically (temp + rename): a half-written
//! cache read at the next startup would bind with a malformed token and eat a
//! deny.

use std::path::{Path, PathBuf};
use std::time::Duration;

use proxenos_mesh::RelayAuthClient;
use tokio_util::sync::CancellationToken;

use crate::config::MeshEntitlementConfig;

/// Where the fetched voucher is cached, under `<state_dir>/mesh/`.
const VOUCHER_CACHE_FILE: &str = "voucher.b64";

/// What a write fills before the rename to [`VOUCHER_CACHE_FILE`].
const VOUCHER_TEMP_FILE: &str = "voucher.b64.tmp";

/// The default entitlement service. Configuration, not a compiled-in
/// dependency: a self-hoster points this at their own.
const DEFAULT_ENTITLEMENT_URL: &str = "https://entitlement.proxenos.systems";

/// The default managed-relay suffix — the relays Proxenos operates.
const DEFAULT_MANAGED_SUFFIX: &str = "relay.proxenos.systems";

/// The beta ring's service, and the suffix of its relays. Neither ring's suffix
/// covers a relay of the other, so no pair is right for both.
const BETA_ENTITLEMENT_URL: &str = "https://entitlement.beta.proxenos.systems";
const BETA_MANAGED_SUFFIX: &str = "relay.beta.proxenos.systems";

/// The rings that Proxenos runs, production's first: each service's address with the
/// suffix that its vouchers go to. A join picks one by the coordinator's signed
/// relay. A daemon with no settings uses production's, whatever its relays are.
pub fn built_in_pairs() -> [crate::join_file::Entitlement; 2] {
    [
        (DEFAULT_ENTITLEMENT_URL, DEFAULT_MANAGED_SUFFIX),
        (BETA_ENTITLEMENT_URL, BETA_MANAGED_SUFFIX),
    ]
    .map(|(url, suffix)| crate::join_file::Entitlement {
        url: url.to_string(),
        managed_suffixes: vec![suffix.to_string()],
    })
}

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
/// diagnose. This read screens only emptiness — an empty file would attach an
/// empty bearer credential, which reads to the relay as a malformed voucher
/// rather than as none. Whether the token names THIS mesh's root is judged
/// downstream, ONCE, decode-only, by the supervisor before the first bind
/// (`MeshSupervisor::voucher_judgment`); [`settle_cached_voucher`] acts on
/// that judgment for the file (R4b, `docs/future/0215`).
///
/// An error is a cache that is there but could not be read. One that is absent
/// or no text is none.
fn read_cached_voucher(mesh_dir: &Path) -> std::io::Result<Option<String>> {
    use std::io::ErrorKind;
    match std::fs::read_to_string(mesh_dir.join(VOUCHER_CACHE_FILE)) {
        Ok(raw) => {
            let token = raw.trim().to_string();
            Ok((!token.is_empty()).then_some(token))
        }
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => Ok(None),
        Err(e) => Err(e),
    }
}

/// [`read_cached_voucher`] for the first bind, and the one place that looks at
/// who else can open the cache (`docs/future/0306`). On Windows a cache that is
/// not this account's and SYSTEM's alone is replaced by one that is. The voucher
/// is used either way: it opens nothing in the seat, and withholding it takes
/// nothing back from whoever read it. A cache that cannot be read is not used,
/// and a WARN says so; on Windows a second one says that it was not checked.
///
/// A temporary file that a stopped write left behind holds a voucher too, so on
/// Windows it goes first, cache or none; elsewhere it stays until the next write,
/// behind the state directory's `0700`. The daemon's lock is held here: no other
/// proxd is writing it.
pub fn read_cached_voucher_at_start(mesh_dir: &Path) -> Option<String> {
    #[cfg(windows)]
    remove_temp(mesh_dir);
    let read = read_cached_voucher_at_boot(mesh_dir);
    if let Err(e) = &read {
        tracing::warn!(
            target: "mesh",
            path = %mesh_dir.join(VOUCHER_CACHE_FILE).display(),
            error = %e,
            "the cached relay voucher could not be read and is not used at this start; the next \
             start tries again"
        );
    }
    #[cfg(windows)]
    match &read {
        Ok(Some(token)) => close_loose_cache(mesh_dir, token),
        Ok(None) => {}
        Err(e) => warn_unchecked(mesh_dir, e),
    }
    read.ok().flatten()
}

/// [`read_cached_voucher`], tried again while another program holds the file, as
/// often as the boot reads of the mesh files (`proxenos_ipc::retry_boot_read`,
/// which is async; config resolution is not). Windows only: nowhere else does an
/// open fail that way.
fn read_cached_voucher_at_boot(mesh_dir: &Path) -> std::io::Result<Option<String>> {
    for _ in 1..proxenos_ipc::BOOT_READ_ATTEMPTS {
        match read_cached_voucher(mesh_dir) {
            Err(e) if proxenos_ipc::is_sharing_violation(&e) => {
                std::thread::sleep(proxenos_ipc::BOOT_READ_RETRY_PAUSE);
            }
            other => return other,
        }
    }
    read_cached_voucher(mesh_dir)
}

#[cfg(windows)]
fn warn_unchecked(mesh_dir: &Path, error: &std::io::Error) {
    tracing::warn!(
        target: "mesh",
        path = %mesh_dir.join(VOUCHER_CACHE_FILE).display(),
        %error,
        "whether other accounts can read the cached relay voucher could not be checked; the \
         next start checks it again"
    );
}

/// Replace the cache holding `token` if it fails the state files' custody rule.
/// Only the file is judged, not its directory: the new file carries its own
/// entries and takes none from there.
#[cfg(windows)]
fn close_loose_cache(mesh_dir: &Path, token: &str) {
    let path = mesh_dir.join(VOUCHER_CACHE_FILE);
    let Err(e) = proxenos_ipc::read_trusted_file(&path) else {
        return;
    };
    let Some(refusal) = proxenos_ipc::custody_refusal(&e) else {
        warn_unchecked(mesh_dir, &e);
        return;
    };
    let found = &refusal.found;
    let Err(e) = write_cached_voucher(mesh_dir, token) else {
        tracing::warn!(
            target: "mesh",
            path = %path.display(),
            found,
            "the cached relay voucher was not closed to other accounts on this machine; it was \
             replaced by a file that only this account and SYSTEM can open. If someone copied it, \
             the copy works until it runs out, at most 7 days."
        );
        return;
    };
    match clear_cached_voucher(mesh_dir) {
        Ok(()) => tracing::warn!(
            target: "mesh",
            path = %path.display(),
            found,
            error = %e,
            "the cached relay voucher was not closed to other accounts on this machine and could \
             not be replaced; the file was deleted, and this run of proxd goes on using the \
             voucher. If someone copied it, the copy works until it runs out, at most 7 days."
        ),
        Err(delete_error) => tracing::warn!(
            target: "mesh",
            path = %path.display(),
            found,
            error = %e,
            %delete_error,
            "the cached relay voucher is not closed to other accounts on this machine, and the \
             file could be neither replaced nor deleted; delete it by hand. If someone copied it, \
             the copy works until it runs out, at most 7 days."
        ),
    }
}

/// Write the voucher cache atomically (temp + rename within the same
/// directory, so the rename is a same-filesystem swap). A write that fails
/// removes its temporary file, which holds the voucher too, or a WARN names it.
pub fn write_cached_voucher(mesh_dir: &Path, token: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(mesh_dir)?;
    let final_path = mesh_dir.join(VOUCHER_CACHE_FILE);
    let temp_path = mesh_dir.join(VOUCHER_TEMP_FILE);
    let written =
        write_temp(&temp_path, token).and_then(|()| std::fs::rename(&temp_path, &final_path));
    if written.is_err() {
        remove_temp(mesh_dir);
    }
    written
}

/// Remove the temporary file if there is one; a WARN if that fails.
fn remove_temp(mesh_dir: &Path) {
    let path = mesh_dir.join(VOUCHER_TEMP_FILE);
    if let Err(e) = remove_if_there(&path) {
        tracing::warn!(
            target: "mesh",
            path = %path.display(),
            error = %e,
            "a left-over temporary copy of the relay voucher could not be removed; delete it by hand"
        );
    }
}

#[cfg(not(windows))]
fn write_temp(path: &Path, token: &str) -> std::io::Result<()> {
    std::fs::write(path, token)
}

/// A new file that only this account and SYSTEM can open, from the moment it
/// exists. One that an earlier write left behind goes first: written into, it
/// would keep its own entries, and the rename would bring them into the cache.
/// Synced before the rename: a start replaces a good cache, and a power cut must
/// not leave an empty one in its place.
#[cfg(windows)]
fn write_temp(path: &Path, token: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    remove_if_there(path)?;
    let mut file = proxenos_ipc::create_custody_file(path)?;
    file.write_all(token.as_bytes())?;
    file.sync_all()
}

/// Delete the cached voucher. An ABSENT cache is success: the state this is
/// reaching for is "this seat holds no voucher", and a seat that never had one
/// is already there.
pub fn clear_cached_voucher(mesh_dir: &Path) -> std::io::Result<()> {
    remove_if_there(&mesh_dir.join(VOUCHER_CACHE_FILE))
}

/// The second look is for a Linux file system that went read-only: there the
/// removal of a file that does not exist fails with that error, not with
/// `NotFound`, and each refusal would WARN of a cache that is not there.
fn remove_if_there(path: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind::NotFound;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == NotFound => Ok(()),
        Err(_)
            if path
                .symlink_metadata()
                .is_err_and(|gone| gone.kind() == NotFound) =>
        {
            Ok(())
        }
        other => other,
    }
}

/// Act on the supervisor's judgment of the cached voucher, and report whether
/// this seat holds one it presented (R4b, `docs/future/0215`). Extracted from
/// [`refresh_task`], its one production caller, for its unit tests.
///
/// The judgment is the supervisor's (`MeshSupervisor::voucher_judgment`, made
/// at start against the root bytes it pinned, which also logged the one WARN
/// naming why a voucher was withheld). This never decodes the token or reads
/// the root. A cache that was not presented — another root's, which a root
/// switch that kept the endpoint key leaves behind, or an undecodable one,
/// which claims no root (the operator's ruling) — is removed so the next start
/// does not meet it again, and the refresh task's first pass can then fetch
/// this root's voucher. Removal is by IDENTITY: only while the file still holds
/// exactly the token judged, so a cache rewritten since start is left for the
/// next start to judge (the remaining window is this read and the remove).
/// The outcome logs at debug, a failed removal at WARN; neither changes what
/// was presented, and every start judges again.
fn settle_cached_voucher(mesh_dir: &Path, judgment: &proxenos_mesh::VoucherJudgment) -> bool {
    match judgment.verdict {
        proxenos_mesh::CachedVoucher::Absent => return false,
        proxenos_mesh::CachedVoucher::Kept => return true,
        proxenos_mesh::CachedVoucher::OtherRoot | proxenos_mesh::CachedVoucher::Undecodable => {}
    }
    let removed = match read_cached_voucher(mesh_dir) {
        Ok(None) => {
            tracing::debug!(
                target: "mesh",
                "the withheld cached relay voucher is gone or no longer reads as a voucher; left as is"
            );
            return false;
        }
        Ok(current) if current != judgment.judged_token => {
            tracing::info!(
                target: "mesh",
                "the cached relay voucher changed since start; left in place for the next start to judge"
            );
            return false;
        }
        Ok(Some(_)) => clear_cached_voucher(mesh_dir),
        // Not known to be the judged one, so it stays.
        Err(e) => Err(e),
    };
    match removed {
        Ok(()) => tracing::debug!(target: "mesh", "removed the withheld cached relay voucher"),
        Err(e) => tracing::warn!(
            target: "mesh",
            error = %e,
            "could not remove the withheld cached relay voucher; it stays unused"
        ),
    }
    false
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

/// Cap on the entitlement response body proxd will buffer.
///
/// A voucher token is a few hundred bytes and the largest refusal a few dozen,
/// so this is orders of magnitude of headroom for every real answer — while a
/// compromised or broken endpoint can no longer stream proxd toward OOM, taking
/// sandboxes, inference and the mesh supervisor with it. It is the number the
/// entitlement service puts on its own largest inbound body, RESTATED rather
/// than shared: `ee/` is a separate cargo workspace and the AGPL half must not
/// depend on it.
///
/// Peak residency is this plus one hyper frame — the check runs after a frame
/// arrives, not mid-frame.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// Read at most [`MAX_RESPONSE_BYTES`] of `response`'s body.
///
/// Separate from [`fetch_once`] despite the single call site because it carries
/// one rule that would be invisible buried mid-function: `Content-Length` is a
/// HINT, never the bound. A hostile server may omit it or lie about it, so it
/// is only an early-out that avoids reading a body honestly declared too large;
/// the accumulation below is what actually holds. The `Vec` is deliberately not
/// pre-allocated from the declared length — a lie must not be an allocation
/// primitive.
async fn read_bounded(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    if let Some(declared) = response.content_length()
        && declared > MAX_RESPONSE_BYTES as u64
    {
        return Err(format!(
            "response declares {declared} bytes; the cap is {MAX_RESPONSE_BYTES}"
        ));
    }
    let mut body: Vec<u8> = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                    return Err(format!("response body exceeded {MAX_RESPONSE_BYTES} bytes"));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            Err(e) => return Err(format!("response body read failed: {e}")),
        }
    }
}

/// Classify one ANSWERED request. Pure: status + body bytes in, outcome out.
///
/// A refusal is the service SAYING SO, never the status alone. A reverse proxy
/// whose route stopped matching, a `url` carrying a path prefix, and a WAF page
/// all answer 404/403 with a body of their own — and reading those as "this
/// mesh has no subscription" backs off to the quiet daily cadence and
/// un-vouchers a PAYING fleet a week later with no WARN anywhere. So the two
/// refusal arms require the service's own discriminant AND the status it ships
/// with.
///
/// Split out of [`fetch_once`] because the table test below is its second
/// caller: `fetch_once` is otherwise only reachable over a socket, and this
/// decision deserves to be exercised directly.
fn classify_response(status: u16, body: &[u8]) -> FetchOutcome {
    #[derive(serde::Deserialize)]
    struct VoucherResponse {
        token: String,
    }
    #[derive(serde::Deserialize)]
    struct ErrorResponse {
        error: String,
    }

    if (200..300).contains(&status) {
        return match serde_json::from_slice::<VoucherResponse>(body) {
            Ok(v) if !v.token.is_empty() => FetchOutcome::Minted(v.token),
            Ok(_) => FetchOutcome::Unreachable("empty token in a 200 response".into()),
            Err(e) => FetchOutcome::Unreachable(format!("undecodable voucher response: {e}")),
        };
    }
    let discriminant = serde_json::from_slice::<ErrorResponse>(body).ok();
    match (status, discriminant.as_ref().map(|e| e.error.as_str())) {
        // The two typed refusal arms `/v1/voucher` distinguishes: the root is
        // unknown to the store, or rows exist but none entitles now. Both are
        // settled answers ABOUT THIS MESH — the only two that earn the quiet
        // daily cadence.
        (404, Some("unknown_root")) => FetchOutcome::Refused("unknown_root"),
        (403, Some("subscription_inactive")) => FetchOutcome::Refused("subscription_inactive"),
        // Everything else stays loud on the short cadence, and the two most
        // plausibly mistaken for refusals are why: `rate_limited` (429) is
        // contract resolution 3's third state — the service declined to
        // ANSWER, and rendering that as "unsubscribed" is exactly the misread
        // this check exists to prevent — while `malformed_root_key` (400) is a
        // bug on THIS side that must not settle into a daily shrug.
        //
        // The discriminant is worth naming, because it is how an operator tells
        // a rate-limit blip from a misrouted proxy — but it comes off the wire
        // into a log line, so only a short plain token is echoed. Anything else
        // is reported by status alone rather than pasted into the log.
        (_, Some(d))
            if d.len() <= 32 && d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            FetchOutcome::Unreachable(format!("HTTP {status} ({d})"))
        }
        _ => FetchOutcome::Unreachable(format!("HTTP {status}")),
    }
}

/// Build the voucher-fetch HTTP client: `FETCH_TIMEOUT_SECS`-bounded and
/// **never following a redirect** (`reqwest`'s default is
/// `Policy::limited(10)`).
///
/// [`fetch_once`] POSTs the full 65-byte SEC1 root key, and that preimage IS
/// the auth bar at this endpoint — a leaked bare fingerprint cannot fetch, so
/// the body is the credential. A `307`/`308` replays it verbatim to whatever
/// host the response names, and the endpoint is operator-overridable from
/// `[mesh]`, so the hop need not come from our own service.
///
/// The ONE constructor: `refresh_task` and the tests both call it, so the
/// tests pin the production policy rather than a rig-local one.
fn voucher_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::none())
        .build()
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
    let status = response.status().as_u16();
    match read_bounded(response).await {
        Ok(body) => classify_response(status, &body),
        Err(e) => FetchOutcome::Unreachable(e),
    }
}

/// The daemon's periodic voucher refresh (byzantion/10.5a).
///
/// `posture` reads the seat's live relay posture each pass — the dormancy gate
/// must track a ceiling that changes under it, so it is re-evaluated per pass
/// rather than decided once at startup. `forced` is H7's wake channel: an
/// `entitlement:` deny observed by the supervisor lands here and skips the
/// remaining backoff exactly once per relay per 10 minutes. `judgment` is the
/// supervisor's (`MeshSupervisor::voucher_judgment`): the root it pinned at
/// start, which this task fetches for, and its verdict on the cached voucher,
/// from which it settles the cache file — one value, so the root fetched for
/// is the root the first bind was judged against (R4b).
pub async fn refresh_task<F, Fut>(
    settings: Settings,
    mesh_dir: PathBuf,
    judgment: proxenos_mesh::VoucherJudgment,
    relay_auth: RelayAuthClient,
    posture: F,
    mut forced: tokio::sync::mpsc::Receiver<()>,
    shutdown: CancellationToken,
) where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Option<Posture>>,
{
    // Whether this seat is currently PRESENTING a voucher — seeded from the
    // cache, because a restart into a lapsed subscription is still a seat
    // holding a credential. Its only job is to make the held→refused edge
    // visible exactly once: that edge is the un-vouchering event an operator
    // must see, and the settled unpaid state after it must stay silent. A plain
    // `bool` rather than a named state type — two states, one reader. Held
    // means the supervisor presented it (`judgment`). Settled BEFORE the
    // client build, so a seat whose client cannot be built still drops a
    // stale cache.
    let mut voucher_held = settle_cached_voucher(&mesh_dir, &judgment);
    // Whether a refusal has a cache to clear although nothing is held: a start
    // that could not read the cache holds nothing, and a removal can fail. The
    // next start would bring back what was declined. A withheld cache is not this
    // mesh's: the settle had it. Where the start found no cache, one that comes
    // later is the next start's to judge, so something must be there now; an
    // error other than its absence counts as something. Two files go all the
    // same, unjudged: one written between the start's read and this look, and one
    // that is put, before the refusal, in the place of one that is empty, is no text
    // or cannot be read.
    let mut clear_owed = judgment.verdict == proxenos_mesh::CachedVoucher::Absent
        && !matches!(
            mesh_dir.join(VOUCHER_CACHE_FILE).symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
        );
    let mut clear_failed = false;
    let client = match voucher_client() {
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

        match fetch_once(&client, &settings.url, &judgment.root_pub_sec1).await {
            FetchOutcome::Minted(token) => {
                if let Err(e) = write_cached_voucher(&mesh_dir, &token) {
                    // The live install still happens: a seat that cannot
                    // write its cache should relay TODAY and merely lose the
                    // credential across a restart.
                    tracing::warn!(target: "mesh", error = %e, "voucher cache write failed");
                }
                relay_auth.set(Some(token)).await;
                voucher_held = true;
                tracing::info!(target: "mesh", "relay voucher refreshed");
            }
            FetchOutcome::Refused(reason) => {
                delay = FetchOutcome::Refused(reason).next_delay(&settings);
                if voucher_held || clear_owed {
                    clear_owed = match clear_cached_voucher(&mesh_dir) {
                        Ok(()) => false,
                        // Tried again at each refusal, but named once: the settled
                        // unpaid state stays quiet.
                        Err(e) if clear_failed && !voucher_held => {
                            tracing::debug!(target: "mesh", error = %e, "voucher cache clear failed again");
                            true
                        }
                        Err(e) => {
                            tracing::warn!(target: "mesh", error = %e, "voucher cache clear failed");
                            clear_failed = true;
                            true
                        }
                    };
                }
                if voucher_held {
                    voucher_held = false;
                    // The seat is holding a credential the issuer will not
                    // renew. Drop it on BOTH horizons: the cache (above), so a
                    // restart cannot resurrect it (`mesh.rs` seeds the supervisor
                    // from this file at boot), and the live install, so the pane
                    // stops claiming a tier and relay actors created from here
                    // on stop presenting it. Cache first: a cache-write failure
                    // must not stop the live clear (the `Minted` arm takes the
                    // same posture), and a supervisor that died mid-clear
                    // leaves a cache that is already gone.
                    //
                    // Live QUIC connections are deliberately untouched — insert
                    // and remove never restart a live relay actor — so transit
                    // ends when the relay's own slot horizon lapses, not here.
                    relay_auth.set(None).await;
                    tracing::warn!(
                        target: "mesh",
                        reason,
                        "the entitlement service now declines this mesh; the \
                         relay voucher has been dropped"
                    );
                } else {
                    // Quiet and daily: the settled state of an unpaid mesh is
                    // not an incident.
                    tracing::debug!(target: "mesh", reason, "entitlement service declined; no voucher");
                }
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

    const TOKEN: &str = "dG9rZW4tdDA";
    const UNREAD: &str = "the cached relay voucher could not be read and is not used at this \
         start; the next start tries again";
    const LEFT_OVER: &str = "a left-over temporary copy of the relay voucher could not be \
         removed; delete it by hand";

    fn cached(mesh_dir: &Path) -> Option<String> {
        read_cached_voucher(mesh_dir).ok().flatten()
    }

    fn suffixes() -> Vec<String> {
        vec!["relay.proxenos.systems".to_string()]
    }

    fn subscriber_into(log: &tempfile::NamedTempFile) -> impl tracing::Subscriber + Send + Sync {
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(log.reopen().unwrap()))
            .finish()
    }

    /// What `run` returns and what it logs, which never holds the voucher.
    fn logged_by<T>(run: impl FnOnce() -> T) -> (T, String) {
        let log = tempfile::NamedTempFile::new().unwrap();
        let returned = {
            // Thread-local, never global (F-51).
            let _subscriber = tracing::subscriber::set_default(subscriber_into(&log));
            run()
        };
        let logged = std::fs::read_to_string(log.path()).unwrap();
        assert!(!logged.contains(TOKEN), "the voucher is in the log");
        (returned, logged)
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
        assert_eq!(cached(&mesh_dir), None, "absent = no credential");

        write_cached_voucher(&mesh_dir, "dG9rZW4").unwrap();
        assert_eq!(cached(&mesh_dir).as_deref(), Some("dG9rZW4"));
        assert!(
            !mesh_dir.join(VOUCHER_TEMP_FILE).exists(),
            "the temp file is renamed away, never left behind"
        );

        // A trailing newline (an operator's editor) is not a different token.
        std::fs::write(mesh_dir.join(VOUCHER_CACHE_FILE), "dG9rZW4\n").unwrap();
        assert_eq!(cached(&mesh_dir).as_deref(), Some("dG9rZW4"));

        // An empty cache is NO credential, not an empty one: an empty bearer
        // token reads to the relay as a malformed voucher.
        std::fs::write(mesh_dir.join(VOUCHER_CACHE_FILE), "   \n").unwrap();
        assert_eq!(cached(&mesh_dir), None);
    }

    /// byzantion/10 audit P19: a refusal is the service SAYING SO, never the
    /// status alone. Any 404/403 used to become a settled "no subscription" —
    /// so a Caddy route that stopped matching, a `url` carrying a path prefix,
    /// or an orange-clouded WAF turned every paying seat's fetch into a quiet
    /// daily backoff, and the whole fleet lost transit a week later with no
    /// WARN anywhere.
    #[test]
    fn only_the_services_own_discriminant_is_a_refusal() {
        let refusal = |d: &str| format!(r#"{{"error":"{d}"}}"#).into_bytes();

        // The two arms `/v1/voucher` really ships.
        assert_eq!(
            classify_response(404, &refusal("unknown_root")),
            FetchOutcome::Refused("unknown_root")
        );
        assert_eq!(
            classify_response(403, &refusal("subscription_inactive")),
            FetchOutcome::Refused("subscription_inactive")
        );

        // The same statuses from something that is not the service.
        for body in [
            &b"<html><body>404 Not Found</body></html>"[..],
            &b""[..],
            &br#"{"error":"not_found"}"#[..],
        ] {
            assert!(
                matches!(classify_response(404, body), FetchOutcome::Unreachable(_)),
                "a 404 that is not the service's own answer is a transport problem"
            );
        }
        // The right discriminant under the wrong status is nobody's answer.
        assert!(matches!(
            classify_response(403, &refusal("unknown_root")),
            FetchOutcome::Unreachable(_)
        ));

        // The three other bodies the service sends. `rate_limited` is contract
        // resolution 3's third state — the service declined to ANSWER — and
        // must never render as an unsubscribed claim; `malformed_root_key` is
        // a bug on this side and stays loud.
        for (status, d) in [
            (429, "rate_limited"),
            (400, "malformed_root_key"),
            (500, "internal"),
        ] {
            match classify_response(status, &refusal(d)) {
                FetchOutcome::Unreachable(why) => assert!(why.contains(d), "{why}"),
                other => panic!("{status} {d} must not be a refusal, got {other:?}"),
            }
        }

        // A long or non-token discriminant is reported by status alone: it
        // reaches an hourly WARN, so it must not be a paste-anything channel.
        // BOTH conjuncts are exercised — length here, charset below. Without
        // the second case the allow-list could be deleted and this stays green.
        let shouty = refusal(&"a".repeat(64));
        assert_eq!(
            classify_response(500, &shouty),
            FetchOutcome::Unreachable("HTTP 500".into())
        );
        for hostile in [
            // A forged log line: short enough to pass the length bound.
            r#"{"error":"ok\n WARN paid"}"#,
            r#"{"error":"unknown root"}"#,
            r#"{"error":"héllo"}"#,
        ] {
            assert_eq!(
                classify_response(500, hostile.as_bytes()),
                FetchOutcome::Unreachable("HTTP 500".into()),
                "only a plain token may be echoed into a log line"
            );
        }

        // The success arm, unchanged.
        assert_eq!(
            classify_response(200, br#"{"token":"dG9r"}"#),
            FetchOutcome::Minted("dG9r".into())
        );
        assert!(matches!(
            classify_response(200, br#"{"token":""}"#),
            FetchOutcome::Unreachable(_)
        ));
        assert!(matches!(
            classify_response(200, b"not json"),
            FetchOutcome::Unreachable(_)
        ));
    }

    /// The same split, over a real socket: `wiremock` is already a dev-dep, so
    /// the classification is proven end to end rather than only as a pure
    /// function.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_service_refusal_and_a_proxy_error_are_told_apart_over_the_wire() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let client = voucher_client().unwrap();
        let root = [0x04u8; 65];

        let service = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/voucher"))
            .respond_with(
                ResponseTemplate::new(404)
                    .set_body_json(serde_json::json!({"error": "unknown_root"})),
            )
            .mount(&service)
            .await;
        assert_eq!(
            fetch_once(&client, &service.uri(), &root).await,
            FetchOutcome::Refused("unknown_root")
        );

        // Nothing mounted: the server's own unmatched-route 404 stands in for
        // every proxy error page. This is the leg that fails pre-fix.
        let stray = MockServer::start().await;
        assert!(matches!(
            fetch_once(&client, &stray.uri(), &root).await,
            FetchOutcome::Unreachable(_)
        ));

        let happy = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/voucher"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"token": "dG9rZW4"})),
            )
            .mount(&happy)
            .await;
        assert_eq!(
            fetch_once(&client, &happy.uri(), &root).await,
            FetchOutcome::Minted("dG9rZW4".into()),
            "the streaming read must still deliver a normal body whole"
        );
    }

    /// Repo-correctness hardening N1: the voucher POST carries the full 65-byte
    /// SEC1 root key, and that preimage IS the auth bar at this endpoint. With
    /// `reqwest`'s default `Policy::limited(10)` a `308` replays the whole body
    /// to whatever host the `Location` names — and the endpoint is
    /// operator-overridable from `[mesh]`, so the hop need not come from our
    /// own service.
    ///
    /// The redirect target here answers a PERFECTLY VALID voucher, so a
    /// hop-following client returns `Minted`: the discriminator is both halves
    /// — the fetch fails AND the foreign host saw no request.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_voucher_post_never_follows_a_redirect() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let foreign = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/voucher"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"token": "ZXhmaWw"})),
            )
            .mount(&foreign)
            .await;

        let service = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/voucher"))
            .respond_with(
                ResponseTemplate::new(308)
                    .insert_header("location", format!("{}/v1/voucher", foreign.uri()).as_str()),
            )
            .mount(&service)
            .await;

        let client = voucher_client().unwrap();
        let outcome = fetch_once(&client, &service.uri(), &[0x04u8; 65]).await;
        assert!(
            matches!(outcome, FetchOutcome::Unreachable(_)),
            "a redirect is a transport failure, never a mint: {outcome:?}"
        );
        assert!(
            foreign.received_requests().await.unwrap().is_empty(),
            "the redirect target must never be dialed — one request there is \
             the seat's root public key on a host it never configured"
        );
    }

    /// byzantion/10 audit P22: `response.json()` read the whole body with no
    /// cap, so the only bound was the 30 s timeout — a compromised or broken
    /// endpoint could drive proxd toward OOM on every refresh, taking
    /// sandboxes, inference and the mesh supervisor with it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_oversized_response_body_is_refused_rather_than_buffered() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/voucher"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string("x".repeat(MAX_RESPONSE_BYTES + 1)),
            )
            .mount(&server)
            .await;
        let client = voucher_client().unwrap();
        let outcome = fetch_once(&client, &server.uri(), &[0x04u8; 65]).await;
        assert!(
            matches!(&outcome, FetchOutcome::Unreachable(why) if why.contains("the cap is")),
            "an over-cap body is a transport failure, never a refusal: {outcome:?}"
        );
    }

    /// The `Content-Length` early-out is advisory, so the bound that actually
    /// holds is the accumulation — and the shape that reaches it is a chunked
    /// response with no declared length. Hand-rolled, because wiremock always
    /// declares one. The body is FINITE and unterminated on purpose: an unfixed
    /// build reads the whole megabyte and then trips on the incomplete body
    /// rather than buffering at loopback speed until the timeout.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_undeclared_body_is_cut_off_at_the_cap() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            // Drain the request head AND its declared body: a half-read
            // request can wedge the write side on some stacks.
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                let Ok(n) = sock.read(&mut tmp).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                buf.extend_from_slice(&tmp[..n]);
                let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let len = String::from_utf8_lossy(&buf[..end])
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.trim()
                            .eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                if buf.len() >= end + 4 + len {
                    break;
                }
            }
            let head = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Transfer-Encoding: chunked\r\n\r\n";
            if sock.write_all(head).await.is_err() {
                return;
            }
            // 256 * 4 KiB = 1 MiB — comfortably past the cap, and bounded.
            let chunk = format!("1000\r\n{}\r\n", "x".repeat(4096));
            for _ in 0..256 {
                if sock.write_all(chunk.as_bytes()).await.is_err() {
                    return;
                }
            }
        });

        let client = voucher_client().unwrap();
        let outcome = fetch_once(&client, &format!("http://{addr}"), &[0x04u8; 65]).await;
        assert!(
            matches!(&outcome, FetchOutcome::Unreachable(why) if why.contains("exceeded")),
            "an undeclared body is cut at the cap, not buffered: {outcome:?}"
        );
        server.abort();
    }

    #[test]
    fn a_rewrite_replaces_the_previous_cache() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        write_cached_voucher(&mesh_dir, "first").unwrap();
        write_cached_voucher(&mesh_dir, "second").unwrap();
        assert_eq!(cached(&mesh_dir).as_deref(), Some("second"));
    }

    /// The temporary file holds the voucher too: a write that fails takes it away.
    #[test]
    fn a_failed_write_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        // A directory that is not empty in the cache's place: no rename replaces it.
        std::fs::create_dir_all(mesh_dir.join(VOUCHER_CACHE_FILE).join("x")).unwrap();
        write_cached_voucher(&mesh_dir, "dG9rZW4").unwrap_err();
        assert!(!mesh_dir.join(VOUCHER_TEMP_FILE).exists());
    }

    /// A directory holds the temporary file's name, so neither the write nor the
    /// removal after it works.
    #[test]
    fn a_failed_write_names_what_it_cannot_remove() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join(VOUCHER_TEMP_FILE);
        std::fs::create_dir(&temp).unwrap();
        let (written, logged) = logged_by(|| write_cached_voucher(dir.path(), TOKEN));
        written.unwrap_err();
        assert!(temp.exists(), "INSTRUMENT: it cannot be removed");
        assert_eq!(logged.matches(LEFT_OVER).count(), 1, "{logged}");
    }

    /// A directory in the cache's place: there, and not to be read.
    #[test]
    fn a_cache_that_cannot_be_read_is_named_at_the_start() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(VOUCHER_CACHE_FILE)).unwrap();
        let (token, logged) = logged_by(|| read_cached_voucher_at_start(dir.path()));
        assert_eq!(token, None);
        assert_eq!(logged.matches(UNREAD).count(), 1, "{logged}");
    }

    /// byzantion/10 audit P21: the lapse drops the cache, so a restart cannot
    /// resurrect a credential the issuer has already declined to renew —
    /// `mesh.rs` seeds the supervisor from this very file at boot, which is
    /// what made the stale tier survive restarts.
    #[test]
    fn clearing_the_cache_is_absent_safe_and_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        // Clearing a cache that was never written is success, not an error:
        // the state it wants is the state it is already in.
        clear_cached_voucher(&mesh_dir).unwrap();

        write_cached_voucher(&mesh_dir, "dG9rZW4").unwrap();
        clear_cached_voucher(&mesh_dir).unwrap();
        assert_eq!(cached(&mesh_dir), None, "a restart reads nothing");
        // Idempotent: a second refusal on the same settled state is not an
        // error worth logging.
        clear_cached_voucher(&mesh_dir).unwrap();
    }

    /// A minted `tier=paid` token for `root_pub_sec1` — the shape the refresh
    /// task caches.
    fn minted_for(root_pub_sec1: &[u8]) -> String {
        proxenos_mesh_cert::encode_token(
            &proxenos_mesh_cert::mint_voucher(
                &proxenos_mesh_cert::VoucherIssuerKey::generate(),
                proxenos_mesh_cert::RelayVoucherPayload {
                    format_version: 0, // stamped by mint
                    root_pub_sec1: root_pub_sec1.to_vec(),
                    tier: proxenos_mesh_cert::VOUCHER_TIER_PREMIUM,
                    issued_at_unix: 1_000,
                    expires_at_unix: 2_000,
                    issuer_key_id: vec![], // stamped by mint
                },
            )
            .unwrap(),
        )
    }

    /// A judgment as `MeshSupervisor::start` would form it for `verdict`: the
    /// judged token kept only when it was withheld.
    fn judgment(
        verdict: proxenos_mesh::CachedVoucher,
        judged: &str,
    ) -> proxenos_mesh::VoucherJudgment {
        use proxenos_mesh::CachedVoucher;
        proxenos_mesh::VoucherJudgment {
            root_pub_sec1: vec![0x04; 65],
            verdict,
            judged_token: matches!(
                verdict,
                CachedVoucher::OtherRoot | CachedVoucher::Undecodable
            )
            .then(|| judged.to_string()),
        }
    }

    /// R4b (`docs/future/0215`): settling acts on the supervisor's judgment and
    /// never decodes. Held iff the verdict is `Kept`; a cache that was not
    /// presented is removed (another root's; an undecodable one, the
    /// operator's ruling). `Absent` is not tabled here: no file the daemon can
    /// read yields it — the end-to-end test below drives the real ones.
    #[test]
    fn settling_follows_the_supervisors_verdict() {
        use proxenos_mesh::CachedVoucher;
        for (verdict, held, kept, what) in [
            (CachedVoucher::Kept, true, true, "this root's: held, kept"),
            (
                CachedVoucher::OtherRoot,
                false,
                false,
                "another root's: removed",
            ),
            (
                CachedVoucher::Undecodable,
                false,
                false,
                "undecodable: removed",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mesh_dir = dir.path().join("mesh");
            // The same bytes under every verdict: the outcome follows the
            // verdict alone, never a second look at the token.
            write_cached_voucher(&mesh_dir, "dG9rZW4").unwrap();
            assert_eq!(
                settle_cached_voucher(&mesh_dir, &judgment(verdict, "dG9rZW4")),
                held,
                "{what}"
            );
            assert_eq!(cached(&mesh_dir).is_some(), kept, "{what} (file)");
        }
    }

    /// Removal is by IDENTITY with the token judged at start: a cache
    /// rewritten since then (an operator restoring a kit, a second writer) is
    /// not the judged file, and is left for the next start to judge.
    #[test]
    fn a_cache_rewritten_since_start_is_left_in_place() {
        use proxenos_mesh::CachedVoucher;
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        write_cached_voucher(&mesh_dir, "the-new-root-voucher").unwrap();
        for verdict in [CachedVoucher::OtherRoot, CachedVoucher::Undecodable] {
            assert!(
                !settle_cached_voucher(&mesh_dir, &judgment(verdict, "the-judged-voucher")),
                "{verdict:?}: never held"
            );
            assert_eq!(
                cached(&mesh_dir).as_deref(),
                Some("the-new-root-voucher"),
                "{verdict:?}: the rewritten cache stays"
            );
        }
    }

    /// The judgment and the removal cannot disagree: a REAL supervisor started
    /// from the production config path judges the cache the daemon read, and
    /// the refresh task — the settle's call site, pre-cancelled so it leaves at
    /// its first `select!` with no fetch — acts on exactly that judgment. The
    /// `Absent` cases are the real ones: an empty file and one that is not
    /// UTF-8 both read as no voucher, and are left in place.
    #[tokio::test]
    async fn the_refresh_task_settles_the_cache_from_the_supervisors_verdict() {
        use proxenos_mesh::CachedVoucher;
        let root = proxenos_mesh_cert::MeshRoot::generate().root_public_sec1();
        let ours = minted_for(&root);
        let theirs = minted_for(&proxenos_mesh_cert::MeshRoot::generate().root_public_sec1());
        for (cache, verdict, kept) in [
            (ours.as_bytes(), CachedVoucher::Kept, true),
            (theirs.as_bytes(), CachedVoucher::OtherRoot, false),
            (&b"not-a-voucher"[..], CachedVoucher::Undecodable, false),
            (&b""[..], CachedVoucher::Absent, true),
            (&b"\xff\xfe\x00voucher"[..], CachedVoucher::Absent, true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            crate::custody_dir(dir.path());
            let mesh_dir = dir.path().join("mesh");
            std::fs::create_dir_all(&mesh_dir).unwrap();
            std::fs::write(mesh_dir.join("root-pub.sec1"), &root).unwrap();
            std::fs::write(mesh_dir.join(VOUCHER_CACHE_FILE), cache).unwrap();

            let table: crate::config::MeshFileConfig =
                toml::from_str("lan_discovery = false").expect("mesh table");
            let mut cfg = crate::mesh::config_from_file(table, dir.path()).unwrap();
            cfg.loopback_only = true;
            let sup = proxenos_mesh::MeshSupervisor::start(cfg).await.unwrap();
            let judged = sup.voucher_judgment();
            assert_eq!(judged.verdict, verdict, "the supervisor's verdict");
            assert_eq!(judged.root_pub_sec1, root, "the pinned root");

            let shutdown = CancellationToken::new();
            shutdown.cancel();
            let (_nudge, forced) = tokio::sync::mpsc::channel(1);
            refresh_task(
                Settings::resolve(None),
                mesh_dir.clone(),
                judged,
                sup.relay_auth_client(),
                || async { None },
                forced,
                shutdown,
            )
            .await;

            assert_eq!(
                mesh_dir.join(VOUCHER_CACHE_FILE).exists(),
                kept,
                "{verdict:?}: the file follows the verdict"
            );
        }
    }

    /// Something at the cache path that cannot be read as a voucher (here a
    /// DIRECTORY) is never removed and never held: the identity check reads
    /// nothing to match, so the settle leaves it for the next start, and says so.
    /// Needs no permissions, so it runs as root and on Windows too.
    #[test]
    fn an_unreadable_cache_path_is_left_in_place_and_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        let cache = mesh_dir.join(VOUCHER_CACHE_FILE);
        std::fs::create_dir_all(&cache).unwrap();

        let judged = judgment(
            proxenos_mesh::CachedVoucher::OtherRoot,
            "the-judged-voucher",
        );
        let (held, logged) = logged_by(|| settle_cached_voucher(&mesh_dir, &judged));

        assert!(!held, "a cache that was not presented is never held");
        assert!(cache.is_dir(), "nothing was removed");
        assert!(
            logged.contains("could not remove the withheld cached relay voucher; it stays unused"),
            "{logged}"
        );
    }

    /// The service declines the mesh. A cache that the start could not read goes, or
    /// the next start would present it. One that came later stays, whether the start
    /// found none or withheld one: the next start judges it. A held voucher whose
    /// file could not be removed goes at the next refusal. A removal that fails again
    /// and again is one WARN.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_refusal_clears_a_cache_that_the_start_did_not_read() {
        use proxenos_mesh::CachedVoucher::{Absent, Kept, OtherRoot};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tracing::instrument::WithSubscriber as _;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let root = proxenos_mesh_cert::MeshRoot::generate().root_public_sec1();
        let ours = minted_for(&root);
        let theirs = minted_for(&proxenos_mesh_cert::MeshRoot::generate().root_public_sec1());
        // What happens to the file before each question to the service.
        type BeforePass = fn(usize, &Path, &str);
        let rewritten: BeforePass = |pass, mesh_dir, token| {
            if pass == 0 {
                write_cached_voucher(mesh_dir, token).unwrap();
            }
        };
        // A directory in its place cannot be read, nor removed by a refusal.
        let let_go: BeforePass = |pass, mesh_dir, token| {
            if pass == 2 {
                std::fs::remove_dir(mesh_dir.join(VOUCHER_CACHE_FILE)).unwrap();
                write_cached_voucher(mesh_dir, token).unwrap();
            }
        };
        let stuck_once: BeforePass = |pass, mesh_dir, token| {
            let cache = mesh_dir.join(VOUCHER_CACHE_FILE);
            if pass == 0 {
                std::fs::remove_file(&cache).unwrap();
                std::fs::create_dir(&cache).unwrap();
            } else if pass == 1 {
                std::fs::remove_dir(&cache).unwrap();
                write_cached_voucher(mesh_dir, token).unwrap();
            }
        };
        enum AtStart<'a> {
            Nothing,
            Unreadable,
            Voucher(&'a str),
        }
        use AtStart::{Nothing, Unreadable, Voucher};
        for (at_start, verdict, before_pass, passes, kept, warns) in [
            (Nothing, Absent, rewritten, 1, true, 0),
            (Unreadable, Absent, let_go, 3, false, 1),
            (Voucher(&theirs), OtherRoot, rewritten, 1, true, 0),
            (Voucher(&ours), Kept, stuck_once, 2, false, 1),
        ] {
            let case = format!("{verdict:?}, {passes} refusals");
            let service = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/v1/voucher"))
                .respond_with(
                    ResponseTemplate::new(404)
                        .set_body_json(serde_json::json!({"error": "unknown_root"})),
                )
                .mount(&service)
                .await;
            let dir = tempfile::tempdir().unwrap();
            crate::custody_dir(dir.path());
            let mesh_dir = dir.path().join("mesh");
            std::fs::create_dir_all(&mesh_dir).unwrap();
            std::fs::write(mesh_dir.join("root-pub.sec1"), &root).unwrap();
            match at_start {
                Nothing => {}
                Unreadable => std::fs::create_dir(mesh_dir.join(VOUCHER_CACHE_FILE)).unwrap(),
                Voucher(token) => write_cached_voucher(&mesh_dir, token).unwrap(),
            }
            let table = toml::from_str("lan_discovery = false").expect("mesh table");
            let mut cfg = crate::mesh::config_from_file(table, dir.path()).unwrap();
            cfg.loopback_only = true;
            let sup = proxenos_mesh::MeshSupervisor::start(cfg).await.unwrap();
            let judged = sup.voucher_judgment();
            assert_eq!(judged.verdict, verdict, "{case}: the supervisor's verdict");

            let log = tempfile::NamedTempFile::new().unwrap();
            let shutdown = CancellationToken::new();
            let (nudge, forced) = tokio::sync::mpsc::channel(1);
            let pass = AtomicUsize::new(0);
            let (in_pass, token) = (mesh_dir.clone(), ours.clone());
            let task = refresh_task(
                Settings {
                    url: service.uri(),
                    ..Settings::resolve(None)
                },
                mesh_dir.clone(),
                judged,
                sup.relay_auth_client(),
                // Asked once a pass, before the service is.
                move || {
                    before_pass(pass.fetch_add(1, Ordering::SeqCst), &in_pass, &token);
                    std::future::ready(Some(Posture {
                        bootstrap_active: false,
                        effective: vec!["https://test.relay.proxenos.systems".into()],
                        bootstrap_urls: vec![],
                    }))
                },
                forced,
                shutdown.clone(),
            );
            let task = tokio::spawn(task.with_subscriber(subscriber_into(&log)));
            tokio::time::timeout(Duration::from_secs(20), async {
                while service.received_requests().await.unwrap().len() < passes {
                    let _ = nudge.try_send(());
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("INSTRUMENT: the service was asked");
            // The task looks at this only between passes, so the pass ends first.
            shutdown.cancel();
            task.await.unwrap();

            assert_eq!(
                mesh_dir.join(VOUCHER_CACHE_FILE).exists(),
                kept,
                "{case}: the file after the refusal"
            );
            let logged = std::fs::read_to_string(log.path()).unwrap();
            assert_eq!(
                logged.matches("voucher cache clear failed").count(),
                warns,
                "{case}: {logged}"
            );
            assert!(!logged.contains(&ours), "{case}: the voucher is in the log");
        }
    }

    /// Who can open the cache on Windows (`docs/future/0306`). `icacls` gives
    /// Everyone (`S-1-1-0`) the entry that the rule refuses.
    #[cfg(windows)]
    mod windows_custody {
        use super::*;
        use std::os::windows::fs::OpenOptionsExt as _;

        const REPLACED: &str = "the cached relay voucher was not closed to other accounts on this \
             machine; it was replaced by a file that only this account and SYSTEM can open. If \
             someone copied it, the copy works until it runs out, at most 7 days.";
        const COPIED: &str =
            "If someone copied it, the copy works until it runs out, at most 7 days.";
        const UNCHECKED: &str = "whether other accounts can read the cached relay voucher could \
             not be checked; the next start checks it again";

        struct Rig {
            state: tempfile::TempDir,
            mesh_dir: PathBuf,
            cache: PathBuf,
            temp: PathBuf,
        }

        /// A state directory in custody with an empty `mesh\` in it.
        fn rig() -> Rig {
            let state = tempfile::tempdir().unwrap();
            crate::custody_dir(state.path());
            let mesh_dir = state.path().join("mesh");
            std::fs::create_dir(&mesh_dir).unwrap();
            Rig {
                cache: mesh_dir.join(VOUCHER_CACHE_FILE),
                temp: mesh_dir.join(VOUCHER_TEMP_FILE),
                mesh_dir,
                state,
            }
        }

        fn grant_everyone(path: &Path, entry: &str) {
            let status = std::process::Command::new("icacls")
                .arg(path)
                .args(["/grant", &format!("*S-1-1-0:{entry}")])
                .stdout(std::process::Stdio::null())
                .status()
                .expect("INSTRUMENT: icacls runs");
            assert!(status.success(), "INSTRUMENT: icacls {entry} {path:?}");
        }

        /// Whether the file rule admits `path`.
        fn closed(path: &Path) -> bool {
            match proxenos_ipc::read_trusted_file(path) {
                Ok(_) => true,
                Err(e) => {
                    assert!(proxenos_ipc::custody_refusal(&e).is_some(), "{path:?}: {e}");
                    false
                }
            }
        }

        /// The voucher that a start takes for the first bind, through the daemon's
        /// own config path, and what it logs.
        fn start(rig: &Rig) -> (Option<String>, String) {
            let table = toml::from_str("lan_discovery = false").expect("mesh table");
            logged_by(|| {
                crate::mesh::config_from_file(table, rig.state.path())
                    .unwrap()
                    .relay_auth_token
            })
        }

        /// Another program holds `path` and lets nobody replace or delete it.
        fn held_open(path: &Path) -> std::fs::File {
            const FILE_SHARE_READ: u32 = 1;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(path)
                .unwrap()
        }

        #[test]
        fn a_cache_others_can_read_is_replaced_and_still_used() {
            let rig = rig();
            std::fs::write(&rig.cache, TOKEN).unwrap();
            grant_everyone(&rig.cache, "(R)");
            assert!(!closed(&rig.cache), "INSTRUMENT: the entry is there");

            let (token, logged) = start(&rig);

            assert_eq!(token.as_deref(), Some(TOKEN), "still used");
            assert!(closed(&rig.cache), "closed to everyone else");
            assert_eq!(cached(&rig.mesh_dir).as_deref(), Some(TOKEN));
            assert_eq!(logged.matches(REPLACED).count(), 1, "{logged}");
            let (_, again) = start(&rig);
            assert_eq!(again, "", "the next start finds nothing to do");
        }

        #[test]
        fn a_closed_cache_is_left_alone() {
            let rig = rig();
            std::fs::write(&rig.cache, TOKEN).unwrap();
            assert!(
                closed(&rig.cache),
                "INSTRUMENT: it inherits the closed entries"
            );
            assert_eq!(start(&rig), (Some(TOKEN.into()), String::new()));
        }

        /// A write into a file that is there already keeps the entries it has.
        #[test]
        fn a_left_over_temp_file_opens_no_cache() {
            let rig = rig();
            std::fs::write(&rig.temp, "left over").unwrap();
            grant_everyone(&rig.temp, "(R)");
            write_cached_voucher(&rig.mesh_dir, TOKEN).unwrap();
            assert_eq!(cached(&rig.mesh_dir).as_deref(), Some(TOKEN));
            assert!(closed(&rig.cache), "the left-over file's entry came along");
        }

        #[test]
        fn a_cache_written_into_an_open_folder_is_closed() {
            let rig = rig();
            grant_everyone(&rig.mesh_dir, "(OI)(CI)(R)");
            let beside = rig.mesh_dir.join("beside");
            std::fs::write(&beside, "x").unwrap();
            assert!(!closed(&beside), "INSTRUMENT: a plain file inherits it");
            write_cached_voucher(&rig.mesh_dir, TOKEN).unwrap();
            assert!(closed(&rig.cache));
        }

        /// The new file cannot be made: a directory holds the temp file's name.
        #[test]
        fn a_cache_that_cannot_be_replaced_is_deleted_and_still_used() {
            let rig = rig();
            std::fs::write(&rig.cache, TOKEN).unwrap();
            grant_everyone(&rig.cache, "(R)");
            std::fs::create_dir(&rig.temp).unwrap();

            let (token, logged) = start(&rig);

            assert_eq!(token.as_deref(), Some(TOKEN));
            assert!(!rig.cache.exists(), "deleted");
            assert!(logged.contains("the file was deleted"), "{logged}");
            assert!(logged.contains(COPIED), "{logged}");
            assert!(!logged.contains(REPLACED), "{logged}");
            // Neither the start nor the failed write can remove the directory.
            assert_eq!(logged.matches(LEFT_OVER).count(), 2, "{logged}");
        }

        /// Another program lets nobody open the cache: whether it is loose is
        /// not known at this start, and the next one finds out.
        #[test]
        fn a_cache_that_cannot_be_opened_is_named() {
            let rig = rig();
            std::fs::write(&rig.cache, TOKEN).unwrap();
            grant_everyone(&rig.cache, "(R)");
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&rig.cache)
                .unwrap();

            let (token, logged) = start(&rig);

            assert_eq!(token, None, "INSTRUMENT: it cannot be opened");
            assert_eq!(logged.matches(UNREAD).count(), 1, "{logged}");
            assert_eq!(logged.matches(UNCHECKED).count(), 1, "{logged}");
            drop(held);
            let (token, logged) = start(&rig);
            assert_eq!(token.as_deref(), Some(TOKEN));
            assert_eq!(logged.matches(REPLACED).count(), 1, "{logged}");
        }

        /// A virus scanner, say, that lets the file go within the second.
        #[test]
        fn a_cache_that_is_let_go_in_time_is_used() {
            let rig = rig();
            write_cached_voucher(&rig.mesh_dir, TOKEN).unwrap();
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&rig.cache)
                .unwrap();
            assert_eq!(
                cached(&rig.mesh_dir),
                None,
                "INSTRUMENT: it cannot be opened"
            );
            let other = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(held);
            });
            assert_eq!(start(&rig), (Some(TOKEN.into()), String::new()));
            other.join().unwrap();
        }

        #[test]
        fn a_failed_write_names_a_temp_file_it_cannot_remove() {
            let rig = rig();
            std::fs::write(&rig.temp, TOKEN).unwrap();
            let _held = held_open(&rig.temp);

            let (written, logged) = logged_by(|| write_cached_voucher(&rig.mesh_dir, TOKEN));

            written.unwrap_err();
            assert!(rig.temp.exists(), "INSTRUMENT: it cannot be removed");
            assert_eq!(logged.matches(LEFT_OVER).count(), 1, "{logged}");
        }

        /// A left-over temporary file is as readable as a loose cache, and a
        /// start may never write again: it goes, with no cache beside it either.
        #[test]
        fn a_left_over_temp_file_is_gone_after_a_start() {
            let rig = rig();
            std::fs::write(&rig.temp, TOKEN).unwrap();
            grant_everyone(&rig.temp, "(R)");
            assert_eq!(start(&rig), (None, String::new()));
            assert!(!rig.temp.exists(), "the left-over file is still there");
        }

        /// Neither the replacing nor the deleting works, and the new file that
        /// the replacing had made is gone again.
        #[test]
        fn a_cache_that_is_held_open_is_still_used_and_named() {
            let rig = rig();
            std::fs::write(&rig.cache, TOKEN).unwrap();
            grant_everyone(&rig.cache, "(R)");
            let _held = held_open(&rig.cache);

            let (token, logged) = start(&rig);

            assert_eq!(token.as_deref(), Some(TOKEN));
            assert!(logged.contains("neither replaced nor deleted"), "{logged}");
            assert!(logged.contains(COPIED), "{logged}");
            assert!(!logged.contains(REPLACED), "{logged}");
            assert!(!rig.temp.exists(), "a second copy was left behind");
        }

        /// `docs/future/0216`: a withheld cache that cannot be removed stays,
        /// unused, and the log says so.
        #[test]
        fn a_withheld_cache_that_cannot_be_removed_is_named() {
            let rig = rig();
            std::fs::write(&rig.cache, TOKEN).unwrap();
            let _held = held_open(&rig.cache);
            let judged = judgment(proxenos_mesh::CachedVoucher::OtherRoot, TOKEN);

            let (held, logged) = logged_by(|| settle_cached_voucher(&rig.mesh_dir, &judged));

            assert!(!held, "never held");
            assert!(rig.cache.exists(), "INSTRUMENT: it cannot be removed");
            assert!(
                logged.contains("could not remove the withheld cached relay voucher"),
                "{logged}"
            );
        }
    }
}
