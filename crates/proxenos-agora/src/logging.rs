// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The process log subscriber (`future/0188`): what agora writes to its
//! journal.
//!
//! The relay terminates TLS itself, so the client address it sees is the real
//! one, and iroh-relay runs every connection inside
//! `info_span!("conn", peer = %peer_addr)`. The default `fmt()` formatter
//! prints every enclosing span's fields on every line, so each access line
//! used to carry the client's IP and port next to its endpoint id. Three
//! measures, each enough for a different line:
//!
//! - **An allow-list, outside `RUST_LOG`'s reach.** Below `error`, the journal
//!   admits only agora's own targets (`journal_admits`). Every other crate
//!   (iroh, iroh-relay, the QUIC and network stack under them, the shared
//!   `proxenos-mesh`) reaches it only at `error`: iroh writes peer addresses
//!   into WARN messages themselves, and no list of crates to deny stays
//!   complete. The filter sits on the journal layer, so no directive (a more
//!   specific target, or a span-scoped one such as `[conn]=warn`) widens it.
//!   Widening it is a rebuild, deliberately. Of the `error` lines, most of
//!   those a stranger can cause at will are left out too (`stranger_driven`,
//!   which names the one that stays).
//! - **No span context, and only listed fields.** [`SpanlessFormat`] writes
//!   the time, level, target, the message, and of the event's OWN fields only
//!   those named in [`JOURNAL_FIELDS`]: identity-free names, taken from the
//!   lines agora and the shared coordinator write today. Every other field is
//!   dropped, whatever the line's level or crate, so a new or renamed field
//!   carrying a device id (`peer`, `endpoint_id`, `slot`, …) cannot reach the
//!   journal by accident; printing one takes a reviewed edit to the list. A
//!   span field never reaches the journal either.
//! - **Access lines at `debug`** ([`crate::events`]): an endpoint id is a
//!   device identifier, slot or no slot.

use std::fmt;

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer as _, fmt as tsfmt};

/// The filter when `RUST_LOG` is unset or does not parse.
const DEFAULT_FILTER: &str = "info";

/// The only fields the journal prints (the message aside), on any line. Every
/// name is identity-free in every line that uses it today:
/// - counts and epochs: `count`, `members`, `pruned`, `forgotten`, `epoch`,
///   `candidate`, `current`, `installed`, `floor`, and the handshakes that
///   hold a slot by where they came from: `unproven`, `proven`, `relayed`;
/// - outcomes and reasons: `event`, `detail` (an access decision's reason),
///   `reason`, `error`, `res`, `source` (`boot`, `publish` or
///   `reevaluate`), `policy`;
/// - agora's OWN identity and configuration: `coordinator_id` (its own
///   endpoint, on the two startup lines), `http`, `https`, `qad`, `domain`,
///   `prod_acme`, `path`, `boot_snapshot`, `issuer_pub`, `issuer_key_id`;
/// - agora's OWN certificate's dates, which every TLS client of the relay
///   receives: `not_before`, `not_after`, `renew_at` ([`crate::cert`]). On
///   the certificate check's lines, `error` carries only that check's own
///   error text about agora's own listener.
///
/// Not listed, so never printed: `peer`, `endpoint_id`, `slot`,
/// `connection_id`, and any field a future line adds until it is listed here.
pub const JOURNAL_FIELDS: &[&str] = &[
    "count",
    "members",
    "pruned",
    "forgotten",
    "epoch",
    "candidate",
    "current",
    "installed",
    "already_current",
    "refused",
    "coordinator_per_source_live_conns",
    "door_per_source_live_conns",
    "floor",
    "unproven",
    "proven",
    "relayed",
    "event",
    "detail",
    "reason",
    "error",
    "res",
    "source",
    "policy",
    "coordinator_id",
    "http",
    "https",
    "qad",
    "domain",
    "prod_acme",
    "path",
    "boot_snapshot",
    "issuer_pub",
    "issuer_key_id",
    "not_before",
    "not_after",
    "renew_at",
];

