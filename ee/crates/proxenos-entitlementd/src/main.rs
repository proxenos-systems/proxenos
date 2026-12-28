// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The proxenos-entitlementd binary: `serve` + the on-box `comp` CLI +
//! `keygen` + the `appstore` operator calls. One artifact on purpose — the
//! comp CLI and the Apple reconciliation calls are `docker exec`-able against
//! the deployed service without a second binary, which is what lets this
//! service ship with no administrative HTTP surface at all (ADR 0028).
//! All logic lives in the library ([`proxenos_entitlementd`]); this shell
//! parses, wires, and prints.

use std::future::IntoFuture as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use proxenos_entitlementd::appstore::AppStorePolicy;
use proxenos_entitlementd::appstore::anchors;
use proxenos_entitlementd::appstore::client::{self, AppStoreServerApi, AscCredentials};
use proxenos_entitlementd::appstore::liveness::LivenessCheck;
use proxenos_entitlementd::appstore::model::{Environment, NotificationPayload};
use proxenos_entitlementd::routes::{AppState, AppStoreConfig, RateLimitConfig, router};
use proxenos_entitlementd::signer::{
    SoftwareVoucherSigner, VoucherSigner, generate_key_file, write_public_key_file,
};
use proxenos_entitlementd::store::{
    LiveRows, RootDelete, SqliteSubscriptionRepo, SubscriptionStatus,
};
use proxenos_entitlementd::{basic_store, basic_totals, comp, encode_hex, store};

