// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/6.2 (P6-8): the refusal notice's one line.
//!
//! The ssh-agent protocol's `SSH_AGENT_FAILURE` carries no text, so the
//! local door tells a sandboxed agent WHY it was refused through a file,
//! `/run/proxenos/agent-refusal`, that holds its refusals, the newest first:
//! one line per (key, reason) (decision 6, widened by `future/0214`). This
//! module owns the line's grammar; which lines the file keeps, and where it
//! goes, is the sandbox's [`proxenos_sandbox::agent::RefusalNotice`], built by
//! its backend (the container tier's control directory, or a VM tier's
//! tag-18 slot).
//!
//! The content rule, for an LLM reader: every field is a registered string
//! or a fixed gloss — no free text, no secret, and no guest byte except the
//! fixed-grammar fingerprint of the key the request named (review F19).
//! The line is derived from the request's AUDIT ROW, the same fields the
//! chain records, so the notice never says anything the row does not.

use proxenos_proto::audit::AgentRequestPayload;
use proxenos_sandbox::agent::{AGENT_NOTICE_VERSION, RefusalLine};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// The notice's line for one refusal, trailing newline included:
///
/// `proxenos-agent-refusal/1 at=<RFC 3339 Z, whole seconds> reason=<registered>
/// key=<SHA256:… or -> timeout_secs=<n or -> meaning="<gloss>"`
///
/// `at` is the HOST clock when the line is filed, floored to the second, so a byte-identical line
/// (coalesced, P6-8) is never more than a second stale, and a reader polls
/// for an `at=` no earlier than its own host-clock time taken before the
/// request (R2-Q06). `None` for a reason with no gloss — unreachable for a
/// reason the door emits (`proxenos_audit::AGENT_REFUSAL_GLOSSES` is a
/// compile-time bijection with the registered set), and never a blank.
pub(crate) fn notice_line(
    at: OffsetDateTime,
    reason: &str,
    key: Option<&Fingerprint>,
    timeout_secs: Option<u32>,
) -> Option<String> {
    let gloss = proxenos_audit::agent_refusal_gloss(reason)?;
    let at = at
        .to_offset(time::UtcOffset::UTC)
        .replace_nanosecond(0)
        .ok()?
        .format(&Rfc3339)
        .ok()?;
    let key = key.map_or("-", Fingerprint::as_str);
    let timeout = timeout_secs.map_or_else(|| "-".to_owned(), |secs| secs.to_string());
    Some(format!(
        "{AGENT_NOTICE_VERSION} at={at} reason={reason} key={key} timeout_secs={timeout} \
         meaning=\"{gloss}\"\n"
    ))
}

/// What a refusal's line says, settled before its time is known: the notice
/// reads the clock only when it files the line
/// ([`proxenos_sandbox::agent::RefusalNotice::publish_with`]).
#[derive(Debug)]
pub(crate) struct PendingNotice {
    reason: String,
    key: Option<Fingerprint>,
    /// A grant covers `key` for this sandbox, so it gets lines of its own.
    covered: bool,
    timeout_secs: Option<u32>,
}

impl PendingNotice {
    /// The line, filed at `at`. It runs under the notice's lock: no wait, no
    /// log. `None` only for a time that RFC 3339 cannot write.
    pub(crate) fn line(self, at: OffsetDateTime) -> Option<RefusalLine> {
        let line = notice_line(at, &self.reason, self.key.as_ref(), self.timeout_secs)?;
        Some(match self.key.filter(|_| self.covered) {
            Some(key) => RefusalLine::for_covered_key(key.as_str(), &self.reason, line),
            None => RefusalLine::shared(&self.reason, line),
        })
    }
}

/// The notice for a request row the door is about to answer: `Some` iff the
/// row records a refusal (`outcome == "refused"`, the predicate the chain
/// itself uses — so an `audit`-posture advisory collapse, which is served,
/// writes nothing). The reason is the ROW's: the notice consumes it and
/// never authors one. The key is re-parsed from the row against the
/// fingerprint grammar, so nothing but a well-formed `SHA256:` fingerprint
/// can ever reach the file (`-` otherwise). `timeout_secs` is the effective
/// timeout an ASK ran under — the value the request's grant row records
/// (gortyn/6.4c) — and `None` (`-`) for every refusal that was not an ask.
/// `covered` says whether a grant covers a key for this sandbox: only such a
/// key gets lines of its own (`future/0214`).
pub(crate) fn notice_for_row(
    row: &AgentRequestPayload,
    timeout_secs: Option<u32>,
    covered: impl Fn(&Fingerprint) -> bool,
) -> Option<PendingNotice> {
    if row.outcome != "refused" {
        return None;
    }
    if proxenos_audit::agent_refusal_gloss(&row.reason).is_none() {
        // Unreachable past the compile-time bijection; if it ever fires, the
        // reason is off the registry, which is its own defect — say so loudly
        // rather than write a notice with no meaning.
        tracing::error!(
            target: "agent",
            reason = %row.reason.escape_debug(),
            "agent refusal reason has no registered gloss; no notice written"
        );
        return None;
    }
    let key = Fingerprint::parse(&row.key_fingerprint).ok();
    Some(PendingNotice {
        reason: row.reason.clone(),
        covered: key.as_ref().is_some_and(covered),
        key,
        timeout_secs,
    })
}