/// Whether the journal layer may write `meta`: agora's own targets at
/// whatever `RUST_LOG` enables, and every other target only at `error` and
/// only when no stranger drives the line ([`stranger_driven`]).
/// `agora` is the target agora's coordinator half logs under (its store,
/// and the shared `coord_server`).
fn journal_admits(meta: &Metadata<'_>) -> bool {
    let target = meta.target();
    target == "agora"
        || target.starts_with("proxenos_agora")
        || (*meta.level() <= Level::ERROR && !stranger_driven(meta))
}

/// Library `error` lines anyone who can reach the box can cause at will, with
/// no admission: enough of them could meet the system journal's rate limit and
/// drop agora's own lines with them (owed t9/104, ruling
/// rr-agora-journal-lines-1). Told apart by target and field NAME, never by
/// message text; read in iroh and iroh-relay 1.7.0, so a version move re-reads
/// them:
/// - the relay listener's `failed to handle connection`, which has an `error`
///   field. Its `failed to accept connection` (out of file descriptors, say)
///   has none, and stays;
/// - `invalid mapped address`, from the socket and from an incoming connection
///   whose address is asked for, as accepting one does. Both have a
///   `mapped_addr` field;
/// - the socket's address map, whose lines have no field to go by. With them
///   goes the one other line of that target, `RemoteStateActor panicked`;
/// - the socket's sender, whose only error lines are the three `unknown …
///   MappedAddr, dropped transmit`: a stateless reply to a datagram whose
///   source is in iroh's mapped range. Its relay half logs under a target of
///   its own, and stays.
///
/// One such line stays: `Failed to serve connection` under
/// `iroh_relay::server`, from a TLS relay's plain-HTTP port. It has no field,
/// and a failed certificate order's error has the same target and none either,
/// so only the text tells them apart.
fn stranger_driven(meta: &Metadata<'_>) -> bool {
    let has = |field: &str| meta.fields().field(field).is_some();
    match meta.target() {
        "iroh_relay::server::http_server" => has("error"),
        "iroh::socket" | "iroh::endpoint::connection" => has("mapped_addr"),
        "iroh::socket::remote_map" | "iroh::socket::transports" => true,
        _ => false,
    }
}

/// The subscriber `main` installs. `rust_log` is `RUST_LOG`'s value, passed in
/// so a test can build the production subscriber without touching the
/// process environment.
pub fn subscriber<W>(rust_log: Option<&str>, writer: W) -> impl Subscriber + Send + Sync
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let filter = rust_log
        .and_then(|value| EnvFilter::try_new(value).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT_FILTER));
    let journal = tsfmt::layer()
        .with_ansi(false)
        .event_format(SpanlessFormat)
        .with_writer(writer)
        .with_filter(filter_fn(journal_admits));
    tracing_subscriber::registry().with(filter).with(journal)
}

/// A `log` record bridged into tracing arrives at a shared callsite whose
/// target is `log`; its real target rides the `log.target` field. This is
/// what the default formatter's `normalized_metadata` reads, without a direct
/// `tracing-log` dependency.
struct LogTarget(Option<String>);

impl Visit for LogTarget {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "log.target" {
            self.0 = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn fmt::Debug) {}
}

/// The event's message and its [`JOURNAL_FIELDS`], as `message name=value …`.
struct JournalFields<'a, 'w> {
    writer: &'a mut Writer<'w>,
    result: fmt::Result,
    /// Whether a token was written: a separator goes BEFORE each later one,
    /// so no line ends in a space.
    started: bool,
}

impl Visit for JournalFields<'_, '_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.write(format_args!("{value}"));
        } else {
            self.record_debug(field, &value);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let name = field.name();
        if name == "message" {
            self.write(format_args!("{value:?}"));
        } else if JOURNAL_FIELDS.contains(&name) {
            self.write(format_args!("{name}={value:?}"));
        }
    }
}

