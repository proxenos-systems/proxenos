// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/6.2 S-b (P6-10; the operator's D4 ruling of 2026-10-05): the agent
//! refusal notice read INSIDE a real sandbox after a REAL refusal at the
//! local agent door, and its delivery lag MEASURED. That lag is what
//! gortyn/6.5's flagship polls for.
//!
//! The rig is G1's ([`G1Rig`]) armed at `on`: a real `proxd` whose local
//! door fronts a real `ssh-agent`, and ONE signing grant that covers the
//! rig's key for `sshsig` namespace `git` only. Each sample asks, from
//! inside the sandbox, for an SSHSIG in a namespace no grant covers
//! (`ssh-keygen -Y sign -n proxenos-notice`). The door refuses it, publishes
//! the notice, and answers. The guest then polls
//! `/run/proxenos/agent-refusal` until its content changes.
//!
//! What a sample asserts is the flagship's read rule (the PRD's 6.5 arms;
//! R2-Q06). Before the request the rig takes T0, the HOST clock floored to
//! the second. The line the guest reads must be the P6-8 grammar naming THIS
//! refusal: the refused row's reason and the rig key's fingerprint, with
//! `at >= T0`. Its `meaning` must be the registered gloss, read through
//! [`proxenos_audit::agent_refusal_gloss`]. No gloss text is pinned here,
//! because the glosses are UI copy that the operator re-voices. Two samples
//! in the same second would publish byte-identical lines, which P6-8
//! coalesces, so each sample waits for the host's next whole second after
//! the previous line's `at=`.
//!
//! What a sample measures is the lag from the refused client's return
//! (`ssh-keygen` exits) to the first guest read that shows the new line. It
//! is timed on the GUEST's clock (`$EPOCHREALTIME`) by a poll loop that
//! forks nothing (the `read` builtin), so neither a host-to-guest clock
//! offset nor an exec round trip is inside the number. The notice and the
//! answer are unordered (Q07): a line already in place when the client
//! returns is reported as "already present". The poll limit is derived from
//! these samples in the M6.2 close text. This rig records the lag and
//! asserts no bound on it beyond the delivery cap.

#![cfg(unix)]

use super::g1::{G1Rig, Posture, Tier, pub_line_blob, rows_of};
use super::rig::emit_evidence;
use crate::common::{LiveDaemon, destroy_live_vms, sandbox_destroy};
use anyhow::{Context as _, Result, anyhow, ensure};
use prost::Message as _;
use proxenos_audit::{AuditLog as _, AuditQuery};
use proxenos_proto::audit as audit_proto;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use std::time::{Duration, Instant};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Samples per tier (D4 asks for at least 20).
const SAMPLES: usize = 25;
/// The SSHSIG namespace each sample asks for. The armed rig's one grant
/// covers `git` only, so the door refuses this one.
const REFUSED_NAMESPACE: &str = "proxenos-notice";
/// Where the sample's inputs live in the sandbox: under the harness role,
/// which is writable on every tier.
const GUEST_DIR: &str = "/harness/notice";
/// How long a sample waits for the new line before it reports a failed
/// delivery. A cap for a broken delivery, not the limit being measured.
const DELIVERY_CAP_US: u64 = 10_000_000;
/// The ssh-agent protocol's sign request, as the recording relay sees it.
const SSH_AGENTC_SIGN_REQUEST: u8 = 13;

