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
//! - **`iroh_relay` at `error`, always.** iroh writes the peer address into
//!   some WARN messages themselves (its actor-error path), not only into span
//!   fields, so formatting alone cannot hold. The directive is added after
//!   `RUST_LOG` is parsed, so an operator's `RUST_LOG=debug` still leaves
//!   iroh-relay at `error`; widening it is a rebuild, deliberately.
//! - **Access lines at `debug`** ([`crate::events`]): an endpoint id is a
//!   device identifier, slot or no slot.

use std::fmt;

use tracing::{Event, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::registry::LookupSpan;

/// The filter when `RUST_LOG` is unset or does not parse.
const DEFAULT_FILTER: &str = "info";

/// Appended after `RUST_LOG`, so it wins for its target (see the module docs).
const IROH_RELAY_DIRECTIVE: &str = "iroh_relay=error";

/// The subscriber `main` installs. `rust_log` is `RUST_LOG`'s value, passed in
/// so a test can build the production subscriber without touching the
/// process environment.
pub fn subscriber<W>(rust_log: Option<&str>, writer: W) -> impl Subscriber + Send + Sync
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    let filter = rust_log
        .and_then(|value| EnvFilter::try_new(value).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT_FILTER))
        .add_directive(
            IROH_RELAY_DIRECTIVE
                .parse()
                .expect("a static directive parses"),
        );
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .event_format(SpanlessFormat)
        .with_writer(writer)
        .finish()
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
        write!(writer, " {:>5} {}: ", meta.level(), meta.target())?;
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
    /// peer addresses into WARN messages themselves.
    #[test]
    fn iroh_relay_is_error_only_even_under_a_debug_rust_log() {
        let out = written(Some("debug"), || {
            tracing::warn!(target: "iroh_relay::server::client", "peer 203.0.113.7:4433 errored");
            tracing::error!(target: "iroh_relay::server", "an iroh error line");
            tracing::debug!(target: "proxenos_agora::events", "an agora debug line");
        });
        assert!(!out.contains("203.0.113.7"), "an iroh warn passed: {out}");
        assert!(
            out.contains("an iroh error line"),
            "errors must still pass: {out}"
        );
        assert!(
            out.contains("an agora debug line"),
            "RUST_LOG must still apply: {out}"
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
