// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The served certificate's lapse check (owed release-readiness/t8/16).
//!
//! With `[relay.tls]` set, iroh-relay orders and renews the relay's
//! certificate itself, and agora holds no handle to it: a failed renewal
//! writes an ACME error line, a successful one writes no journal line, and the
//! first sign of a renewal that keeps failing is otherwise the lapse. So agora
//! dials its OWN HTTPS listener on a schedule and reads the dates of the
//! certificate it is serving right now. It never opens the ACME cache, whose
//! file starts with the private key.
//!
//! What it writes, under this module's target (`proxenos_agora::cert`):
//! - `info` "served certificate" whenever the served dates change, at the
//!   first check and at each renewal;
//! - `warn`, then `error` once at most 7 days (`LEAD`) are left, while a
//!   renewal is overdue; `error` once the certificate has lapsed; `warn` while
//!   it is not yet valid;
//! - `warn` "certificate check failed" when the read fails. The relay keeps
//!   serving and the next check runs on schedule.
//!
//! Every line but "served certificate" repeats at every check while it holds:
//! the point is that someone reads them (the agora README's reading contract).
//!
//! A plain-HTTP relay has no certificate and starts no check.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use tokio_util::sync::CancellationToken;
use x509_cert::Certificate;
use x509_cert::der::{DateTime, Decode as _};

use crate::config::RelaySection;

/// How often the check runs. The thresholds are days; 6 h adds at most 6 h
/// of lateness to [`GRACE`], and four loopback handshakes a day cost nothing.
pub(crate) const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

/// The first check's delay after the relay is up. An empty ACME cache
/// orders at once, so a fresh relay serves no certificate for a while; this
/// is a stated guess at "long enough for a first order", not a measurement.
/// A cached certificate is served from the start, so the delay only
/// postpones the first "served certificate" line.
pub(crate) const FIRST_CHECK: Duration = Duration::from_secs(10 * 60);

/// How long after the renewal point a renewal counts as overdue. The ACME
/// client orders at the renewal point and retries a failure after 1, 2,
/// 4 … s, doubling up to 2^16 s; the waits before that cap sum to
/// 2^16 − 1 s, about 18.2 h, so a renewal that succeeds anywhere in that
/// ramp never warns. Shortened to half the time left after the renewal
/// point, so a certificate whose lifetime is under 6 days still warns
/// before it lapses.
const GRACE: u64 = 24 * 3600;

/// How long before `not_after` an overdue renewal is an error rather than a
/// warning: the operator's number (ruling rr-cert-lapse-plan-2), the time a
/// rollback or a fix-forward redeploy needs. A certificate already inside it
/// when it becomes overdue reads `error` at once, with no warning stage.
const LEAD: u64 = 7 * 86_400;

/// The whole read's bound, from the connect to the end of the reply: a
/// listener that trickles bytes or never closes is cut off at it.
const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// A certificate's validity, in Unix seconds. Built only with
/// `not_before < not_after`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Validity {
    not_before: u64,
    not_after: u64,
}

impl Validity {
    pub(crate) fn new(not_before: u64, not_after: u64) -> Result<Self, ReadError> {
        if not_before < not_after {
            Ok(Self {
                not_before,
                not_after,
            })
        } else {
            Err(ReadError::BadValidity)
        }
    }

    /// The ACME client's renewal point: `not_after` minus a third of the
    /// lifetime (tokio-rustls-acme 0.11.0 `src/state.rs`, `process_cert`).
    fn renew_at(self) -> u64 {
        self.not_after - (self.not_after - self.not_before) / 3
    }
}

/// What the dates say at a given time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Healthy,
    NotYetValid,
    /// Past the renewal point by at least the grace. `lead_reached`: at
    /// most [`LEAD`] is left before `not_after`.
    Overdue {
        lead_reached: bool,
    },
    Lapsed,
}