/// One sample, run by `bash` in the sandbox. It reads what the notice holds,
/// asks for the refused signature, then polls the notice until it changes.
/// Every timestamp is the guest's `$EPOCHREALTIME` in microseconds, with the
/// decimal separator stripped, whatever the locale. The step line on stderr is
/// for a sample that never ends (owed/release-readiness/t13/217): with it and no
/// NOTICE-SAMPLE line, the script had started, and either `ssh-keygen` did not
/// end in time or the script itself did not get on (the poll loop has its own
/// cap). It is printed before `t0`, so it is in no measured time.
const SAMPLE_SH: &str = r#"f=/run/proxenos/agent-refusal
d=/harness/notice
printf 'NOTICE-STEP asking at %s\n' "$EPOCHREALTIME" >&2
prev=
if [ -e "$f" ]; then IFS= read -r prev < "$f"; fi
t0=$EPOCHREALTIME
ssh-keygen -Y sign -n proxenos-notice -f "$d/key.pub" "$d/data" > "$d/sign.out" 2>&1
rc=$?
t1=$EPOCHREALTIME
deadline=$(( ${t1//[.,]/} + 10000000 ))
cur=$prev
polls=0
while [ "$cur" = "$prev" ]; do
  polls=$((polls + 1))
  if [ -e "$f" ]; then IFS= read -r cur < "$f"; fi
  if [ "${EPOCHREALTIME//[.,]/}" -gt "$deadline" ]; then break; fi
done
t2=$EPOCHREALTIME
changed=0
if [ "$cur" != "$prev" ]; then changed=1; fi
printf 'NOTICE-SAMPLE rc=%s changed=%s polls=%s t0=%s t1=%s t2=%s\n' \
  "$rc" "$changed" "$polls" "${t0//[.,]/}" "${t1//[.,]/}" "${t2//[.,]/}"
printf 'NOTICE-CLIENT %s\n' "$(tr '\n' ' ' < "$d/sign.out")"
printf 'NOTICE-FILE '
cat "$f"
"#;

/// One sample's facts: what the guest read and when.
struct Sample {
    t0_host: OffsetDateTime,
    at: OffsetDateTime,
    reason: String,
    /// The refused client's own round trip (guest clock).
    refusal_us: u64,
    /// The refused client's return to the first read showing the new line
    /// (guest clock): the delivery lag.
    lag_us: u64,
    polls: u64,
}

/// The notice line the guest read, checked against the P6-8 grammar:
/// `proxenos-agent-refusal/1 at=<RFC 3339 Z> reason=<r> key=<k>
/// timeout_secs=<t> meaning="<gloss of r>"` and one trailing newline.
/// Returns `(at, reason, key, timeout_secs)`. The line is rebuilt from its
/// parsed fields and the gloss table and compared whole, so no field can
/// hide a stray byte.
fn parse_notice(line: &str) -> Result<(OffsetDateTime, String, String, String)> {
    let body = line
        .strip_suffix('\n')
        .ok_or_else(|| anyhow!("the notice ends with a newline: {line:?}"))?;
    ensure!(!body.contains('\n'), "the notice is one line: {line:?}");
    let rest = body
        .strip_prefix("proxenos-agent-refusal/1 at=")
        .ok_or_else(|| anyhow!("the notice's version token and at=: {body:?}"))?;
    let (at_text, rest) = rest
        .split_once(" reason=")
        .ok_or_else(|| anyhow!("reason=: {body:?}"))?;
    let (reason, rest) = rest
        .split_once(" key=")
        .ok_or_else(|| anyhow!("key=: {body:?}"))?;
    let (key, rest) = rest
        .split_once(" timeout_secs=")
        .ok_or_else(|| anyhow!("timeout_secs=: {body:?}"))?;
    let (timeout, _meaning) = rest
        .split_once(" meaning=")
        .ok_or_else(|| anyhow!("meaning=: {body:?}"))?;
    let at = OffsetDateTime::parse(at_text, &Rfc3339)
        .with_context(|| format!("at= is RFC 3339: {at_text:?}"))?;
    ensure!(
        at_text.ends_with('Z') && at.nanosecond() == 0,
        "at= is UTC, whole seconds: {at_text:?}"
    );
    let gloss = proxenos_audit::agent_refusal_gloss(reason)
        .ok_or_else(|| anyhow!("reason {reason:?} is not a registered agent reason"))?;
    let rebuilt = format!(
        "proxenos-agent-refusal/1 at={at_text} reason={reason} key={key} \
         timeout_secs={timeout} meaning=\"{gloss}\""
    );
    ensure!(
        body == rebuilt,
        "the notice is the P6-8 grammar with the registered gloss:\n  read  {body:?}\n  built {rebuilt:?}"
    );
    Ok((at, reason.to_owned(), key.to_owned(), timeout.to_owned()))
}

/// `t` floored to the whole second (the notice's `at=` resolution).
fn floor_second(t: OffsetDateTime) -> OffsetDateTime {
    t.replace_nanosecond(0)
        .expect("zero nanoseconds is in range")
}

/// The value after `name=` in a `NOTICE-SAMPLE` line.
fn field(line: &str, name: &str) -> Result<u64> {
    let prefix = format!("{name}=");
    line.split_whitespace()
        .find_map(|token| token.strip_prefix(&prefix))
        .ok_or_else(|| anyhow!("no {name}= in {line:?}"))?
        .parse()
        .with_context(|| format!("{name}= is a number in {line:?}"))
}

/// The nearest-rank percentile of sorted `values`.
fn percentile(sorted: &[u64], p: usize) -> u64 {
    let rank = (sorted.len() * p).div_ceil(100).max(1);
    sorted[rank - 1]
}

/// Boot the armed rig on `tier`, take [`SAMPLES`] refusals, and assert and
/// record each one. `Ok(())` after a printed skip when the launch's
/// prerequisites are missing (the G1 contract).
pub(super) async fn run_notice(tier: Tier, recipe_name: &str, test_name: &str) -> Result<()> {
    let Some(mut rig) = G1Rig::boot(recipe_name, tier, test_name, Posture::On).await? else {
        return Ok(());
    };
    let sandbox_id = rig.launch.sandbox_id.clone();
    // A failure before the destroy below leaves a Firecracker VM running, and
    // its VMM can outlive the daemon: destroy what is left before propagating.
    let outcome: Result<()> = async {
        // The sample's inputs: the served key's public line (an identities
        // answer the door serves at `on`), a file to sign, and the script.
        let prep = rig
            .exec(
                &format!(
                    "set -e\nmkdir -p {GUEST_DIR}\nssh-add -L > {GUEST_DIR}/key.pub\n\
                 printf 'proxenos notice probe\\n' > {GUEST_DIR}/data\n\
                 cat > {GUEST_DIR}/sample.sh <<'SAMPLE'\n{SAMPLE_SH}SAMPLE\n\
                 command -v bash >/dev/null\ncat {GUEST_DIR}/key.pub\n"
                ),
                20_000,
            )
            .await?;
        ensure!(
            prep.exit == 0,
            "{} tier: the sample's inputs: exit {}: {}{}",
            tier.label(),
            prep.exit,
            prep.stdout,
            prep.stderr
        );
        let listed: Vec<&str> = prep.stdout.lines().collect();
        ensure!(
            listed.len() == 1,
            "exactly one served identity: {:?}",
            prep.stdout
        );
        ensure!(
            Fingerprint::of_blob(&pub_line_blob(listed[0])?) == rig.key_fingerprint,
            "the guest holds the rig key's public line: {}",
            listed[0]
        );

        let signs_before = sign_requests_seen(&rig);
        let mut samples: Vec<Sample> = Vec::with_capacity(SAMPLES);
        for index in 0..SAMPLES {
            // A repeated line would be byte-identical and coalesced (P6-8):
            // start each sample in a host second strictly after the previous
            // line's `at=`, as the flagship's repeated arms do.
            if let Some(previous) = samples.last() {
                loop {
                    let now = OffsetDateTime::now_utc();
                    if floor_second(now) > previous.at {
                        break;
                    }
                    let next = previous.at + time::Duration::seconds(1);
                    let wait = Duration::try_from(next - now).unwrap_or(Duration::ZERO);
                    tokio::time::sleep(wait + Duration::from_millis(5)).await;
                }
            }
            let t0_host = floor_second(OffsetDateTime::now_utc());
            let started = Instant::now();
            let run = rig
                .exec(&format!("bash {GUEST_DIR}/sample.sh"), 30_000)
                .await?;
            let took = started.elapsed();
            let after_host = floor_second(OffsetDateTime::now_utc());
            ensure!(
                run.exit == 0,
                "{} sample {index}: exit {} after {took:.1?}: {}{}",
                tier.label(),
                run.exit,
                run.stdout,
                run.stderr
            );
            let head = run
                .stdout
                .lines()
                .find(|line| line.starts_with("NOTICE-SAMPLE "))
                .ok_or_else(|| anyhow!("sample {index}: no NOTICE-SAMPLE line: {}", run.stdout))?;
            let client = run
                .stdout
                .lines()
                .find(|line| line.starts_with("NOTICE-CLIENT "))
                .ok_or_else(|| anyhow!("sample {index}: no NOTICE-CLIENT line: {}", run.stdout))?;
            let line = run
                .stdout
                .split_once("NOTICE-FILE ")
                .map(|(_, line)| line)
                .ok_or_else(|| anyhow!("sample {index}: no NOTICE-FILE: {}", run.stdout))?;
            ensure!(
                field(head, "rc")? != 0 && client.contains("agent refused operation"),
                "sample {index}: the door refused the sign: {head} / {client}"
            );
            ensure!(
                field(head, "changed")? == 1,
                "sample {index}: the notice did not change within {} s of the refusal: {head}\n{}",
                DELIVERY_CAP_US / 1_000_000,
                run.stdout
            );
            let (at, reason, key, timeout) =
                parse_notice(line).with_context(|| format!("sample {index}"))?;
            ensure!(
                key == rig.key_fingerprint.as_str(),
                "sample {index}: the notice names the refused request's key {}: {line:?}",
                rig.key_fingerprint
            );
            ensure!(
                timeout == "-",
                "sample {index}: a refusal that was not an ask has no timeout: {line:?}"
            );
            ensure!(
                at >= t0_host && at <= after_host,
                "sample {index}: at= {at} is this refusal's, within [T0 {t0_host}, {after_host}]"
            );
            let (t0, t1, t2) = (field(head, "t0")?, field(head, "t1")?, field(head, "t2")?);
            samples.push(Sample {
                t0_host,
                at,
                reason,
                refusal_us: t1.saturating_sub(t0),
                lag_us: t2.saturating_sub(t1),
                polls: field(head, "polls")?,
            });
        }
        ensure!(
            sign_requests_seen(&rig) == signs_before,
            "the upstream agent saw none of the refused signs"
        );

        sandbox_destroy(
            &mut rig.daemon,
            &sandbox_id,
            &rig.launch.lifecycle_capability_id,
        )
        .await?;
        let (_store, audit) = rig.daemon.shutdown_and_open_audit().await?;
        ensure!(
            audit.verify_chain(false).await?.valid,
            "audit chain invalid"
        );
        let entries = audit.query(AuditQuery::default()).await?;
        // The refused rows the notices consumed: one per sample, the reason the
        // notice carried, the rig's key, the namespace asked for.
        let refused: Vec<audit_proto::AgentRequestPayload> =
            rows_of(&entries, "agent.request", &sandbox_id)
                .filter_map(|e| audit_proto::AgentRequestPayload::decode(&e.payload[..]).ok())
                .filter(|r| {
                    r.message_type == u32::from(SSH_AGENTC_SIGN_REQUEST) && r.outcome == "refused"
                })
                .collect();
        ensure!(
            refused.len() == SAMPLES,
            "{} refused sign rows for {SAMPLES} samples: {refused:?}",
            refused.len()
        );
        for (row, sample) in refused.iter().zip(&samples) {
            ensure!(
                row.reason == sample.reason,
                "the notice carries its row's reason: {row:?}"
            );
            ensure!(
                row.key_fingerprint == rig.key_fingerprint.as_str(),
                "{row:?}"
            );
            ensure!(row.namespace == REFUSED_NAMESPACE, "{row:?}");
            ensure!(row.posture == "on", "{row:?}");
        }
        ensure!(
            samples.iter().all(|s| s.reason == "no_matching_grant"),
            "a namespace the one grant does not cover is refused no_matching_grant: {:?}",
            samples.iter().map(|s| &s.reason).collect::<Vec<_>>()
        );

        let mut lags: Vec<u64> = samples.iter().map(|s| s.lag_us).collect();
        lags.sort_unstable();
        let already = samples.iter().filter(|s| s.polls == 1).count();
        let summary = serde_json::json!({
            "n": lags.len(),
            "min_us": lags[0],
            "p50_us": percentile(&lags, 50),
            "p95_us": percentile(&lags, 95),
            "max_us": lags[lags.len() - 1],
            "already_present_at_first_read": already,
        });
        eprintln!(
            "NOTICE-LAG tier={} n={} min_us={} p50_us={} p95_us={} max_us={} already_present={}/{}",
            tier.label(),
            lags.len(),
            lags[0],
            percentile(&lags, 50),
            percentile(&lags, 95),
            lags[lags.len() - 1],
            already,
            lags.len()
        );
        emit_evidence(
            &format!("notice-{}.json", tier.label()),
            &serde_json::json!({
                "tier": tier.label(),
                "launch_kind": rig.launch.kind,
                "sandbox_id": sandbox_id,
                "posture": "on",
                "refused_namespace": REFUSED_NAMESPACE,
                "agent_key_fingerprint": rig.key_fingerprint.to_string(),
                "method": "guest clock ($EPOCHREALTIME, microseconds): lag = the refused \
                           ssh-keygen's return to the first fork-free read of \
                           /run/proxenos/agent-refusal showing the new line; T0 = the host \
                           clock floored to the second before each request",
                "lag_us": summary,
                "samples": samples.iter().map(|s| serde_json::json!({
                    "t0_host": s.t0_host.format(&Rfc3339).unwrap_or_default(),
                    "at": s.at.format(&Rfc3339).unwrap_or_default(),
                    "reason": s.reason,
                    "refusal_us": s.refusal_us,
                    "lag_us": s.lag_us,
                    "polls": s.polls,
                })).collect::<Vec<_>>(),
            }),
        );
        Ok(())
    }
    .await;
    if let Err(error) = &outcome {
        use std::io::Write as _;
        // First, as the rest can take a while: what failed. By `writeln!`, as
        // in `run_g1`.
        let _ = writeln!(
            std::io::stderr(),
            "{} failed, cleaning up: {error:#}",
            tier.label()
        );
        destroy_live_vms(&mut rig.daemon).await;
        if let Err(e) = print_last_rows(&mut rig.daemon, &sandbox_id).await {
            eprintln!("no audit rows to show: {e:#}");
        }
    }
    outcome
}

/// How many of the sandbox's newest audit rows a failure prints.
const ROWS_ON_FAILURE: usize = 60;

/// For a failed notice run (owed/release-readiness/t13/217) or a failed
/// [`run_g1`](super::g1::run_g1): the sandbox's newest audit rows, oldest first.
/// An agent request's row says that it reached the door and was judged; the
/// close row, how many requests its connection carried; a network row, what the
/// egress proxy saw of a CONNECT (its port alone: CI's logs are public); the
/// exec's row, whether the guest confirmed the stop.
pub(super) async fn print_last_rows(daemon: &mut LiveDaemon, sandbox_id: &str) -> Result<()> {
    let (_store, audit) = daemon.shutdown_and_open_audit().await?;
    let entries = audit.query(AuditQuery::default()).await?;
    let mut rows: Vec<(u64, String)> = Vec::new();
    for e in rows_of(&entries, "agent.request", sandbox_id) {
        let r = audit_proto::AgentRequestPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} agent.request connection={} type={} outcome={} reason={} duration_us={}",
                e.timestamp, r.connection_id, r.message_type, r.outcome, r.reason, r.duration_us
            ),
        ));
    }
    for e in rows_of(&entries, "agent.connection_closed", sandbox_id) {
        let r = audit_proto::AgentConnectionClosedPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} agent.connection_closed connection={} reason={} requests={} duration_us={}",
                e.timestamp, r.connection_id, r.reason, r.requests, r.duration_us
            ),
        ));
    }
    for e in rows_of(&entries, "sandbox.exec_failed", sandbox_id) {
        let r = audit_proto::SandboxExecFailedPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} sandbox.exec_failed reason={} detail={}",
                e.timestamp, r.reason, r.detail
            ),
        ));
    }
    for e in rows_of(&entries, "network.connection_attempted", sandbox_id) {
        let r = audit_proto::NetworkConnectionAttemptedPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} network.connection_attempted event={} port={} protocol={}",
                e.timestamp, r.event_id, r.destination_port, r.protocol
            ),
        ));
    }
    for e in rows_of(&entries, "network.connection_allowed", sandbox_id) {
        let r = audit_proto::NetworkConnectionAllowedPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} network.connection_allowed event={}",
                e.timestamp, r.event_id
            ),
        ));
    }
    for e in rows_of(&entries, "network.connection_denied", sandbox_id) {
        let r = audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} network.connection_denied event={} reason={}",
                e.timestamp, r.event_id, r.denial_reason
            ),
        ));
    }
    for e in rows_of(&entries, "network.connection_closed", sandbox_id) {
        let r = audit_proto::NetworkConnectionClosedPayload::decode(&e.payload[..])?;
        rows.push((
            e.sequence,
            format!(
                "{} network.connection_closed event={} up={} down={} duration_ms={} clean={}",
                e.timestamp,
                r.event_id,
                r.bytes_uploaded,
                r.bytes_downloaded,
                r.duration_ms,
                r.clean_close
            ),
        ));
    }
    rows.sort_unstable();
    for (sequence, row) in rows.iter().skip(rows.len().saturating_sub(ROWS_ON_FAILURE)) {
        eprintln!("audit row {sequence}: {row}");
    }
    Ok(())
}