impl JournalFields<'_, '_> {
    fn write(&mut self, args: fmt::Arguments<'_>) {
        if self.result.is_ok() && self.started {
            self.result = self.writer.write_str(" ");
        }
        if self.result.is_ok() {
            self.result = self.writer.write_fmt(args);
        }
        self.started = true;
    }
}

/// `<time> <LEVEL> <target>: <message> <fields>` — the default text layout
/// minus the span context and every unlisted field. [`subscriber`] also
/// turns ANSI colour off: the journal is the reader, and escape codes in
/// field names defeat a plain `grep`.
pub struct SpanlessFormat;

impl<S, N> FormatEvent<S, N> for SpanlessFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        SystemTime.format_time(&mut writer)?;
        let meta = event.metadata();
        let mut bridged = LogTarget(None);
        if meta.target() == "log" {
            event.record(&mut bridged);
        }
        let target = bridged.0.as_deref().unwrap_or(meta.target());
        write!(writer, " {:>5} {target}: ", meta.level())?;
        let mut fields = JournalFields {
            writer: &mut writer,
            result: Ok(()),
            started: false,
        };
        event.record(&mut fields);
        fields.result?;
        writeln!(writer)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Run `body` under the production subscriber; return what it wrote.
    fn written(rust_log: Option<&str>, body: impl FnOnce()) -> String {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let sink = buf.clone();
        let make = move || Sink(sink.clone());
        tracing::subscriber::with_default(subscriber(rust_log, make), body);
        let bytes = buf.lock().expect("buffer lock").clone();
        String::from_utf8(bytes).expect("UTF-8")
    }

    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buffer lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// iroh-relay's connection span shape: an enclosing span's field never
    /// reaches a line, even an info line the filter admits.
    #[test]
    fn no_line_carries_an_enclosing_spans_fields() {
        let out = written(None, || {
            let span = tracing::info_span!("conn", peer = %"203.0.113.7:4433");
            let _entered = span.enter();
            tracing::info!(reason = "kept", "inside the connection span");
        });
        assert!(
            out.contains("inside the connection span") && out.contains("reason=\"kept\""),
            "{out}"
        );
        assert!(!out.contains("203.0.113.7"), "a span field leaked: {out}");
        assert!(
            !out.contains("conn{") && !out.contains("conn:"),
            "the span was named: {out}"
        );
    }

    /// Below `error`, only agora's own targets reach the journal, whatever
    /// `RUST_LOG` asks for: iroh and iroh-relay write peer addresses into WARN
    /// messages themselves, and the QUIC/network stack under them is not a
    /// list anyone keeps complete. Three `RUST_LOG` shapes: `debug` alone; a
    /// target MORE specific than any default (EnvFilter consults longer
    /// targets first); and a span-scoped directive, which bypasses static
    /// target directives entirely.
    #[test]
    fn only_agoras_targets_reach_the_journal_below_error_whatever_rust_log_says() {
        for rust_log in ["debug", "iroh_relay::server=trace", "[conn]=trace"] {
            let out = written(Some(rust_log), || {
                let span = tracing::info_span!("conn", peer = %"203.0.113.7:4433");
                let _entered = span.enter();
                tracing::warn!(target: "iroh_relay::server::client", "peer 203.0.113.7:4433 errored");
                tracing::warn!(target: "iroh::socket", "peer 203.0.113.7:4433 errored");
                tracing::warn!(target: "noq_udp", "peer 203.0.113.7:4433 errored");
                tracing::warn!(target: "netwatch", "peer 203.0.113.7:4433 errored");
                tracing::warn!(target: "proxenos_mesh::endpoint", "addr 203.0.113.7:4433");
                tracing::error!(target: "iroh_relay::server", "an iroh error line");
            });
            assert!(
                !out.contains("203.0.113.7"),
                "{rust_log}: a foreign warn passed: {out}"
            );
            assert!(
                out.contains("an iroh error line"),
                "{rust_log}: errors must pass: {out}"
            );
        }
        let out = written(Some("debug"), || {
            tracing::debug!(target: "proxenos_agora::events", "an agora debug line");
            tracing::info!(target: "agora", "a coordinator info line");
        });
        assert!(
            out.contains("an agora debug line"),
            "RUST_LOG must still apply: {out}"
        );
        assert!(
            out.contains("a coordinator info line"),
            "`agora` is agora's: {out}"
        );
    }

    /// Owed t9/104: each line a stranger can cause is dropped, whatever
    /// `RUST_LOG` asks for, and the lines beside it that tell an operator
    /// something stay. The events have the libraries' shapes; that the first
    /// is the real one is `relay_pages`'s to show.
    #[test]
    fn stranger_driven_error_lines_stay_out_of_the_journal() {
        for rust_log in [None, Some("trace")] {
            let out = written(rust_log, || {
                tracing::error!(
                    target: "iroh_relay::server::http_server",
                    error = "bad handshake",
                    "dropped: a failed connection"
                );
                tracing::error!(
                    target: "iroh::socket",
                    mapped_addr = "[2001:db8::1]:12345",
                    "dropped: an invalid mapped address"
                );
                tracing::error!(
                    target: "iroh::endpoint::connection",
                    mapped_addr = "[2001:db8::1]:12345",
                    "dropped: an incoming connection's invalid mapped address"
                );
                tracing::error!(target: "iroh::socket::remote_map", "dropped: an unknown address");
                tracing::error!(target: "iroh::socket::transports", "dropped: an unsent reply");

                tracing::error!(target: "iroh_relay::server::http_server", "kept: accept failed");
                tracing::error!(target: "iroh::socket", "kept: another socket error");
                tracing::error!(target: "iroh::endpoint::connection", "kept: another connection error");
                tracing::error!(target: "iroh::socket::transports::relay", "kept: channel closed");
                tracing::error!(target: "iroh_relay::server", "kept: a renewal error");
                tracing::error!(target: "log", { log.target = "rustls::conn" }, "kept: rustls");
                tracing::error!(target: "proxenos_agora", error = "x", "kept: agora's own");
            });
            assert!(!out.contains("dropped:"), "{rust_log:?}: {out}");
            assert_eq!(out.matches("kept:").count(), 7, "{rust_log:?}: {out}");
        }
    }

    /// Only [`JOURNAL_FIELDS`] print, on agora's own lines or the shared
    /// coordinator's, at any level: an unlisted field's VALUE is absent, not
    /// just its name. That covers today's identifiers and a field nobody has
    /// thought of yet.
    #[test]
    fn only_listed_fields_reach_the_journal() {
        let out = written(Some("debug"), || {
            tracing::info!(target: "agora", peer = %"aa11bb22cc33", epoch = 7u64, "notify_pushed");
            tracing::debug!(
                target: "proxenos_agora::events",
                endpoint_id = "dd44ee55ff66",
                slot = "0011223344",
                connection_id = "c9c9c9",
                event = "allow",
                "relay access event"
            );
            tracing::warn!(target: "agora", device_uuid = "77ee88ff99aa", "a future line");
            tracing::info!(
                target: "proxenos_agora",
                coordinator_id = "5e1f5e1f5e1f",
                "agora coordinator up"
            );
        });
        for value in [
            "aa11bb22cc33",
            "dd44ee55ff66",
            "0011223344",
            "c9c9c9",
            "77ee88ff99aa",
        ] {
            assert!(!out.contains(value), "{value} printed: {out}");
        }
        assert!(
            out.contains("notify_pushed epoch=7\n"),
            "no trailing space: {out:?}"
        );
        assert!(out.contains("relay access event event=\"allow\""), "{out}");
        assert!(
            out.contains("coordinator_id=\"5e1f5e1f5e1f\""),
            "agora's own id prints: {out}"
        );
    }

    /// The SIGUSR1 re-read's line prints both shares in the journal: the
    /// line is the only confirmation an operator gets that a reload took.
    #[cfg(feature = "mesh")]
    #[test]
    fn the_cap_re_read_line_prints_both_shares() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("agora.toml");
        std::fs::write(
            &path,
            "root_pub = \"/r\"\nboot_snapshot = \"/s\"\n[transport]\n\
             coordinator_per_source_live_conns = 3\ndoor_per_source_live_conns = 5\n",
        )
        .expect("write");
        let caps = crate::config::BoxCaps {
            coordinator: proxenos_ipc::SourceCap::new(1),
            door: proxenos_ipc::SourceCap::new(1),
        };
        let out = written(None, || {
            crate::run_loop::reread_source_caps(Some(&path), &caps)
        });
        assert!(out.contains("SIGUSR1: per-source caps re-read"), "{out}");
        assert!(out.contains("coordinator_per_source_live_conns=3"), "{out}");
        assert!(out.contains("door_per_source_live_conns=5"), "{out}");
    }

    /// The "agora relay up" line carries a `qad` field and it reaches the
    /// journal: `crate::relay::log_relay_up`, which both relay modes' sites in
    /// lib.rs call, sets it, and it is in `JOURNAL_FIELDS` (agora's own bound
    /// QAD address, identity-free). With QAD bound, the line also says QAD
    /// answers any prober, so "access control ON" does not read as covering it;
    /// without QAD, it does not.
    #[test]
    fn the_relay_up_line_prints_the_qad_listener() {
        let tail = "; access control ON from first accept";
        let qad: Option<std::net::SocketAddr> = Some("0.0.0.0:7842".parse().expect("addr"));
        let out = written(None, || crate::relay::log_relay_up(None, None, qad, tail));
        assert!(
            out.contains(
                "agora relay up; access control ON from first accept; \
                 QUIC address discovery answers any prober"
            ),
            "{out}"
        );
        assert!(out.contains("qad=Some(0.0.0.0:7842)"), "{out}");

        let out = written(None, || crate::relay::log_relay_up(None, None, None, tail));
        assert!(
            out.contains("agora relay up; access control ON from first accept"),
            "{out}"
        );
        assert!(!out.contains("QUIC address discovery"), "{out}");
    }

    /// The certificate check's lines (owed release-readiness/t8/16): each
    /// verdict at its level under `proxenos_agora::cert`, the dates printed
    /// bare as RFC 3339, the "served certificate" line only when the dates
    /// change, and a failed read as one `warn` with a bare `reason`.
    #[test]
    fn the_certificate_check_lines() {
        use crate::cert::{ReadError, Validity, report};
        // 2026-01-01T00:00:00Z, a 90-day certificate: renew_at is day 60.
        let t0 = 1_767_225_600u64;
        let day = 86_400u64;
        let v = Validity::new(t0, t0 + 90 * day).expect("valid");
        let dates = "not_before=2026-01-01T00:00:00Z not_after=2026-04-01T00:00:00Z \
                     renew_at=2026-03-02T00:00:00Z";

        let out = written(None, || {
            assert_eq!(report(Ok(v), None, t0 + day), Some(v));
        });
        assert_eq!(
            out.lines().count(),
            1,
            "a healthy first check writes one line: {out}"
        );
        assert!(
            out.contains(&format!(
                " INFO proxenos_agora::cert: served certificate {dates}\n"
            )),
            "{out:?}"
        );
        let out = written(None, || {
            report(Ok(v), Some(v), t0 + day);
        });
        assert_eq!(out, "", "unchanged dates, healthy: nothing");

        let overdue = "not_after=2026-04-01T00:00:00Z renew_at=2026-03-02T00:00:00Z";
        let cases = [
            (t0 - 1, " WARN", "served certificate is not yet valid"),
            (t0 + 61 * day, " WARN", "certificate renewal overdue"),
            (t0 + 83 * day, "ERROR", "certificate renewal overdue"),
            (t0 + 90 * day, "ERROR", "served certificate has lapsed"),
        ];
        for (now, level, message) in cases {
            let out = written(None, || {
                report(Ok(v), Some(v), now);
            });
            assert!(
                out.contains(&format!("{level} proxenos_agora::cert: {message} ")),
                "{message} at {now}: {out:?}"
            );
            if message.contains("overdue") {
                assert!(out.contains(overdue), "{out:?}");
            }
            assert_eq!(out.lines().count(), 1, "{out}");
        }

        let out = written(None, || {
            let kept = report(
                Err(ReadError::Connect("Connection refused".to_string())),
                Some(v),
                t0,
            );
            assert_eq!(kept, Some(v), "a failed read keeps the last dates");
        });
        assert!(
            out.contains(
                " WARN proxenos_agora::cert: certificate check failed reason=connect \
                 error=Connection refused\n"
            ),
            "{out:?}"
        );
    }

    /// The install gate's lines are parsing-stable: `source` prints bare
    /// (`source=boot`), never Debug-quoted, whichever intake installed.
    #[test]
    fn the_install_line_prints_its_source_bare() {
        use prost::Message;
        use proxenos_mesh_cert::{AuthorizedSet, CertPayload, MeshRoot, VerifierPolicy};

        let root = MeshRoot::generate();
        let cert = root
            .mint(CertPayload {
                endpoint_id: [1u8; 32].to_vec(),
                device_uuid: "00000000-0000-4000-8000-0000000000e1".to_string(),
                user_id: "u".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: crate::boot::now_unix() + 30 * 86_400,
                format_version: 0,
                capability_pubkey: vec![],
                transport_key_kind: 0,
                not_before_unix: 0,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            })
            .unwrap();
        let snap = root.sign_snapshot(1, &[cert], &[]).unwrap().encode_to_vec();
        let state = crate::store::AgoraState::new(
            root.root_public_sec1(),
            VerifierPolicy::AllowDevSoftware,
            Arc::new(std::sync::RwLock::new(AuthorizedSet::default())),
        );
        let out = written(None, || {
            state.install(&snap, crate::store::IngestSource::Boot);
        });
        assert!(
            out.contains("snapshot_installed source=boot epoch=1 members=1\n"),
            "{out:?}"
        );
    }

    /// A `log`-crate record (rustls, in the TLS path) that reaches the
    /// journal (at `error`: it is not agora's) is printed under its own
    /// target, not the bridge's shared `log` callsite; below `error` it does
    /// not reach the journal at all. The events below have the bridge's
    /// shape: target `log`, the real one in `log.target`.
    #[test]
    fn a_bridged_log_record_keeps_its_target() {
        let out = written(None, || {
            tracing::error!(target: "log", { log.target = "rustls::conn" }, "a bridged error");
            tracing::warn!(target: "log", { log.target = "rustls::conn" }, "a bridged warning");
        });
        assert!(
            out.contains(" ERROR rustls::conn: a bridged error"),
            "{out}"
        );
        assert!(!out.contains("a bridged warning"), "{out}");
    }

    /// No or unparseable `RUST_LOG` means `info`.
    #[test]
    fn the_default_filter_is_info() {
        for rust_log in [None, Some("not a [valid filter")] {
            let out = written(rust_log, || {
                tracing::info!(target: "proxenos_agora", "an info line");
                tracing::debug!(target: "proxenos_agora", "a debug line");
            });
            assert!(out.contains("an info line"), "{rust_log:?}: {out}");
            assert!(!out.contains("a debug line"), "{rust_log:?}: {out}");
        }
    }
}