/// The Proxenos entitlement service (the ee/ commercial tier,
/// byzantion/10.3): mints relay vouchers for subscribed mesh roots.
#[derive(Parser)]
#[command(name = "proxenos-entitlementd", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Serve `/healthz` + `POST /v1/voucher`, plus `/v1/subscribe*` when the
    /// App Store rail is configured and `/v1/basic/*` when a BASIC issuer key
    /// is.
    Serve {
        /// Listen address (the default is a dev loopback; deployments set this).
        #[arg(
            long,
            env = "PROXENOS_ENTITLEMENT_LISTEN",
            default_value = "127.0.0.1:8650"
        )]
        listen: SocketAddr,
        /// SQLite store path (created + migrated on open). Required — a
        /// billing store gets no silently-invented default location.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_DB")]
        db: PathBuf,
        /// Issuer seed file: 64 hex chars, mode 0600 (provision with `keygen`).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ISSUER_KEY_FILE")]
        issuer_key_file: PathBuf,
        /// The BASIC issuer seed file (provision with `keygen --tier basic`).
        /// Supplying it MOUNTS the free relay registration, `/v1/basic/*`;
        /// without it those routes are absent entirely. Never the key above:
        /// `serve` refuses to start on the same key twice.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_BASIC_ISSUER_KEY_FILE")]
        basic_issuer_key_file: Option<PathBuf>,
        /// Serve two daily totals of the free relay registration at
        /// `GET /metrics` on this address, for Prometheus; without it they are
        /// not served. It asks nobody who they are: give it a private address.
        #[arg(
            long,
            env = "PROXENOS_ENTITLEMENT_METRICS_LISTEN",
            requires = "basic_issuer_key_file"
        )]
        metrics_listen: Option<SocketAddr>,
        /// Max `POST /v1/voucher` requests per source IP per window (0 disables).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_RATE_LIMIT", default_value_t = 60)]
        rate_limit: u32,
        /// The rate-limit window, seconds.
        #[arg(
            long,
            env = "PROXENOS_ENTITLEMENT_RATE_WINDOW_SECS",
            default_value_t = 3600
        )]
        rate_window_secs: u64,
        /// Trust `X-Forwarded-For` for client-IP attribution. SET THIS behind
        /// a reverse proxy — the documented deployment — or every request is
        /// attributed to the proxy and the whole fleet shares one rate-limit
        /// bucket. The rightmost entry is read, so an appending proxy is as
        /// safe as an overwriting one; what matters is that exactly one
        /// trusted hop is in front.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_TRUST_FORWARDED_FOR")]
        trust_forwarded_for: bool,
        /// The App Store app record's bundle id. Supplying it (with
        /// `--app-store-product-id`) MOUNTS `/v1/subscribe*`; without it the
        /// rail is absent entirely.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_APPSTORE_BUNDLE_ID")]
        app_store_bundle_id: Option<String>,
        /// A subscription product id this service sells; repeat for each
        /// member of the group (monthly, yearly).
        #[arg(
            long = "app-store-product-id",
            env = "PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS",
            value_delimiter = ','
        )]
        app_store_product_ids: Vec<String>,
        /// The ONE Apple environment this deployment admits: `production` or
        /// `sandbox`. Strict equality — a Sandbox transaction is refused by a
        /// production deployment and vice versa (H6).
        #[arg(
            long,
            env = "PROXENOS_ENTITLEMENT_APPSTORE_ENV",
            default_value = "production"
        )]
        app_store_environment: String,
        /// The App Store Connect API key id (its `kid`). REQUIRED alongside
        /// `--app-store-bundle-id` on a production or sandbox deployment: a
        /// FIRST bind asks Apple whether the subscription is live, and refuses
        /// when it cannot. Same three identifiers the `appstore` subcommand
        /// takes, same env vars.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ASC_KEY_ID")]
        asc_key_id: Option<String>,
        /// The App Store Connect issuer id (a UUID, from Users and Access).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ASC_ISSUER_ID")]
        asc_issuer_id: Option<String>,
        /// The `.p8` private key file — mode 0600, like the issuer key.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ASC_KEY_FILE")]
        asc_key_file: Option<PathBuf>,
    },
    /// Operator-granted comp subscriptions — direct store writes, no admin
    /// HTTP endpoint (ADR 0028).
    Comp {
        /// SQLite store path (shared with `serve`).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_DB")]
        db: PathBuf,
        #[command(subcommand)]
        cmd: CompCmd,
    },
    /// Answer a deletion request for one mesh root: delete its rows, and every
    /// row that holds the same Apple purchase — a direct store write like
    /// `comp`, with no HTTP endpoint.
    Root {
        /// SQLite store path (shared with `serve`).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_DB")]
        db: PathBuf,
        #[command(subcommand)]
        cmd: RootCmd,
    },
    /// Generate an issuer seed file (0600; refuses to overwrite) and print
    /// the public half.
    Keygen {
        /// Where to write the seed file.
        #[arg(long)]
        out: PathBuf,
        /// Where to write the RAW 65-byte SEC1 public key, for a relay to pin.
        ///
        /// Agora's `[relay.entitlement] issuer_pubs` is a list of FILE PATHS
        /// it reads as raw key bytes, not inline hex — so the printed hex
        /// below is for eyeballing, and this is what a relay actually
        /// consumes. Written world-readable on purpose: a public key is not a
        /// secret, and the relay usually runs as another user.
        #[arg(long)]
        pub_out: Option<PathBuf>,
        /// Which vouchers the key is for: `premium` (the paid relays) or
        /// `basic` (the free ones). The key is the same kind either way; what
        /// changes is where its public half may be pinned.
        #[arg(long, value_enum, default_value_t = KeyTier::Premium)]
        tier: KeyTier,
    },
    /// Talk TO Apple: reconcile one subscription, or verify the notification
    /// URL is wired before a purchase depends on it. CLI-only by design —
    /// this service exposes no administrative HTTP endpoint (ADR 0028).
    Appstore {
        /// The App Store Connect API key id (its `kid`).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ASC_KEY_ID")]
        key_id: String,
        /// The App Store Connect issuer id (a UUID, from Users and Access).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ASC_ISSUER_ID")]
        issuer_id: String,
        /// The `.p8` private key file — mode 0600, like the issuer key.
        #[arg(long, env = "PROXENOS_ENTITLEMENT_ASC_KEY_FILE")]
        key_file: PathBuf,
        /// The app record's bundle id (scopes the bearer token).
        #[arg(long, env = "PROXENOS_ENTITLEMENT_APPSTORE_BUNDLE_ID")]
        bundle_id: String,
        /// `production` or `sandbox` — DIFFERENT API hosts, not a parameter.
        #[arg(
            long,
            env = "PROXENOS_ENTITLEMENT_APPSTORE_ENV",
            default_value = "production"
        )]
        environment: String,
        #[command(subcommand)]
        cmd: AppStoreCmd,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum KeyTier {
    Premium,
    Basic,
}