/// The one decision, on fixed dates.
pub(crate) fn assess(validity: Validity, now: u64) -> Verdict {
    if now >= validity.not_after {
        return Verdict::Lapsed;
    }
    if now < validity.not_before {
        return Verdict::NotYetValid;
    }
    let renew_at = validity.renew_at();
    let grace = GRACE.min((validity.not_after - renew_at) / 2);
    if now >= renew_at + grace {
        Verdict::Overdue {
            lead_reached: validity.not_after - now <= LEAD,
        }
    } else {
        Verdict::Healthy
    }
}

/// Why a read failed. Each variant's text is the check's own error about
/// agora's own listener; none names a peer.
#[derive(Debug)]
pub(crate) enum ReadError {
    Connect(String),
    Tls(String),
    Decode(String),
    BadValidity,
    Task(String),
}

impl ReadError {
    /// The journal's `reason` word.
    pub(crate) fn reason(&self) -> &'static str {
        match self {
            Self::Connect(_) => "connect",
            Self::Tls(_) => "tls",
            Self::Decode(_) => "decode",
            Self::BadValidity => "bad_validity",
            Self::Task(_) => "task",
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(e) | Self::Tls(e) | Self::Decode(e) | Self::Task(e) => f.write_str(e),
            Self::BadValidity => f.write_str("not_after is not after not_before"),
        }
    }
}

/// The address the check dials: an unspecified bind on the same family's
/// loopback, any other address as it is.
pub(crate) fn dial_addr(bound: SocketAddr) -> SocketAddr {
    let ip = match bound.ip() {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bound.port())
}

/// What the check dials and the name it sends, or `None` for a plain-HTTP
/// relay (no certificate, no check).
pub(crate) fn target(
    section: &RelaySection,
    https: Option<SocketAddr>,
) -> Option<(SocketAddr, String)> {
    let tls = section.tls.as_ref()?;
    Some((dial_addr(https?), tls.domain.clone()))
}

/// Start the check for a relay whose HTTPS listener is bound at `https`;
/// nothing for a plain-HTTP relay. It stops when `cancel` fires; a read in
/// flight then finishes within [`IO_TIMEOUT`].
pub(crate) fn spawn(section: &RelaySection, https: Option<SocketAddr>, cancel: CancellationToken) {
    if let Some((addr, domain)) = target(section, https) {
        tokio::spawn(watch(addr, domain, cancel));
    }
}

async fn watch(addr: SocketAddr, domain: String, cancel: CancellationToken) {
    let mut ticks =
        tokio::time::interval_at(tokio::time::Instant::now() + FIRST_CHECK, CHECK_INTERVAL);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last = None;
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = ticks.tick() => {}
        }
        let name = domain.clone();
        let result = tokio::task::spawn_blocking(move || read(addr, &name))
            .await
            .unwrap_or_else(|e| Err(ReadError::Task(e.to_string())));
        last = report(result, last, crate::boot::now_unix());
    }
}

/// Write the journal lines for one check; return the dates to compare the
/// next check with (a failed read keeps the last ones).
pub(crate) fn report(
    result: Result<Validity, ReadError>,
    last: Option<Validity>,
    now: u64,
) -> Option<Validity> {
    let validity = match result {
        Ok(validity) => validity,
        Err(e) => {
            tracing::warn!(reason = %e.reason(), error = %e, "certificate check failed");
            return last;
        }
    };
    let not_before = Rfc3339(validity.not_before);
    let not_after = Rfc3339(validity.not_after);
    let renew_at = Rfc3339(validity.renew_at());
    if last != Some(validity) {
        tracing::info!(
            %not_before, %not_after, %renew_at,
            "served certificate"
        );
    }
    match assess(validity, now) {
        Verdict::Healthy => {}
        Verdict::NotYetValid => tracing::warn!(
            %not_before, %not_after,
            "served certificate is not yet valid"
        ),
        Verdict::Overdue {
            lead_reached: false,
        } => tracing::warn!(
            %not_after, %renew_at,
            "certificate renewal overdue"
        ),
        Verdict::Overdue { lead_reached: true } => tracing::error!(
            %not_after, %renew_at,
            "certificate renewal overdue"
        ),
        Verdict::Lapsed => tracing::error!(%not_after, "served certificate has lapsed"),
    }
    Some(validity)
}

