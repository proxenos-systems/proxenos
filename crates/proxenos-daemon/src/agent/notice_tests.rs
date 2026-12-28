// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/6.2 (P6-8): the refusal notice's line — the table and its property
//! twin. In-module rather than `tests/*_proptest.rs` because proxd is a
//! BINARY crate (the P4-30 precedent in `forward_tests.rs`).

use super::notice::{self, notice_line};
use super::{CoverageCheck, request_row};
use proptest::prelude::*;
use proxenos_audit::{AGENT_REQUEST_REASONS, agent_refusal_gloss};
use proxenos_grants::DenyReason;
use proxenos_kernel::EnforcePosture;
use proxenos_proto::audit::AgentRequestPayload;
use proxenos_sandbox::agent::{AGENT_NOTICE_LINE_MAX_BYTES, AGENT_NOTICE_VERSION, RefusalLine};
use proxenos_ssh_agent_broker::connection::{Connection, Step};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::encode_frame;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, SshsigSpec, TestKey, UserauthSpec, encode_sign_request,
};
use proxenos_ssh_agent_broker::identities::Coverage;
use proxenos_ssh_agent_broker::message::kind;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

fn at(rfc3339: &str) -> OffsetDateTime {
    OffsetDateTime::parse(rfc3339, &Rfc3339).unwrap()
}

/// A row's notice, filed at `at`.
fn notice_for_row(
    at: OffsetDateTime,
    row: &AgentRequestPayload,
    timeout_secs: Option<u32>,
    covered: impl Fn(&Fingerprint) -> bool,
) -> Option<RefusalLine> {
    notice::notice_for_row(row, timeout_secs, covered)?.line(at)
}

fn fp() -> Fingerprint {
    Fingerprint::of_blob(&TestKey::from_seed(KeyAlgorithm::Ed25519, [9; 32]).public_blob())
}

/// The exact bytes, for every shape the grammar has: a key or `-`, a
/// timeout or `-`, the PRD's drafted gloss verbatim; `at` is the HOST clock
/// in UTC, floored to the whole second whatever the input's offset.
#[test]
fn the_notice_line_is_the_prds_grammar_byte_for_byte() {
    let key = fp();
    let cases = [
        (
            at("2026-09-29T17:04:31.999Z"),
            "prompt_unavailable",
            Some(&key),
            Some(30),
            format!(
                "proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=prompt_unavailable \
                 key={key} timeout_secs=30 meaning=\"this sandbox may not ask for approval; \
                 the request is outside what was pre-approved\"\n"
            ),
        ),
        (
            at("2026-09-29T19:04:31+02:00"),
            "forbidden_type",
            None,
            None,
            format!(
                "proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=forbidden_type key=- \
                 timeout_secs=- meaning=\"{}\"\n",
                agent_refusal_gloss("forbidden_type").unwrap()
            ),
        ),
    ];
    for (at, reason, key, timeout, want) in cases {
        assert_eq!(
            notice_line(at, reason, key, timeout).as_deref(),
            Some(want.as_str()),
            "{reason}"
        );
    }
    assert_eq!(AGENT_NOTICE_VERSION, "proxenos-agent-refusal/1");
}

/// The bound that sizes the VM guest's run folder is the grammar's own: the
/// longest line this module can build is exactly as long as the sandbox crate
/// says, less what the longest gloss leaves of the gloss limit.
#[test]
fn no_line_is_longer_than_the_bound_the_run_folder_is_sized_by() {
    let key = fp();
    let gloss = |reason: &str| agent_refusal_gloss(reason).unwrap().len();
    let longest_reason = AGENT_REQUEST_REASONS.iter().map(|r| r.len()).max().unwrap();
    for reason in AGENT_REQUEST_REASONS {
        let line = notice_line(
            at("2026-09-29T17:04:31Z"),
            reason,
            Some(&key),
            Some(u32::MAX),
        )
        .unwrap();
        assert_eq!(
            line.len(),
            AGENT_NOTICE_LINE_MAX_BYTES
                - (longest_reason - reason.len())
                - (proxenos_audit::AGENT_REFUSAL_GLOSS_MAX_BYTES - gloss(reason)),
            "{reason}"
        );
    }
}

/// No gloss, no line — never a blank `meaning`. Unreachable for a reason the
/// door emits (the registry is a compile-time bijection with the glosses).
#[test]
fn a_reason_off_the_registry_writes_no_line() {
    for reason in ["", "not_a_reason", "KEY_NOT_COVERED"] {
        assert_eq!(
            notice_line(at("2026-09-29T00:00:00Z"), reason, None, None),
            None,
            "{reason:?}"
        );
    }
}