#[derive(Subcommand)]
enum AppStoreCmd {
    /// What Apple says about one subscription, verified through the same H6
    /// predicate as a pushed notification.
    Status {
        /// Apple's `originalTransactionId`.
        original_transaction_id: String,
        /// Also write each verified raw JWS as a fixture file
        /// (`transaction-<signedDateMs>.jws` / `renewal-<signedDateMs>.jws`).
        #[arg(long)]
        dump_dir: Option<PathBuf>,
    },
    /// Ask Apple to deliver a TEST notification to the configured URL. Run
    /// this BEFORE any purchase — it is the only way to learn the URL is
    /// wrong while nothing depends on it yet.
    TestNotification {
        /// Poll a token from an earlier request instead of asking for a new
        /// one (Apple needs a moment to attempt delivery).
        #[arg(long)]
        token: Option<String>,
        /// Also write the verified TEST payload as a fixture file
        /// (`notification-<signedDateMs>-TEST.jws`).
        #[arg(long, requires = "token")]
        dump_dir: Option<PathBuf>,
    },
    /// Every notification Apple recorded for the configured URL in a window —
    /// the 10.5b fixture capture. Sandbox history is kept for only 30 days:
    /// capture promptly after a rehearsal.
    NotificationHistory {
        /// Window start, RFC 3339 (e.g. `2026-08-05T00:00:00Z`).
        #[arg(long)]
        from: String,
        /// Window end, RFC 3339. Defaults to now.
        #[arg(long)]
        to: Option<String>,
        /// Narrow to one subscription (an `originalTransactionId` works).
        #[arg(long)]
        transaction_id: Option<String>,
        /// Also write each verified signedPayload as a fixture file
        /// (`notification-<signedDateMs>-<TYPE>[-<SUBTYPE>].jws`).
        #[arg(long)]
        dump_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum CompCmd {
    /// Grant a comp subscription to a mesh root.
    Add {
        /// 64 hex chars — SHA-256 of the root's 65-byte SEC1 key (the phone's
        /// fingerprint recipe).
        root_pub_hash: String,
        /// `never` or a `YYYY-MM-DD` end date (UTC midnight, exclusive).
        #[arg(long)]
        until: String,
    },
    /// List every subscription row (both rails).
    List,
    /// Revoke a root's comp grants.
    Remove {
        /// 64 hex chars — the root to revoke.
        root_pub_hash: String,
    },
}

#[derive(Subcommand)]
enum RootCmd {
    /// Delete every subscription row of one mesh root, on both rails, its free
    /// relay registration, and every row under another root that holds the same
    /// Apple purchase.
    ///
    /// Without `--yes` it lists the rows and deletes nothing.
    Delete {
        /// 64 hex chars — SHA-256 of the root's 65-byte SEC1 key.
        root_pub_hash: String,
        /// Delete the listed rows.
        #[arg(long)]
        yes: bool,
        /// Also delete this root's rows that entitle right now, a live free
        /// relay registration included. Deleting one cancels nothing at Apple:
        /// see the refusal's text.
        #[arg(long, requires = "yes")]
        include_live: bool,
        /// Also delete rows under other roots that hold the same Apple
        /// purchase and are still marked active, even if their period has
        /// ended: a renewal may still be on its way. That can end another
        /// mesh's relay entitlement: see the refusal's text.
        #[arg(long, requires = "yes")]
        include_other_root_live: bool,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    match Cli::parse().cmd {
        Cmd::Serve {
            listen,
            db,
            issuer_key_file,
            basic_issuer_key_file,
            metrics_listen,
            rate_limit,
            rate_window_secs,
            trust_forwarded_for,
            app_store_bundle_id,
            app_store_product_ids,
            app_store_environment,
            asc_key_id,
            asc_issuer_id,
            asc_key_file,
        } => {
            serve(ServeArgs {
                listen,
                db,
                issuer_key_file,
                basic_issuer_key_file,
                metrics_listen,
                rate_limit,
                rate_window_secs,
                trust_forwarded_for,
                app_store_bundle_id,
                app_store_product_ids,
                app_store_environment,
                asc_key_id,
                asc_issuer_id,
                asc_key_file,
            })
            .await
        }
        Cmd::Comp { db, cmd } => run_comp(db, cmd).await,
        Cmd::Root { db, cmd } => run_root(db, cmd).await,
        Cmd::Keygen { out, pub_out, tier } => {
            let signer = generate_key_file(&out)?;
            println!("issuer key written: {} (mode 0600)", out.display());
            println!("issuer_pub_sec1: {}", encode_hex(&signer.issuer_pub_sec1()));
            println!("issuer_key_id:   {}", encode_hex(&signer.issuer_key_id()));
            if let Some(pub_out) = pub_out {
                write_public_key_file(&pub_out, &signer.issuer_pub_sec1())
                    .with_context(|| format!("write {}", pub_out.display()))?;
                match tier {
                    KeyTier::Premium => println!(
                        "issuer pub written: {} (65 raw bytes — pin THIS path in \
                         [relay.entitlement] issuer_pubs)",
                        pub_out.display()
                    ),
                    KeyTier::Basic => println!(
                        "issuer pub written: {} (65 raw bytes, for free relays only)",
                        pub_out.display()
                    ),
                }
            }
            if let KeyTier::Basic = tier {
                println!(
                    "BASIC issuer key: give it to `serve --basic-issuer-key-file`. NEVER pin its \
                     public half on a paid relay: whoever got hold of this key could then sign \
                     paid vouchers that the relay accepts."
                );
            }
            Ok(())
        }
        Cmd::Appstore {
            key_id,
            issuer_id,
            key_file,
            bundle_id,
            environment,
            cmd,
        } => {
            run_appstore(
                AppStoreArgs {
                    key_id,
                    issuer_id,
                    key_file,
                    bundle_id,
                    environment,
                },
                cmd,
            )
            .await
        }
    }
}

/// `serve`'s arguments, as one struct — the flag list outgrew a positional
/// parameter list once the App Store rail became configurable.
struct ServeArgs {
    listen: SocketAddr,
    db: PathBuf,
    issuer_key_file: PathBuf,
    basic_issuer_key_file: Option<PathBuf>,
    metrics_listen: Option<SocketAddr>,
    rate_limit: u32,
    rate_window_secs: u64,
    trust_forwarded_for: bool,
    app_store_bundle_id: Option<String>,
    app_store_product_ids: Vec<String>,
    app_store_environment: String,
    asc_key_id: Option<String>,
    asc_issuer_id: Option<String>,
    asc_key_file: Option<PathBuf>,
}

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    let ServeArgs {
        listen,
        db,
        issuer_key_file,
        basic_issuer_key_file,
        metrics_listen,
        rate_limit,
        rate_window_secs,
        trust_forwarded_for,
        app_store_bundle_id,
        app_store_product_ids,
        app_store_environment,
        asc_key_id,
        asc_issuer_id,
        asc_key_file,
    } = args;

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // Whatever can refuse the start comes before the database is opened: opening
    // migrates it, and an older build does not start on a migrated one.
    let signer = SoftwareVoucherSigner::load(&issuer_key_file)?;
    let basic_signer = basic_issuer_key_file
        .map(|path| load_basic_signer(&path, &signer))
        .transpose()?;

    // The App Store rail mounts only when fully specified. A half-configured
    // rail is refused at startup rather than served in a state where some
    // purchases would bind and others silently would not.
    let (app_store, probe) = match app_store_bundle_id {
        Some(bundle_id) => {
            anyhow::ensure!(
                !app_store_product_ids.is_empty(),
                "--app-store-bundle-id requires at least one --app-store-product-id"
            );
            let environment = parse_environment(&app_store_environment)?;
            let anchors = anchors::configured()?;
            // ONE environment value builds both the policy that admits a
            // transaction and the client that asks Apple about it, so the host
            // reached and the environment enforced cannot diverge. Apple's
            // sandbox and production are different HOSTS; a fixed one would
            // make every sandbox rehearsal bind fail closed against production.
            let (liveness, probe) = liveness_for(
                environment,
                &bundle_id,
                asc_key_id,
                asc_issuer_id,
                asc_key_file,
                anchors.clone(),
            )?;
            tracing::info!(
                bundle_id = %bundle_id,
                products = ?app_store_product_ids,
                environment = environment.as_str(),
                "app store rail enabled"
            );
            let app_store = AppStoreConfig {
                policy: AppStorePolicy {
                    bundle_id,
                    product_ids: app_store_product_ids,
                    environment,
                },
                anchors,
                liveness,
            };
            (Some(app_store), probe)
        }
        None => {
            tracing::info!("app store rail not configured; /v1/subscribe is not mounted");
            (None, None)
        }
    };

    // Taken here and answered last: until then a caller waits.
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("bind --listen {listen}"))?;
    let metrics_listener = match metrics_listen {
        Some(address) => Some(
            tokio::net::TcpListener::bind(address)
                .await
                .with_context(|| format!("bind --metrics-listen {address}"))?,
        ),
        None => None,
    };

    let pool = store::open(&db).await?;
    let repo = SqliteSubscriptionRepo::new(pool);
    // owed/release-readiness/t13/67: ended rows are deleted 180 days after
    // their period end. Detached, like the key probe: the first request waits
    // only for the first clean-up of the free relay registrations, below.
    tokio::spawn(store::run_retention_sweeps(
        repo.clone(),
        store::RETENTION_SWEEP_INTERVAL,
    ));
    let (basic, _) = basic_store::start_basic_relays(
        repo.clone(),
        basic_signer,
        basic_store::HOUSEKEEPING_INTERVAL,
    )
    .await;
    tracing::info!(
        %listen,
        issuer_pub = %encode_hex(&signer.issuer_pub_sec1()),
        rate_limit,
        rate_window_secs,
        trust_forwarded_for,
        "entitlementd serving"
    );

    // Deliberately NOT conditioned on the listen address (byzantion/10.4a).
    // A proxy is not optional in any supported deployment — Apple will not
    // POST to plain HTTP and iOS ATS will not let Root call it — and the
    // service is just as likely to be bound to a container address behind
    // that proxy as to loopback, so a bind-shaped test would miss the case it
    // exists to catch. Every request is otherwise attributed to the proxy,
    // putting the entire fleet in ONE bucket, silently.
    if !trust_forwarded_for {
        tracing::warn!(
            "X-Forwarded-For is not trusted, so every request is attributed to its socket \
             peer. Behind a reverse proxy that is the PROXY's address and all callers share \
             one rate-limit bucket. Set --trust-forwarded-for \
             (PROXENOS_ENTITLEMENT_TRUST_FORWARDED_FOR) once a proxy is in front."
        );
    }

    let mut state = AppState::new(
        repo,
        Arc::new(signer),
        RateLimitConfig {
            max_per_window: rate_limit,
            window_secs: rate_window_secs,
        },
    )
    .trusting_forwarded_for(trust_forwarded_for);

    if let Some(basic) = basic {
        if let Some(listener) = metrics_listener {
            tracing::info!(address = %listener.local_addr()?, "daily totals served at /metrics");
            // Beside the service and never part of its shutdown: a scrape
            // under way holds nothing worth waiting for.
            tokio::spawn(
                axum::serve(listener, basic_totals::metrics_router(basic.clone())).into_future(),
            );
        }
        state = state.with_basic_relays(basic);
    }
    if let Some(app_store) = app_store {
        state = state.with_app_store(app_store);
    }
    if let Some(probe) = probe {
        spawn_asc_key_probe(probe);
    }
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}

/// Load the BASIC issuer key and refuse it when it is the paid one. One key for
/// both tiers would let whoever gets hold of the BASIC key sign paid vouchers
/// too (ADR 0028 rule 13).
fn load_basic_signer(
    path: &Path,
    paid: &SoftwareVoucherSigner,
) -> anyhow::Result<Arc<dyn VoucherSigner>> {
    // The loader's own advice is plain `keygen`, which says to pin the key on the
    // paid relays.
    let signer = SoftwareVoucherSigner::load(path).context(
        "--basic-issuer-key-file takes a key of its own, made with `keygen --tier basic` and \
         never pinned on a paid relay",
    )?;
    anyhow::ensure!(
        signer.issuer_pub_sec1() != paid.issuer_pub_sec1(),
        "--basic-issuer-key-file holds the same key as --issuer-key-file; the free relays need \
         an issuer key of their own (`keygen --tier basic`)"
    );
    tracing::info!(
        issuer_pub = %encode_hex(&signer.issuer_pub_sec1()),
        "basic relay registration enabled"
    );
    Ok(Arc::new(signer))
}

/// Build the FIRST-bind liveness source for this deployment, and the client the
/// startup key probe should use (`None` when there is nothing to probe).
///
/// `environment` is the SAME value [`AppStorePolicy`] gets, which is the whole
/// mechanism keeping the host this client reaches and the environment admission
/// enforces from diverging.
fn liveness_for(
    environment: Environment,
    bundle_id: &str,
    asc_key_id: Option<String>,
    asc_issuer_id: Option<String>,
    asc_key_file: Option<PathBuf>,
    anchors: anchors::TrustAnchors,
) -> anyhow::Result<(LivenessCheck, Option<Arc<AppStoreServerApi>>)> {
    // A storekit-dev build pins a LOCAL StoreKit test chain and Apple's
    // production anchors are not compiled in at all, so Apple's real responses
    // could never pass the H6 predicate here. The mutual exclusion the anchors
    // enforce at compile time is enforced for the deployment at startup.
    #[cfg(feature = "storekit-dev")]
    anyhow::ensure!(
        environment == Environment::Xcode,
        "a storekit-dev build can only serve --app-store-environment xcode: it pins a \
         local StoreKit test chain, so Apple's real responses would fail verification"
    );

    if environment == Environment::Xcode {
        // Local StoreKit testing is entirely on-device; there is no server API
        // to ask. Only a storekit-dev build can express that, and in a
        // production-anchored build an xcode deployment was always incoherent
        // — now it is also unservable, so it is refused rather than started
        // into a rail that can never bind.
        #[cfg(feature = "storekit-dev")]
        {
            tracing::warn!(
                "storekit-dev + xcode: first binds are created WITHOUT asking Apple. \
                 Never a production posture."
            );
            return Ok((LivenessCheck::NoRailXcodeOnly, None));
        }
        #[cfg(not(feature = "storekit-dev"))]
        anyhow::bail!(
            "--app-store-environment xcode needs a storekit-dev build: this binary pins \
             Apple's production anchors, and the App Store Server API has no Xcode host"
        );
    }

    let (Some(key_id), Some(issuer_id), Some(key_file)) = (asc_key_id, asc_issuer_id, asc_key_file)
    else {
        anyhow::bail!(
            "the App Store rail needs --asc-key-id, --asc-issuer-id and --asc-key-file \
             (PROXENOS_ENTITLEMENT_ASC_*): a first bind asks Apple whether the \
             subscription is live and refuses when it cannot ask"
        );
    };
    // Custody-checked and parsed HERE, at startup, so a missing or
    // group-readable key is a refusal to START rather than a refusal to every
    // new customer later.
    let credentials = AscCredentials::load(&key_file, key_id, issuer_id, bundle_id.to_string())?;
    let api = Arc::new(AppStoreServerApi::new(credentials, environment, anchors)?);
    tracing::info!(
        host = api.base_url(),
        "first-bind liveness: App Store Server API"
    );
    Ok((LivenessCheck::Rail(api.clone()), Some(api)))
}

/// Ask Apple once, in the background, whether it accepts this key.
///
/// Failing closed on the first-bind path makes the App Store Connect key an
/// AVAILABILITY dependency, not merely an integrity one: an expired or
/// badly-rotated key silently becomes "no new customer can subscribe", and
/// nothing else in the service would notice. This is the loud line at startup.
///
/// **Detached on purpose.** The point of scoping the Apple dependency to first
/// binds is that `/v1/voucher` — the daily hot path on every seat — never waits
/// on Apple; a blocking startup probe would hand that dependency straight back
/// by making the whole service unstartable during an Apple outage. So the
/// listener comes up regardless and this only reports.
fn spawn_asc_key_probe(api: Arc<AppStoreServerApi>) {
    tokio::spawn(async move {
        let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
            return;
        };
        let error = api
            .subscription_status(client::KEY_PROBE_SENTINEL_ID, now.as_secs())
            .await
            .err();
        let detail = error.as_ref().map(|e| e.to_string()).unwrap_or_default();
        match client::classify_key_probe(error.as_ref()) {
            client::KeyProbeVerdict::Accepted => {
                tracing::info!(
                    event = "asc_key_accepted",
                    "Apple accepts the App Store Connect key"
                )
            }
            client::KeyProbeVerdict::Rejected => tracing::error!(
                event = "asc_key_rejected",
                detail,
                "Apple REFUSED the App Store Connect key — no new subscription can bind \
                 until it is fixed (existing subscribers are unaffected)"
            ),
            client::KeyProbeVerdict::Unreachable => tracing::warn!(
                event = "asc_probe_unreachable",
                detail,
                "could not reach Apple to check the App Store Connect key"
            ),
        }
    });
}