/// How many SIGN_REQUESTs the recording relay has forwarded to the real
/// agent so far.
fn sign_requests_seen(rig: &G1Rig) -> usize {
    rig.seen
        .lock()
        .unwrap()
        .iter()
        .filter(|&&kind| kind == SSH_AGENTC_SIGN_REQUEST)
        .count()
}

/// The container tier: the daemon renames the notice into the sandbox's
/// control directory BEFORE it answers (P6-9), so its lag is expected to be
/// zero by construction (S-a's F8). This measures that.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notice_container_refusal_is_read_in_the_guest_and_its_lag_measured() -> Result<()> {
    let _serial = crate::common::serial_guard().await;
    let test_name = "notice_container_refusal_is_read_in_the_guest_and_its_lag_measured";
    if let Some(reason) = super::g1::g1_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    run_notice(Tier::Container, "notice-door", test_name).await
}

/// The Firecracker tier: the notice crosses the control channel as tag 18
/// and the guest entrypoint writes it. The self-hosted guests embed this
/// commit's guest and set `PROXENOS_REQUIRE_FIRECRACKER_TIER`, so it runs
/// there; `PROXENOS_REQUIRE_SSH_TOOLS` fails it rather than letting
/// `host_tools_skip_reason` skip it on either runner kind; a hosted runner's
/// proxd embeds no guest, and the test skips through the launch's `unavailable`.
/// By hand: a KVM
/// host with `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` and
/// `PROXENOS_FIRECRACKER_BINARY` set (the M6.2 record names the run). The
/// sandbox crate's
/// `firecracker::live_refusal_notice_reaches_the_guest_and_the_newest_wins`
/// pins the same path below the daemon.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured() -> Result<()> {
    let _serial = crate::common::serial_guard().await;
    let test_name = "notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured";
    if let Some(reason) = super::g1::host_tools_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    run_notice(Tier::Firecracker, "notice-door-fc", test_name).await
}
