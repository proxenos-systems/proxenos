// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The proxenos-entitlementd binary: `serve` + the on-box `comp` CLI +
//! `keygen` + the `appstore` operator calls. One artifact on purpose — the
//! comp CLI and the Apple reconciliation calls are `docker exec`-able against
//! the deployed service without a second binary, which is what lets this
//! service ship with no administrative HTTP surface at all (ADR 0028).
//! All logic lives in the library ([`proxenos_entitlementd`]); this shell
//! parses, wires, and prints.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use proxenos_entitlementd::appstore::AppStorePolicy;
use proxenos_entitlementd::appstore::anchors;
use proxenos_entitlementd::appstore::client::{AppStoreServerApi, AscCredentials};
use proxenos_entitlementd::appstore::model::Environment;
use proxenos_entitlementd::routes::{AppState, AppStoreConfig, RateLimitConfig, router};
use proxenos_entitlementd::signer::{
    SoftwareVoucherSigner, VoucherSigner as _, generate_key_file, write_public_key_file,
};
use proxenos_entitlementd::store::SqliteSubscriptionRepo;
use proxenos_entitlementd::{comp, encode_hex, store};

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
    /// App Store rail is configured.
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

#[derive(Subcommand)]
enum AppStoreCmd {
    /// What Apple says about one subscription, verified through the same H6
    /// predicate as a pushed notification.
    Status {
        /// Apple's `originalTransactionId`.
        original_transaction_id: String,
    },
    /// Ask Apple to deliver a TEST notification to the configured URL. Run
    /// this BEFORE any purchase — it is the only way to learn the URL is
    /// wrong while nothing depends on it yet.
    TestNotification {
        /// Poll a token from an earlier request instead of asking for a new
        /// one (Apple needs a moment to attempt delivery).
        #[arg(long)]
        token: Option<String>,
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    match Cli::parse().cmd {
        Cmd::Serve {
            listen,
            db,
            issuer_key_file,
            rate_limit,
            rate_window_secs,
            trust_forwarded_for,
            app_store_bundle_id,
            app_store_product_ids,
            app_store_environment,
        } => {
            serve(ServeArgs {
                listen,
                db,
                issuer_key_file,
                rate_limit,
                rate_window_secs,
                trust_forwarded_for,
                app_store_bundle_id,
                app_store_product_ids,
                app_store_environment,
            })
            .await
        }
        Cmd::Comp { db, cmd } => run_comp(db, cmd).await,
        Cmd::Keygen { out, pub_out } => {
            let signer = generate_key_file(&out)?;
            println!("issuer key written: {} (mode 0600)", out.display());
            println!("issuer_pub_sec1: {}", encode_hex(&signer.issuer_pub_sec1()));
            println!("issuer_key_id:   {}", encode_hex(&signer.issuer_key_id()));
            if let Some(pub_out) = pub_out {
                write_public_key_file(&pub_out, &signer.issuer_pub_sec1())
                    .with_context(|| format!("write {}", pub_out.display()))?;
                println!(
                    "issuer pub written: {} (65 raw bytes — pin THIS path in \
                     [relay.entitlement] issuer_pubs)",
                    pub_out.display()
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
    rate_limit: u32,
    rate_window_secs: u64,
    trust_forwarded_for: bool,
    app_store_bundle_id: Option<String>,
    app_store_product_ids: Vec<String>,
    app_store_environment: String,
}

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    let ServeArgs {
        listen,
        db,
        issuer_key_file,
        rate_limit,
        rate_window_secs,
        trust_forwarded_for,
        app_store_bundle_id,
        app_store_product_ids,
        app_store_environment,
    } = args;

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let pool = store::open(&db).await?;
    let repo = SqliteSubscriptionRepo::new(pool);
    let signer = SoftwareVoucherSigner::load(&issuer_key_file)?;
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

    // The App Store rail mounts only when fully specified. A half-configured
    // rail is refused at startup rather than served in a state where some
    // purchases would bind and others silently would not.
    match app_store_bundle_id {
        Some(bundle_id) => {
            anyhow::ensure!(
                !app_store_product_ids.is_empty(),
                "--app-store-bundle-id requires at least one --app-store-product-id"
            );
            let environment = parse_environment(&app_store_environment)?;
            let anchors = anchors::configured()?;
            tracing::info!(
                bundle_id = %bundle_id,
                products = ?app_store_product_ids,
                environment = environment.as_str(),
                "app store rail enabled"
            );
            state = state.with_app_store(AppStoreConfig {
                policy: AppStorePolicy {
                    bundle_id,
                    product_ids: app_store_product_ids,
                    environment,
                },
                anchors,
            });
        }
        None => tracing::info!("app store rail not configured; /v1/subscribe is not mounted"),
    }
    let listener = tokio::net::TcpListener::bind(listen).await?;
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
            println!("removed {removed} comp row(s)");
        }
    }
    Ok(())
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
        } => {
            let transactions = api
                .subscription_status(&original_transaction_id, now)
                .await?;
            if transactions.is_empty() {
                println!("no transactions (wrong environment, or Apple knows no such id)");
            }
            for transaction in transactions {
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
            }
        }
        AppStoreCmd::TestNotification { token: None } => {
            let token = api.request_test_notification(now).await?;
            println!("test notification requested; poll it with:");
            println!("  proxenos-entitlementd appstore … test-notification --token {token}");
        }
        AppStoreCmd::TestNotification { token: Some(token) } => {
            let result = api.test_notification_result(&token, now).await?;
            println!(
                "first send attempt: {}",
                result
                    .first_send_attempt_result
                    .as_deref()
                    .unwrap_or("(not yet attempted)")
            );
            match result.payload {
                Some(payload) => println!(
                    "delivered and verified: notificationType={}",
                    payload.notification_type
                ),
                None => println!("no signed payload yet — retry in a few seconds"),
            }
        }
    }
    Ok(())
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