async fn run_comp(db: PathBuf, cmd: CompCmd) -> anyhow::Result<()> {
    let pool = store::open(&db).await?;
    let repo = SqliteSubscriptionRepo::new(pool);
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
    )?;
    match cmd {
        CompCmd::Add {
            root_pub_hash,
            until,
        } => {
            let until = comp::parse_until(&until)?;
            let id = comp::add(&repo, &root_pub_hash, until, now).await?;
            println!("comp grant added (row {id})");
        }
        CompCmd::List => {
            let rows = comp::list(&repo).await?;
            if rows.is_empty() {
                println!("no subscriptions");
            }
            for row in rows {
                println!(
                    "{}  rail={}  status={}  until={}  id={}",
                    row.root_pub_hash,
                    row.rail.as_str(),
                    row.status.as_str(),
                    row.current_period_end
                        .map_or_else(|| "never".to_string(), format_rfc3339),
                    row.id,
                );
            }
        }
        CompCmd::Remove { root_pub_hash } => {
            let removed = comp::remove(&repo, &root_pub_hash).await?;
            println!("removed {} comp row(s)", removed.rows);
            if !removed.wal_truncated {
                eprintln!("{WAL_NOT_EMPTIED}");
            }
        }
    }
    Ok(())
}

/// What an operator delete says when the rows are gone from the database file
/// but the write-ahead log could not be emptied behind them.
const WAL_NOT_EMPTIED: &str = "note: the write-ahead log could not be emptied (a reader held it, or \
     the checkpoint failed), so it may still hold deleted rows\' earlier bytes. A running \
     service tries again within the hour; with no service running, run this command \
     again";