/// Unix seconds as RFC 3339 UTC (der's `DateTime` prints that form), bare in
/// the journal; the raw seconds past der's range.
struct Rfc3339(u64);

impl fmt::Display for Rfc3339 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match DateTime::from_unix_duration(Duration::from_secs(self.0)) {
            Ok(at) => at.fmt(f),
            Err(_) => write!(f, "{}s", self.0),
        }
    }
}

/// One read: a TLS handshake with the listener at `addr` (SNI `domain`),
/// one fixed `GET /healthz`, and the leaf's validity. Blocking; it ends
/// within [`IO_TIMEOUT`].
pub(crate) fn read(addr: SocketAddr, domain: &str) -> Result<Validity, ReadError> {
    read_within(addr, domain, IO_TIMEOUT)
}

/// [`read`], ending within `bound` (a test passes a shorter one).
fn read_within(addr: SocketAddr, domain: &str, bound: Duration) -> Result<Validity, ReadError> {
    let until = Instant::now() + bound;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let recorder = Arc::new(RecordLeaf {
        provider: provider.clone(),
        leaf: Mutex::new(None),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| ReadError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let name =
        ServerName::try_from(domain.to_owned()).map_err(|e| ReadError::Tls(e.to_string()))?;
    let conn = rustls::ClientConnection::new(Arc::new(config), name)
        .map_err(|e| ReadError::Tls(e.to_string()))?;

    let sock =
        TcpStream::connect_timeout(&addr, bound).map_err(|e| ReadError::Connect(e.to_string()))?;
    let mut tls = rustls::StreamOwned::new(conn, Deadline { sock, until });
    // The write drives the handshake; a handshake failure surfaces here.
    let request = format!("GET /healthz HTTP/1.1\r\nHost: {domain}\r\nConnection: close\r\n\r\n");
    tls.write_all(request.as_bytes())
        .and_then(|()| tls.flush())
        .map_err(|e| ReadError::Tls(e.to_string()))?;
    // The reply is read so the connection ends the way a client's does; its
    // bytes are dropped and its status is not judged, and an error past the
    // handshake changes nothing the check reads.
    let mut sink = [0u8; 4096];
    while tls.read(&mut sink).is_ok_and(|n| n > 0) {}

    let leaf = recorder
        .leaf
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or_else(|| ReadError::Tls("the handshake carried no certificate".to_string()))?;
    let cert = Certificate::from_der(&leaf).map_err(|e| ReadError::Decode(e.to_string()))?;
    let validity = cert.tbs_certificate().validity();
    Validity::new(
        validity.not_before.to_unix_duration().as_secs(),
        validity.not_after.to_unix_duration().as_secs(),
    )
}

/// The socket under the check's TLS stream: each read and write may take
/// only the time left before `until`, so the whole read ends by then.
struct Deadline {
    sock: TcpStream,
    until: Instant,
}

impl Deadline {
    fn left(&self) -> io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(left)
        }
    }
}

impl Read for Deadline {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.left()?;
        self.sock.set_read_timeout(Some(left))?;
        self.sock.read(buf)
    }
}

impl Write for Deadline {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let left = self.left()?;
        self.sock.set_write_timeout(Some(left))?;
        self.sock.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sock.flush()
    }
}

/// The check's certificate verifier: it records the leaf the listener
/// serves and accepts it. The check wants that certificate's dates, not an
/// identity: it dials agora's own listener, sends no client certificate and
/// only the fixed `GET /healthz`, and trusts nothing it reads. The handshake
/// signatures are still checked, by the provider's own functions. Built
/// inside each [`read`] and never exported, so nothing else can verify a
/// peer with it.
#[derive(Debug)]
struct RecordLeaf {
    provider: Arc<CryptoProvider>,
    leaf: Mutex<Option<Vec<u8>>>,
}