/// The trigger is the ROW: only `outcome == "refused"` writes — a served
/// request, including an `audit`-posture advisory collapse (served, with
/// `advisory_denial` set), writes nothing. The key comes from the row and is
/// re-parsed against the fingerprint grammar, so a row whose field somehow
/// held anything else yields `key=-`, never its bytes.
#[test]
fn only_a_refused_row_writes_and_its_key_must_parse() {
    let at = at("2026-09-29T17:04:31Z");
    let key = fp();
    let row = |outcome: &str, reason: &str, key_fingerprint: &str| AgentRequestPayload {
        outcome: outcome.into(),
        reason: reason.into(),
        key_fingerprint: key_fingerprint.into(),
        advisory_denial: if outcome == "served" {
            "no_matching_grant".into()
        } else {
            String::new()
        },
        ..Default::default()
    };
    let uncovered = |_: &Fingerprint| false;
    let shared = |reason: &str, timeout| {
        let line = notice_line(at, reason, Some(&key), timeout).unwrap();
        Some(RefusalLine::shared(reason, line))
    };
    assert_eq!(
        notice_for_row(at, &row("served", "", key.as_str()), None, uncovered),
        None
    );
    // The predicate is the OUTCOME, never the reason field: a served row
    // writes nothing even if a reason string rode along (no door writes one
    // today — `request_row` blanks it — which is why this row is built by
    // hand; it pins the trigger itself).
    assert_eq!(
        notice_for_row(
            at,
            &row("served", "no_matching_grant", key.as_str()),
            None,
            uncovered
        ),
        None
    );
    assert_eq!(
        notice_for_row(
            at,
            &row("refused", "no_matching_grant", key.as_str()),
            None,
            uncovered
        ),
        shared("no_matching_grant", None)
    );
    // gortyn/6.4c: an ASK's refusal carries the timeout its grant row
    // records; the line takes it as given, and a refusal that was no ask
    // (`None`) keeps `-`.
    assert_eq!(
        notice_for_row(
            at,
            &row("refused", "approval_timeout", key.as_str()),
            Some(30),
            uncovered
        ),
        shared("approval_timeout", Some(30))
    );
    // `future/0214`: a key a grant covers gets lines of its own; the line's
    // bytes are the same.
    assert_eq!(
        notice_for_row(
            at,
            &row("refused", "approval_declined", key.as_str()),
            Some(90),
            |asked| *asked == key
        ),
        Some(RefusalLine::for_covered_key(
            key.as_str(),
            "approval_declined",
            notice_line(at, "approval_declined", Some(&key), Some(90)).unwrap()
        ))
    );
    for hostile in ["SHA256:bad", "git; rm -rf /", "SHA256:\"quoted\"", "x\ny"] {
        // Even with a grant that would cover anything: no key, no own line.
        assert_eq!(
            notice_for_row(
                at,
                &row("refused", "key_not_covered", hostile),
                None,
                |_| true
            ),
            Some(RefusalLine::shared(
                "key_not_covered",
                notice_line(at, "key_not_covered", None, None).unwrap()
            )),
            "{hostile:?}"
        );
    }
}

/// The deny reasons a local verdict can hand the driver, for the property.
const DENIALS: [DenyReason; 12] = [
    DenyReason::NoGrantSet,
    DenyReason::GrantSetStale,
    DenyReason::NoMatchingGrant,
    DenyReason::GrantExpired,
    DenyReason::PeerNotMember,
    DenyReason::SubjectSeatNotMember,
    DenyReason::ClassWindowExceeded,
    DenyReason::BudgetExhausted,
    DenyReason::LedgerUnavailable,
    DenyReason::PromptUnavailable,
    DenyReason::GrantSetScopeMismatch,
    DenyReason::NoCapabilityKey,
];