/// Why `root delete` refused: `this_root` and `other_roots` count the rows that
/// `allow` does not cover, and `basic` says whether the free relay registration
/// is one more ([`RootDelete::Refused`]). It names every flag the delete needs,
/// those already given included, so the line can be typed as shown.
fn refusal_text(this_root: u64, other_roots: u64, basic: bool, allow: LiveRows) -> String {
    let mut counts = Vec::new();
    let mut other_mesh = "";
    if this_root > 0 {
        counts.push(format!("{this_root} row(s) of this root entitle right now"));
    }
    if other_roots > 0 {
        counts.push(format!(
            "{other_roots} row(s) under other roots that hold the same Apple purchase are still \
             marked active"
        ));
        other_mesh = " Another root is another mesh, which a request for this root does not \
             prove: check that the request covers it. That mesh may still be paying even if the \
             row's period has ended, because Apple's renewal notice can still be on its way. To \
             delete only this root's rows, use the by-hand procedure that the README names under \
             \"Deleting a root's rows on request\"; the rows under other roots then keep the Apple \
             id, and this command no longer finds them from this root. Afterwards run this command \
             again: it then reaches only this root's free relay registration, if it has one.";
    }
    let mut effects = String::new();
    if this_root + other_roots > 0 {
        effects.push_str(
            " Deleting a live row cancels nothing: for an App Store subscription Apple keeps \
             billing, the mesh loses its relay entitlement, and the row comes back when the \
             phone next presents the purchase.",
        );
    }
    if basic {
        counts.push("this root's free relay registration is live".to_string());
        effects.push_str(
            " Without its registration the mesh loses the free relays when its last voucher ends, \
             and it comes back when the phone registers the mesh again.",
        );
    }
    let mut flags = "--yes".to_string();
    if allow.this_root || this_root > 0 || basic {
        flags.push_str(" --include-live");
    }
    if allow.other_roots || other_roots > 0 {
        flags.push_str(" --include-other-root-live");
    }
    format!(
        "nothing deleted: {}.{other_mesh}{effects} To delete anyway, re-run with {flags}",
        counts.join(" and "),
    )
}