impl ServerCertVerifier for RecordLeaf {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.leaf.lock().unwrap_or_else(PoisonError::into_inner) = Some(end_entity.to_vec());
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::RwLock;

    use iroh_relay::server as relay;
    use proxenos_mesh_cert::AuthorizedSet;

    use super::*;
    use crate::access::MeshAccessControl;
    use crate::config::TlsSection;

    const DAY: u64 = 86_400;
    const HOUR: u64 = 3600;
    /// 2026-01-01T00:00:00Z.
    const T0: u64 = 1_767_225_600;

    fn validity(lifetime: u64) -> Validity {
        Validity::new(T0, T0 + lifetime).expect("valid")
    }

    /// The decision at its edges, on fixed dates, for four lifetimes: the
    /// lifetime is read from the certificate, never assumed.
    #[test]
    fn the_verdict_at_each_edge() {
        use Verdict::*;
        let overdue_warn = Overdue {
            lead_reached: false,
        };
        let overdue_error = Overdue { lead_reached: true };
        let d90 = validity(90 * DAY);
        // renew_at = T0 + 60 d; grace 24 h.
        let d6 = validity(6 * DAY);
        // renew_at = T0 + 4 d; grace min(24 h, 1 d) = 24 h.
        let d3 = validity(3 * DAY);
        // renew_at = T0 + 2 d; grace min(24 h, 12 h) = 12 h.
        let d365 = validity(365 * DAY);
        // renew_at = T0 + 243 d 8 h; grace 24 h.
        let cases: &[(&str, Validity, u64, Verdict)] = &[
            ("90d before renew", d90, T0 + 60 * DAY - 1, Healthy),
            ("90d grace - 1s", d90, T0 + 61 * DAY - 1, Healthy),
            ("90d grace", d90, T0 + 61 * DAY, overdue_warn),
            ("90d lead + 1s", d90, T0 + 83 * DAY - 1, overdue_warn),
            ("90d lead", d90, T0 + 83 * DAY, overdue_error),
            ("90d not_after - 1s", d90, T0 + 90 * DAY - 1, overdue_error),
            ("90d not_after", d90, T0 + 90 * DAY, Lapsed),
            ("90d not_before - 1s", d90, T0 - 1, NotYetValid),
            ("90d not_before", d90, T0, Healthy),
            ("6d grace - 1s", d6, T0 + 5 * DAY - 1, Healthy),
            (
                "6d grace: inside the lead at once",
                d6,
                T0 + 5 * DAY,
                overdue_error,
            ),
            (
                "3d half grace - 1s",
                d3,
                T0 + 2 * DAY + 12 * HOUR - 1,
                Healthy,
            ),
            ("3d half grace", d3, T0 + 2 * DAY + 12 * HOUR, overdue_error),
            (
                "365d grace - 1s",
                d365,
                T0 + 244 * DAY + 8 * HOUR - 1,
                Healthy,
            ),
            ("365d grace", d365, T0 + 244 * DAY + 8 * HOUR, overdue_warn),
        ];
        for (name, v, now, want) in cases {
            assert_eq!(assess(*v, *now), *want, "{name}");
        }
        assert!(matches!(Validity::new(T0, T0), Err(ReadError::BadValidity)));
        assert!(matches!(
            Validity::new(T0 + 1, T0),
            Err(ReadError::BadValidity)
        ));
    }

    #[test]
    fn an_unspecified_bind_is_dialled_on_its_loopback() {
        let cases = [
            ("0.0.0.0:443", "127.0.0.1:443"),
            ("[::]:443", "[::1]:443"),
            ("192.0.2.10:8443", "192.0.2.10:8443"),
            ("[2001:db8::1]:443", "[2001:db8::1]:443"),
        ];
        for (bound, want) in cases {
            let bound: SocketAddr = bound.parse().expect("bound");
            assert_eq!(dial_addr(bound).to_string(), want, "{bound}");
        }
    }

