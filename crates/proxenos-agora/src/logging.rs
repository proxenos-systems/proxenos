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
//! - **No span context at all.** [`SpanlessFormat`] writes the time, level,
//!   target and the event's OWN fields. A span field cannot reach the journal
//!   through any line, whatever the filter says.
//! - **The iroh crates at `error`, always.** iroh writes peer addresses into
//!   some WARN messages themselves, not only into span fields: iroh-relay's
//!   actor-error path, and iroh's own path pinging on the coordinator's
//!   endpoint (a seat's direct address). Formatting alone cannot hold. The cap is a filter on the
//!   journal layer itself, outside `RUST_LOG`'s reach: no directive (a more
//!   specific target such as `iroh_relay::server=trace`, or a span-scoped one
//!   such as `[conn]=warn`) can widen it. Widening it is a rebuild,
//!   deliberately.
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

/// The target prefix held at `error`: `iroh` and `iroh_relay` alike (see
/// the module docs).
const HELD_TARGET: &str = "iroh";

/// Whether the journal layer may write `meta`: anything `RUST_LOG` enabled,
/// except an iroh-family event or span above `error`.
fn journal_admits(meta: &Metadata<'_>) -> bool {
    !(meta.target().starts_with(HELD_TARGET) && *meta.level() > Level::ERROR)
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
/// target is `log`; its real target rides the `log.target` field (the field
/// formatter skips `log.*` fields). This is what the default formatter's
/// `normalized_metadata` reads, without a direct `tracing-log` dependency.
struct LogTarget(Option<String>);

impl Visit for LogTarget {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "log.target" {
            self.0 = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn fmt::Debug) {}
}

/// `<time> <LEVEL> <target>: <event fields>` — the default text layout minus
/// the span context. [`subscriber`] also turns ANSI colour off: the journal is
/// the reader, and escape codes in field names defeat a plain `grep`.
pub struct SpanlessFormat;

impl<S, N> FormatEvent<S, N> for SpanlessFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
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
        ctx.format_fields(writer.by_ref(), event)?;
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
            tracing::info!(own = "kept", "inside the connection span");
        });
        assert!(
            out.contains("inside the connection span") && out.contains("own=\"kept\""),
            "{out}"
        );
        assert!(!out.contains("203.0.113.7"), "a span field leaked: {out}");
        assert!(
            !out.contains("conn{") && !out.contains("conn:"),
            "the span was named: {out}"
        );
    }

    /// `iroh_relay` stays at `error` whatever `RUST_LOG` asks for: iroh writes
    /// peer addresses into WARN messages themselves. Three shapes: `debug`
    /// alone; a target MORE specific than the hold's (EnvFilter consults
    /// longer targets first); and a span-scoped directive, which bypasses
    /// static target directives entirely.
    #[test]
    fn iroh_relay_is_error_only_whatever_rust_log_says() {
        for rust_log in ["debug", "iroh_relay::server=trace", "[conn]=trace"] {
            let out = written(Some(rust_log), || {
                let span = tracing::info_span!("conn", peer = %"203.0.113.7:4433");
                let _entered = span.enter();
                tracing::warn!(
                    target: "iroh_relay::server::client",
                    "peer 203.0.113.7:4433 errored"
                );
                tracing::warn!(
                    target: "iroh::socket::remote_map::remote_state",
                    "failed to ping path addr=203.0.113.7:4433"
                );
                tracing::error!(target: "iroh_relay::server", "an iroh error line");
            });
            assert!(
                !out.contains("203.0.113.7"),
                "{rust_log}: an iroh warn passed: {out}"
            );
            assert!(
                out.contains("an iroh error line"),
                "{rust_log}: errors must pass: {out}"
            );
        }
        let out = written(Some("debug"), || {
            tracing::debug!(target: "proxenos_agora::events", "an agora debug line");
        });
        assert!(
            out.contains("an agora debug line"),
            "RUST_LOG must still apply: {out}"
        );
    }

    /// A `log`-crate record (rustls, in the TLS path) is journaled under its
    /// own target, not the bridge's shared `log` callsite. The event below has
    /// the bridge's shape: target `log`, the real one in `log.target`.
    #[test]
    fn a_bridged_log_record_keeps_its_target() {
        let out = written(None, || {
            tracing::warn!(target: "log", { log.target = "rustls::conn" }, "a bridged warning");
        });
        assert!(
            out.contains(" WARN rustls::conn: a bridged warning"),
            "{out}"
        );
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