async fn run_root(db: PathBuf, cmd: RootCmd) -> anyhow::Result<()> {
    let RootCmd::Delete {
        root_pub_hash,
        yes,
        include_live,
        include_other_root_live,
    } = cmd;
    let Some(root) = comp::normalize_hash_hex(&root_pub_hash) else {
        anyhow::bail!("root_pub_hash must be 64 hex characters");
    };
    let pool = store::open(&db).await?;
    let repo = SqliteSubscriptionRepo::new(pool);
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
    )?;

    if !yes {
        let rows = repo.rows_for_deletion(&root).await?;
        let basic = repo.basic_registration(&root).await?;
        if rows.is_empty() && basic.is_none() {
            println!("no rows for this root");
            return Ok(());
        }
        for row in &rows {
            println!(
                "id={}  rail={}  status={}  until={}{}{}{}",
                row.id,
                row.rail.as_str(),
                row.status.as_str(),
                row.current_period_end
                    .map_or_else(|| "never".to_string(), format_rfc3339),
                if row.active_at(now) { "  LIVE" } else { "" },
                if row.root_pub_hash != root
                    && row.status == SubscriptionStatus::Active
                    && !row.active_at(now)
                {
                    "  PERIOD ENDED, STILL MARKED ACTIVE"
                } else {
                    ""
                },
                if row.root_pub_hash == root {
                    String::new()
                } else {
                    format!("  same Apple purchase, under root={}", row.root_pub_hash)
                },
            );
        }
        if let Some(end) = basic {
            println!(
                "free relay registration  until={}{}",
                format_rfc3339(end),
                if now < end { "  LIVE" } else { "" },
            );
        }
        anyhow::bail!(
            "nothing deleted: re-run with --yes to delete these {} row(s)",
            rows.len() + usize::from(basic.is_some())
        );
    }

    let allow = LiveRows {
        this_root: include_live,
        other_roots: include_other_root_live,
    };
    match repo.delete_root_rows(&root, allow, now).await? {
        RootDelete::Deleted {
            rows,
            live,
            other_roots,
            basic_registration,
            wal_truncated,
        } => {
            if other_roots == 0 {
                println!("deleted {rows} row(s) for this root ({live} were live)");
            } else {
                println!(
                    "deleted {rows} row(s) ({live} were live), {other_roots} of them under \
                     other roots that held the same Apple purchase"
                );
            }
            if basic_registration {
                println!("deleted this root's free relay registration");
            }
            if !wal_truncated {
                eprintln!("{WAL_NOT_EMPTIED}");
            }
            Ok(())
        }
        RootDelete::Refused {
            this_root,
            other_roots,
            basic_registration,
        } => anyhow::bail!(refusal_text(
            this_root,
            other_roots,
            basic_registration,
            allow
        )),
    }
}