/// The line's grammar, checked WITHOUT the builder: `Some((reason, key))`
/// iff `line` is exactly `proxenos-agent-refusal/1 at=<YYYY-MM-DDTHH:MM:SSZ>
/// reason=<r> key=<k> timeout_secs=- meaning="<gloss of r>"\n` with `r`
/// registered — so a line that parses carries nothing but those fields.
fn parse_notice(line: &str) -> Option<(String, String)> {
    let body = line.strip_suffix('\n')?;
    let (head, meaning) = body.split_once(" meaning=\"")?;
    let meaning = meaning.strip_suffix('"')?;
    let mut fields = head.split(' ');
    (fields.next()? == AGENT_NOTICE_VERSION).then_some(())?;
    let at = fields.next()?.strip_prefix("at=")?;
    let shape = "0000-00-00T00:00:00Z";
    (at.len() == shape.len()
        && at.bytes().zip(shape.bytes()).all(|(c, s)| {
            if s == b'0' {
                c.is_ascii_digit()
            } else {
                c == s
            }
        }))
    .then_some(())?;
    let reason = fields.next()?.strip_prefix("reason=")?;
    AGENT_REQUEST_REASONS.contains(&reason).then_some(())?;
    let key = fields.next()?.strip_prefix("key=")?;
    (key == "-" || Fingerprint::parse(key).is_ok()).then_some(())?;
    (fields.next()? == "timeout_secs=-").then_some(())?;
    fields.next().is_none().then_some(())?;
    (Some(meaning) == agent_refusal_gloss(reason)).then_some(())?;
    Some((reason.to_owned(), key.to_owned()))
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        ..ProptestConfig::default()
    })]

    /// P6-8's content rule, end to end through the door's own mapping: a
    /// sign request with a guest-chosen user name or SSHSIG namespace (any
    /// Unicode, quotes and newlines included), arbitrary data and key bytes,
    /// driven through the pure core at any coverage and posture and resolved
    /// with any local denial, becomes a `request_row`; the notice built from
    /// that row either does not exist (the request was served) or parses as
    /// the strict grammar above, names a registered reason with its own
    /// gloss, and carries as its key exactly `-` or the fingerprint of the
    /// key blob the request named. So no request byte reaches the file but
    /// that fingerprint.
    #[test]
    fn no_request_byte_but_the_named_keys_fingerprint_reaches_the_notice(
        user in "\\PC{1,40}|[\"\n; =]{1,12}",
        namespace in "\\PC{1,40}|[\"\n; =]{1,12}",
        shape in 0u8..3,
        key_body in proptest::collection::vec(any::<u8>(), 1..48),
        data in proptest::collection::vec(any::<u8>(), 0..64),
        covered in any::<bool>(),
        advisory in any::<bool>(),
        denial in 0usize..DENIALS.len(),
        key_covered in any::<bool>(),
    ) {
        let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [7; 32]).public_blob();
        let (blob, payload) = match shape {
            0 => {
                let tbs = UserauthSpec { session_id: data.clone(), user: user.clone(), hostbound: false }
                    .encode(&key, "ssh-ed25519", &[]);
                (key.clone(), encode_sign_request(&key, &tbs.bytes, 0).bytes)
            }
            1 => {
                let tbs = SshsigSpec { namespace: namespace.clone(), sha512: false, digest: data.clone() }.encode();
                (key.clone(), encode_sign_request(&key, &tbs.bytes, 0).bytes)
            }
            // Garbage "data" under an arbitrary key blob: the malformed path.
            _ => (key_body.clone(), encode_sign_request(&key_body, &data, 0).bytes),
        };
        let named = Fingerprint::of_blob(&blob);
        let frame = encode_frame(kind::SIGN_REQUEST, &payload).unwrap();
        let keys = if covered { vec![named.clone()] } else { vec![] };
        let coverage = Coverage { keys: &keys, advisory, approval: None };
        let mut conn = Connection::new();
        conn.push(&frame).unwrap();
        let record = match conn.next(&coverage).unwrap().expect("one frame, one step") {
            Step::Reply { record, .. } => record,
            Step::Sign(pending) => pending.deny(DENIALS[denial]).1,
            Step::Identities(_) => unreachable!("a sign request"),
        };
        let posture = if advisory { EnforcePosture::Audit } else { EnforcePosture::On };
        let row = request_row(
            "sandbox", "connection", record, posture, CoverageCheck::at(posture), None, None, 0,
        );
        let refused = row.outcome == "refused";
        let line = notice_for_row(at("2026-09-29T17:04:31Z"), &row, None, |_| key_covered);
        prop_assert_eq!(line.is_some(), refused);
        if let Some(line) = line {
            let line = line.as_str();
            let parsed = parse_notice(line);
            prop_assert!(parsed.is_some(), "off-grammar notice: {:?}", line);
            let (reason, key_field) = parsed.unwrap();
            prop_assert_eq!(&reason, &row.reason);
            prop_assert!(
                key_field == "-" || key_field == named.as_str(),
                "the key field names something the request did not: {}", key_field
            );
            for guest in [&user, &namespace] {
                if guest.chars().count() >= 12 {
                    prop_assert!(!line.contains(guest.as_str()), "a guest string leaked: {:?}", line);
                }
            }
        }
    }
}
