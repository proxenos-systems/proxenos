// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The proxenos-entitlementd binary: `serve` + the on-box `comp` CLI +
//! `keygen`. One artifact on purpose — the comp CLI is `docker exec`-able
//! against the deployed service's store at 10.4 without a second binary.
//! All logic lives in the library ([`proxenos_entitlementd`]); this shell
//! parses, wires, and prints.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use proxenos_entitlementd::appstore::AppStorePolicy;
use proxenos_entitlementd::appstore::anchors;
use proxenos_entitlementd::appstore::model::Environment;
use proxenos_entitlementd::routes::{AppState, AppStoreConfig, RateLimitConfig, router};
use proxenos_entitlementd::signer::{SoftwareVoucherSigner, VoucherSigner as _, generate_key_file};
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
        /// Trust `X-Forwarded-For` for client-IP attribution. Set ONLY behind a
        /// reverse proxy that overwrites the header — a proxy that appends
        /// lets clients forge the value and mint themselves a fresh
        /// rate-limit bucket per request.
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
    /// the public half — pin the SEC1 hex on relays.
    Keygen {
        /// Where to write the seed file.
        #[arg(long)]
        out: PathBuf,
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
        Cmd::Keygen { out } => {
            let signer = generate_key_file(&out)?;
            println!("issuer key written: {} (mode 0600)", out.display());
            println!("issuer_pub_sec1: {}", encode_hex(&signer.issuer_pub_sec1()));
            println!("issuer_key_id:   {}", encode_hex(&signer.issuer_key_id()));
            Ok(())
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
            let environment = match app_store_environment.as_str() {
                "production" => Environment::Production,
                "sandbox" => Environment::Sandbox,
                "xcode" => Environment::Xcode,
                other => anyhow::bail!(
                    "--app-store-environment must be production|sandbox|xcode (got {other:?})"
                ),
            };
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