/// The environment flag's vocabulary, shared by `serve` and `appstore` so the
/// two can never disagree about what `sandbox` means.
fn parse_environment(value: &str) -> anyhow::Result<Environment> {
    match value {
        "production" => Ok(Environment::Production),
        "sandbox" => Ok(Environment::Sandbox),
        "xcode" => Ok(Environment::Xcode),
        other => anyhow::bail!("environment must be production|sandbox|xcode (got {other:?})"),
    }
}

/// The `appstore` subcommand's shared credentials, as one struct.
struct AppStoreArgs {
    key_id: String,
    issuer_id: String,
    key_file: PathBuf,
    bundle_id: String,
    environment: String,
}

async fn run_appstore(args: AppStoreArgs, cmd: AppStoreCmd) -> anyhow::Result<()> {
    // A storekit-dev build compiles no Apple anchor, so it cannot verify a
    // response from Apple's servers — and an unverified response is exactly
    // what this client refuses to produce. Refuse the subcommand instead of
    // silently answering from an unpinned chain.
    anyhow::ensure!(
        !cfg!(feature = "storekit-dev"),
        "the `appstore` subcommand needs Apple's production anchors, which a \
         storekit-dev build does not compile in; use a default build"
    );

    let environment = parse_environment(&args.environment)?;
    let credentials =
        AscCredentials::load(&args.key_file, args.key_id, args.issuer_id, args.bundle_id)?;
    let api = AppStoreServerApi::new(credentials, environment, anchors::configured()?)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();

    match cmd {
        AppStoreCmd::Status {
            original_transaction_id,
            dump_dir,
        } => {
            let entries = api
                .subscription_status(&original_transaction_id, now)
                .await?;
            if entries.is_empty() {
                println!("no transactions (wrong environment, or Apple knows no such id)");
            }
            for entry in entries {
                let transaction = &entry.transaction;
                println!(
                    "product={}  environment={}  expires={}  revoked={}  txn={}",
                    transaction.product_id,
                    transaction.environment,
                    transaction
                        .expires_date
                        .map_or_else(|| "never".to_string(), |ms| format_rfc3339(ms / 1000)),
                    transaction
                        .revocation_date
                        .map_or_else(|| "no".to_string(), |ms| format_rfc3339(ms / 1000)),
                    transaction.transaction_id,
                );
                if let Some(dir) = &dump_dir {
                    let name = format!("transaction-{}.jws", transaction.signed_date);
                    let path = dump_fixture(dir, &name, &entry.transaction_raw)?;
                    println!("  wrote {}", path.display());
                    if let (Some(raw), Some(ms)) =
                        (&entry.renewal_raw, entry.renewal_signed_date_ms)
                    {
                        let path = dump_fixture(dir, &format!("renewal-{ms}.jws"), raw)?;
                        println!("  wrote {}", path.display());
                    }
                }
            }
        }
        AppStoreCmd::TestNotification {
            token: None,
            dump_dir: _,
        } => {
            let token = api.request_test_notification(now).await?;
            println!("test notification requested; poll it with:");
            println!("  proxenos-entitlementd appstore … test-notification --token {token}");
        }
        AppStoreCmd::TestNotification {
            token: Some(token),
            dump_dir,
        } => {
            let result = api.test_notification_result(&token, now).await?;
            println!(
                "first send attempt: {}",
                result
                    .first_send_attempt_result
                    .as_deref()
                    .unwrap_or("(not yet attempted)")
            );
            match (result.payload, result.raw) {
                (Some(payload), raw) => {
                    println!(
                        "delivered and verified: notificationType={}",
                        payload.notification_type
                    );
                    if let (Some(dir), Some(raw)) = (&dump_dir, raw) {
                        let path = dump_fixture(dir, &notification_fixture_name(&payload), &raw)?;
                        println!("  wrote {}", path.display());
                    }
                }
                _ => println!("no signed payload yet — retry in a few seconds"),
            }
        }
        AppStoreCmd::NotificationHistory {
            from,
            to,
            transaction_id,
            dump_dir,
        } => {
            let start_ms = parse_rfc3339_ms(&from)?;
            let end_ms = match to {
                Some(value) => parse_rfc3339_ms(&value)?,
                None => i64::try_from(now)? * 1000,
            };
            let entries = api
                .notification_history(start_ms, end_ms, transaction_id.as_deref(), now)
                .await?;
            if entries.is_empty() {
                // Written out loud: an empty capture must never read as one
                // that silently succeeded.
                println!("no notification records in range (nothing was written)");
            }
            for entry in entries {
                println!(
                    "{}  {}{}  attempts=[{}]",
                    format_rfc3339(entry.payload.signed_date / 1000),
                    entry.payload.notification_type,
                    entry
                        .payload
                        .subtype
                        .as_deref()
                        .map(|s| format!("/{s}"))
                        .unwrap_or_default(),
                    entry.send_attempt_results.join(","),
                );
                if let Some(dir) = &dump_dir {
                    let path =
                        dump_fixture(dir, &notification_fixture_name(&entry.payload), &entry.raw)?;
                    println!("  wrote {}", path.display());
                }
            }
        }
    }
    Ok(())
}