    fn section(tls: bool) -> RelaySection {
        RelaySection {
            http_bind: "127.0.0.1:3340".parse().expect("http bind"),
            tls: tls.then(|| TlsSection {
                https_bind: "0.0.0.0:443".parse().expect("https bind"),
                domain: "relay.example.org".to_string(),
                contact: "ops@example.org".to_string(),
                prod_acme: false,
                cache_dir: PathBuf::from("/nonexistent/acme"),
            }),
            entitlement: None,
        }
    }

    /// A TLS relay is checked at its bound HTTPS address with its domain as
    /// the name; a plain-HTTP relay is not checked.
    #[test]
    fn only_a_tls_relay_is_checked() {
        let https: SocketAddr = "0.0.0.0:443".parse().expect("addr");
        assert_eq!(
            target(&section(true), Some(https)),
            Some((
                "127.0.0.1:443".parse().expect("addr"),
                "relay.example.org".to_string()
            ))
        );
        assert_eq!(target(&section(false), None), None);
        assert_eq!(target(&section(false), Some(https)), None);
    }

    /// The rig's relay: spawned in-process, HTTPS on loopback, serving one
    /// self-signed certificate for `relay.example.org` dated 2026-01-01 to
    /// 2026-03-01 through iroh-relay's `CertConfig::Manual`, on
    /// [`crate::relay::relay_tls_provider`], the provider agora's relay takes.
    async fn spawn_relay() -> relay::Server {
        let mut params =
            rcgen::CertificateParams::new(vec!["relay.example.org".to_string()]).expect("params");
        params.not_before = rcgen::date_time_ymd(2026, 1, 1);
        params.not_after = rcgen::date_time_ymd(2026, 3, 1);
        let key = rcgen::KeyPair::generate().expect("key");
        let cert = params.self_signed(&key).expect("self-signed");
        let server_tls =
            rustls::ServerConfig::builder_with_provider(crate::relay::relay_tls_provider())
                .with_safe_default_protocol_versions()
                .expect("protocols")
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.der().clone()],
                    rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
                )
                .expect("server cert");

        let gate = Arc::new(MeshAccessControl::new(
            Arc::new(RwLock::new(AuthorizedSet::default())),
            None,
        ));
        let mut relay_config =
            relay::RelayConfig::new("127.0.0.1:0".parse::<SocketAddr>().expect("http"));
        relay_config.access = gate;
        relay_config.tls = Some(relay::TlsConfig::new(
            "127.0.0.1:0".parse::<SocketAddr>().expect("https"),
            relay::CertConfig::Manual {
                server_config: server_tls,
            },
        ));
        let mut config = relay::ServerConfig::default();
        config.relay = Some(relay_config);
        relay::Server::spawn(config).await.expect("relay spawns")
    }

    /// The read against a relay spawned in-process with a certificate of a
    /// chosen lifetime returns exactly that certificate's dates, and the
    /// connection ends cleanly: iroh-relay counts no errored connection (the
    /// counter it increments with its "failed to handle connection" error
    /// line, which the journal leaves out).
    ///
    /// The test-only seam: the relay serves the certificate through
    /// iroh-relay's `CertConfig::Manual`, since ACME cannot run offline; the
    /// production `CertConfig::LetsEncrypt` acceptor is not exercised here.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_read_returns_the_served_certificates_dates() {
        let server = spawn_relay().await;
        let https = server.https_addr().expect("HTTPS listener bound");

        let got = tokio::task::spawn_blocking(move || read(https, "relay.example.org"))
            .await
            .expect("the read's task")
            .expect("the read");
        // 2026-01-01T00:00:00Z and 2026-03-01T00:00:00Z.
        assert_eq!(got, Validity::new(T0, 1_772_323_200).expect("valid"));

        let metrics = server.metrics().server.clone();
        tokio::time::timeout(Duration::from_secs(10), async {
            while metrics.http_connections_closed.get() < 1 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the relay closed the check's connection");
        // iroh-relay counts `errored` after `closed` in the same connection
        // task, with no await between; the shutdown ends that task, so the
        // count read after it is final.
        server.shutdown().await.expect("relay stops");
        assert_eq!(metrics.http_connections_errored.get(), 0);
    }

    /// The relay's HTTPS listener, on the provider agora builds it with,
    /// agrees on the post-quantum hybrid X25519MLKEM768 with a client that
    /// offers it first, as an iroh 1.7 seat's relay client does (iroh-relay's
    /// default provider). A relay on a provider without the hybrid agrees on
    /// X25519 and fails this.
    ///
    /// Unobserved: the production `CertConfig::LetsEncrypt` line in
    /// `server_config` (ACME cannot run offline), which this rig replaces
    /// with `CertConfig::Manual` on the same `relay_tls_provider`; and the
    /// QAD listener, which iroh-relay builds from the relay's TLS config and
    /// this test does not dial.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_relay_tls_agrees_on_the_post_quantum_hybrid() {
        let server = spawn_relay().await;
        let https = server.https_addr().expect("HTTPS listener bound");

        let group = tokio::task::spawn_blocking(move || {
            let provider = iroh_relay::tls::default_provider();
            let verifier = Arc::new(RecordLeaf {
                provider: provider.clone(),
                leaf: Mutex::new(None),
            });
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("protocols")
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth();
            let name = ServerName::try_from("relay.example.org").expect("name");
            let mut conn = rustls::ClientConnection::new(Arc::new(config), name).expect("client");
            let mut sock =
                TcpStream::connect_timeout(&https, Duration::from_secs(10)).expect("connect");
            sock.set_read_timeout(Some(Duration::from_secs(10)))
                .expect("read timeout");
            sock.set_write_timeout(Some(Duration::from_secs(10)))
                .expect("write timeout");
            while conn.is_handshaking() {
                conn.complete_io(&mut sock).expect("handshake");
            }
            conn.negotiated_key_exchange_group().map(|g| g.name())
        })
        .await
        .expect("the client's task");
        server.shutdown().await.expect("relay stops");

        assert_eq!(group, Some(rustls::NamedGroup::X25519MLKEM768));
    }

    /// A listener that keeps a handshake going a byte at a time never trips
    /// a per-step timeout; the read is cut off at its whole bound.
    #[test]
    fn a_trickling_listener_is_cut_off_at_the_bound() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let feeder = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().expect("accept");
            // A handshake record header announcing 16 KiB, then one byte at
            // a time for at most 5 s.
            let _ = peer.write_all(&[0x16, 0x03, 0x03, 0x40, 0x00]);
            let stop = Instant::now() + Duration::from_secs(5);
            while Instant::now() < stop && peer.write_all(&[0]).is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let started = Instant::now();
        let got = read_within(addr, "relay.example.org", Duration::from_secs(1));
        let took = started.elapsed();
        assert!(matches!(got, Err(ReadError::Tls(_))), "{got:?}");
        // At least most of the bound: the read waited for the deadline
        // rather than failing on the record at once.
        assert!(took >= Duration::from_millis(900), "the read took {took:?}");
        assert!(took < Duration::from_secs(3), "the read took {took:?}");
        feeder.join().expect("the feeder");
    }

    /// A listener that is not there fails the read as `connect`, never a
    /// panic.
    #[test]
    fn a_closed_port_fails_as_connect() {
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .expect("bind")
            .local_addr()
            .expect("addr");
        // The listener is dropped here, so the port refuses.
        let err = read(addr, "relay.example.org").expect_err("nothing listens");
        assert_eq!(err.reason(), "connect", "{err}");
    }
}