/// `notification-<signedDateMs>-<TYPE>[-<SUBTYPE>].jws` — chronology-sortable
/// and self-describing. Names are for humans; the fixture loader classifies
/// by verified content, never by filename.
fn notification_fixture_name(payload: &NotificationPayload) -> String {
    match &payload.subtype {
        Some(subtype) => format!(
            "notification-{}-{}-{subtype}.jws",
            payload.signed_date, payload.notification_type
        ),
        None => format!(
            "notification-{}-{}.jws",
            payload.signed_date, payload.notification_type
        ),
    }
}

/// Write one VERIFIED compact JWS as a fixture file. `create_new` refuses an
/// existing path — a re-run can never clobber a committed fixture.
fn dump_fixture(dir: &Path, name: &str, jws: &str) -> anyhow::Result<PathBuf> {
    use std::io::Write as _;
    std::fs::create_dir_all(dir)?;
    let path = dir.join(name);
    let mut file = std::fs::File::create_new(&path)
        .with_context(|| format!("refusing to overwrite {}", path.display()))?;
    // One trailing newline for POSIX-friendly diffs. The loader trims it;
    // trailing ASCII whitespace cannot alter a compact JWS.
    writeln!(file, "{jws}")?;
    Ok(path)
}

/// Parse an RFC 3339 timestamp to Apple milliseconds.
fn parse_rfc3339_ms(value: &str) -> anyhow::Result<i64> {
    let parsed = time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .with_context(|| format!("{value:?} is not an RFC 3339 timestamp"))?;
    Ok(i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000)?)
}

/// Render a unix-seconds bound as RFC 3339 with the `Z` suffix (the house
/// time-formatting convention).
fn format_rfc3339(ts: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(ts)
        .ok()
        .and_then(|dt| {
            dt.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| format!("unix:{ts}"))
}
