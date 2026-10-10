// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.4 C9 (P4-53) — the two OpenSSH client probes the `IdentityAgent`
//! guidance rests on, measured against a RECORDING RELAY's wire record.
//!
//! Both questions are about a STOCK client's behaviour, not about proxd: no
//! daemon is started here. The rig is a real unprivileged `sshd` on loopback,
//! a real `ssh-agent`, and the relay from the G1 rig sitting between the
//! client and that agent so the test can say what the client actually asked
//! the agent for.
//!
//! - **Probe 1** — does a stock client ever ask the agent to sign with a key
//!   the agent did not list? The agent holds A; sshd authorizes B; the client
//!   is pointed at B with `IdentitiesOnly yes`, and B's PRIVATE half is not on
//!   disk (only `B.pub` is, at the sibling path OpenSSH reads when the private
//!   file is missing) — so the only thing that could produce B's signature is
//!   the agent. If B's private key were readable the leg would prove nothing:
//!   the client would sign locally and never ask.
//! - **Probe 2** — does a dangling `IdentityAgent` fall back to the operator's
//!   agent? Both forms: an ABSENT path, and a LEFTOVER socket file (a bound
//!   listener dropped without unlinking — `std::os::unix::net::UnixListener`
//!   does not unlink on drop, which is exactly the file `enable`'s `lstat`
//!   would find after a proxd exit).
//!
//! **The assertions are on the relay's record — message kinds and the
//! sign-request key blob — never on `-vvv` strings**, which vary by version.
//! `-vvv` is captured for the transcript only.
//!
//! DEFAULT-GATE, self-skipping (`host_tools_skip_reason`), never opt-in:
//! `tools/fleet/remote-gate` forwards no env. Where the tools cannot run,
//! it skips with the reason, except under `PROXENOS_REQUIRE_SSH_TOOLS`
//! (ci.yml's `linux` job), which fails it. A transcript rides the existing
//! `PROXENOS_LIVE_SSH_TRANSCRIPT_DIR` seam; `PROXENOS_LIVE_SSH_SEAT` names
//! the seat in the filename (the hostname otherwise — this Mac answers
//! `thor` but is the seat `mac-dev`).

#![cfg(unix)]

use super::g1::{RelayEvent, host_tools_skip_reason, run_recording_relay};
use super::rig::{PATIENCE, SshRun, keygen, spawn_live_sshd, sshd_path};
use crate::common::serial_guard;
use anyhow::{Context as _, Result, anyhow, ensure};
use base64::Engine as _;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::tbs::parse_sign_request;
use std::os::unix::fs::FileTypeExt as _;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::net::UnixListener;

/// `SSH_AGENTC_REQUEST_IDENTITIES` — the frame that proves a client reached
/// the agent at all.
const REQUEST_IDENTITIES: u8 = 11;
/// `SSH_AGENTC_SIGN_REQUEST` — the frame probe 1 counts.
const SIGN_REQUEST: u8 = 13;

/// One thing the relay saw, in order. The sign-request's key blob is kept
/// whole because the probe's whole question is WHICH key was asked for.
#[derive(Clone)]
enum RelayEntry {
    Accepted,
    Frame { kind: u8, key_blob: Option<Vec<u8>> },
}

impl RelayEntry {
    /// Transcript form. The key blob is rendered as its OpenSSH fingerprint,
    /// never as bytes — the record is committed evidence.
    fn render(&self) -> String {
        match self {
            Self::Accepted => "accept".into(),
            Self::Frame {
                kind,
                key_blob: None,
            } => format!("frame kind={kind}"),
            Self::Frame {
                kind,
                key_blob: Some(blob),
            } => format!("frame kind={kind} key={}", Fingerprint::of_blob(blob)),
        }
    }
}

/// The relay's record, drained per leg so each leg asserts on its own slice.
#[derive(Clone)]
struct Recorded(Arc<Mutex<Vec<RelayEntry>>>);

impl Recorded {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Vec::new())))
    }

    fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Let the relay's pump finish, then take everything it recorded. A
    /// fixed settle plus a stability window: a leg that expects ZERO entries
    /// must not pass merely because it read the record too early.
    async fn settle_and_take(&self) -> Vec<RelayEntry> {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut last = self.len();
        loop {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let now = self.len();
            if now == last || tokio::time::Instant::now() >= deadline {
                break;
            }
            last = now;
        }
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

fn accepts(record: &[RelayEntry]) -> usize {
    record
        .iter()
        .filter(|e| matches!(e, RelayEntry::Accepted))
        .count()
}

fn kind_count(record: &[RelayEntry], want: u8) -> usize {
    record
        .iter()
        .filter(|e| matches!(e, RelayEntry::Frame { kind, .. } if *kind == want))
        .count()
}

/// Every key blob a `SIGN_REQUEST` in this slice carried.
fn signed_blobs(record: &[RelayEntry]) -> Vec<&[u8]> {
    record
        .iter()
        .filter_map(|e| match e {
            RelayEntry::Frame {
                kind: SIGN_REQUEST,
                key_blob: Some(blob),
            } => Some(blob.as_slice()),
            _ => None,
        })
        .collect()
}

fn render(record: &[RelayEntry]) -> String {
    if record.is_empty() {
        return "(nothing — the relay was never reached)".into();
    }
    record
        .iter()
        .map(RelayEntry::render)
        .collect::<Vec<_>>()
        .join("; ")
}

/// The key blob (base64 field two) of an OpenSSH public-key line.
fn pub_line_blob(line: &str) -> Result<Vec<u8>> {
    let b64 = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow!("not a public-key line: {line:?}"))?;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .context("decode the key blob")
}

/// One probe leg: what ran, what it exited with, and what the relay saw.
struct Leg {
    name: &'static str,
    command: String,
    run: SshRun,
    record: Vec<RelayEntry>,
}

/// Run one leg and take the relay's record for it.
async fn run_leg(
    name: &'static str,
    cfg: &Path,
    args: &[&str],
    home: &Path,
    recorded: &Recorded,
    auth_sock: Option<&Path>,
) -> Result<Leg> {
    let run = run_probe_ssh(cfg, args, home, auth_sock).await?;
    Ok(Leg {
        name,
        command: format!("ssh -F <cfg:{}> {}", cfg_name(cfg), args.join(" ")),
        run,
        record: recorded.settle_and_take().await,
    })
}

/// One stock `ssh` invocation with an isolated `-F` config and a scrubbed
/// environment. `SSH_AUTH_SOCK` is REMOVED unless the leg sets it, so the
/// operator's own agent can never answer; `BatchMode yes` plus no
/// `SSH_ASKPASS`/`DISPLAY` keeps every leg non-interactive. `HOME` is a
/// throwaway directory, which is hygiene only — OpenSSH takes `~` from the
/// passwd entry, so the real protection is that every identity, known-hosts
/// and agent path in the config is absolute and under the tempdir.
async fn run_probe_ssh(
    config: &Path,
    args: &[&str],
    home: &Path,
    auth_sock: Option<&Path>,
) -> Result<SshRun> {
    let mut cmd = tokio::process::Command::new("ssh");
    cmd.arg("-F")
        .arg(config)
        .args(args)
        .env("HOME", home)
        .env_remove("SSH_AUTH_SOCK")
        .env_remove("SSH_ASKPASS")
        .env_remove("SSH_ASKPASS_REQUIRE")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(sock) = auth_sock {
        cmd.env("SSH_AUTH_SOCK", sock);
    }
    let out = tokio::time::timeout(PATIENCE, cmd.output())
        .await
        .map_err(|_| anyhow!("ssh {args:?} did not exit within {PATIENCE:?}"))??;
    Ok(SshRun {
        args: args.iter().map(|s| s.to_string()).collect(),
        code: out.status.code().unwrap_or(-1),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// `ssh-add` against the REAL agent socket, never through the relay — the
/// relay's record is reserved for what the ssh CLIENT asked for.
fn agent_add(agent_socket: &Path, key: &Path) -> Result<()> {
    let out = std::process::Command::new("ssh-add")
        .arg(key)
        .env("SSH_AUTH_SOCK", agent_socket)
        .stdin(Stdio::null())
        .output()
        .context("ssh-add")?;
    ensure!(
        out.status.success(),
        "ssh-add {}: {}",
        key.display(),
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(())
}

/// The `Host probe-host` stanza every leg shares, plus the leg's own lines.
fn write_config(path: &Path, port: u16, dir: &Path, user: &str, extra: &str) -> Result<()> {
    std::fs::write(
        path,
        format!(
            "Host probe-host\n    HostName 127.0.0.1\n    Port {port}\n    User {user}\n\
             \x20   UserKnownHostsFile {known}\n    GlobalKnownHostsFile /dev/null\n\
             \x20   StrictHostKeyChecking yes\n    BatchMode yes\n\
             \x20   NumberOfPasswordPrompts 0\n{extra}",
            known = dir.join("known_hosts").display(),
        ),
    )?;
    Ok(())
}

async fn wait_for_path(path: &Path, timeout: Duration) -> Result<()> {
    tokio::time::timeout(timeout, async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .with_context(|| format!("{} did not appear within {timeout:?}", path.display()))
}

/// The two probes, in one body because probe 2 needs exactly the rig probe 1
/// leaves behind (an agent that holds the key sshd authorizes) and because
/// ONE transcript per seat is the evidence artifact C9 asks for.
#[tokio::test]
async fn openssh_probes_the_identity_agent_guidance_rests_on() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = host_tools_skip_reason() {
        eprintln!("skip: {reason}");
        return Ok(());
    }
    let dir = TempDir::new().context("probe tempdir")?;
    let dir = dir.path();
    let home = dir.join("home");
    std::fs::create_dir_all(&home)?;
    // The account sshd will authenticate, and the certificate's principal.
    // A default-gate test must not FAIL where the host simply cannot name
    // its own user (`remote-gate` forwards no env) — that is a skip, the
    // same contract `host_tools_skip_reason` uses.
    let Some(user) = local_user() else {
        eprintln!("skip: cannot determine the local account name (USER, LOGNAME, `id -un`)");
        return Ok(());
    };

    // ---- The destination. `spawn_live_sshd` generates the host key and a
    // client key B and authorizes B; the CA line is for the certificate leg,
    // whose key C is deliberately NOT in authorized_keys, so that leg can
    // only pass through the certificate. ----
    let ca = dir.join("ca");
    keygen(&ca)?;
    let sshd = spawn_live_sshd(
        dir,
        &format!("TrustedUserCAKeys {}\n", dir.join("ca.pub").display()),
    )
    .await?;
    std::fs::write(
        dir.join("known_hosts"),
        format!(
            "[127.0.0.1]:{} {}",
            sshd.port,
            sshd.host_key_pub_contents
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        ),
    )?;
    let key_b = sshd.client_key.clone();
    let blob_b = pub_line_blob(&std::fs::read_to_string(dir.join("clientkey.pub"))?)?;

    // Key C + its certificate: the open-question-2 leg.
    let key_c = dir.join("certkey");
    keygen(&key_c)?;
    let signed = std::process::Command::new("ssh-keygen")
        .args(["-q", "-s"])
        .arg(&ca)
        .args(["-I", "gortyn-4.4-probe", "-n", &user, "-V", "+1h"])
        .arg(dir.join("certkey.pub"))
        .output()
        .context("ssh-keygen -s")?;
    ensure!(
        signed.status.success(),
        "ssh-keygen -s: {}",
        String::from_utf8_lossy(&signed.stderr).trim()
    );
    let cert_path = dir.join("certkey-cert.pub");
    let blob_c = pub_line_blob(&std::fs::read_to_string(dir.join("certkey.pub"))?)?;
    let blob_cert = pub_line_blob(&std::fs::read_to_string(&cert_path)?)?;

    // ---- The operator's agent: a real ssh-agent holding ONE key A, which
    // sshd does NOT authorize. B's and C's private halves move out of the
    // config's reach so ONLY the agent could ever produce their signatures.
    let key_a = dir.join("agentkey");
    keygen(&key_a)?;
    let agent_socket = dir.join("agent.sock");
    let _agent = tokio::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&agent_socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("spawn ssh-agent")?;
    wait_for_path(&agent_socket, Duration::from_secs(5)).await?;
    agent_add(&agent_socket, &key_a)?;
    std::fs::remove_file(&key_a)?;
    let vault = dir.join("vault");
    std::fs::create_dir(&vault)?;
    std::fs::rename(&key_b, vault.join("clientkey"))?;
    std::fs::rename(&key_c, vault.join("certkey"))?;

    // ---- The recording relay in front of it. ----
    let relay_socket = dir.join("relay.sock");
    let recorded = Recorded::new();
    let sink = recorded.clone();
    let listener = UnixListener::bind(&relay_socket)
        .with_context(|| format!("bind {}", relay_socket.display()))?;
    let relay = tokio::spawn(run_recording_relay(
        listener,
        agent_socket.clone(),
        Arc::new(move |event| {
            let entry = match event {
                RelayEvent::Accepted => RelayEntry::Accepted,
                RelayEvent::Frame(frame) => RelayEntry::Frame {
                    kind: frame.kind(),
                    key_blob: (frame.kind() == SIGN_REQUEST)
                        .then(|| parse_sign_request(frame.payload()).ok())
                        .flatten()
                        .map(|r| r.key_blob.to_vec()),
                },
            };
            sink.0.lock().unwrap().push(entry);
        }),
    ));

    // ---- The four configs. ----
    let plain_cfg = dir.join("cfg-plain");
    write_config(
        &plain_cfg,
        sshd.port,
        dir,
        &user,
        &format!(
            "    IdentitiesOnly yes\n    IdentityFile {}\n    IdentityAgent {}\n",
            key_b.display(),
            relay_socket.display()
        ),
    )?;
    let cert_cfg = dir.join("cfg-cert");
    write_config(
        &cert_cfg,
        sshd.port,
        dir,
        &user,
        &format!(
            "    IdentitiesOnly yes\n    IdentityFile {}\n    CertificateFile {}\n\
             \x20   IdentityAgent {}\n",
            key_c.display(),
            cert_path.display(),
            relay_socket.display()
        ),
    )?;
    // Probe 2's stanza names an ABSENT IdentityFile, which is what stops
    // OpenSSH falling back to its built-in `~/.ssh/id_*` defaults (they are
    // added only when no IdentityFile is configured) — the operator's real
    // keys are never read. `IdentitiesOnly` is deliberately NOT set: the
    // control leg must be able to use the agent's key.
    let absent_key = dir.join("absent-key");
    let dangling_base = format!("    IdentityFile {}\n", absent_key.display());
    let control_cfg = dir.join("cfg-p2-control");
    write_config(&control_cfg, sshd.port, dir, &user, &dangling_base)?;
    let absent_agent = dir.join("absent-agent.sock");
    let absent_cfg = dir.join("cfg-p2-absent");
    write_config(
        &absent_cfg,
        sshd.port,
        dir,
        &user,
        &format!(
            "{dangling_base}    IdentityAgent {}\n",
            absent_agent.display()
        ),
    )?;
    // The LEFTOVER form: bind, then drop WITHOUT unlinking. std's
    // UnixListener leaves the file behind — the whole hazard.
    let leftover = dir.join("leftover.sock");
    drop(std::os::unix::net::UnixListener::bind(&leftover).context("bind the leftover socket")?);
    ensure!(
        std::fs::symlink_metadata(&leftover)?
            .file_type()
            .is_socket(),
        "dropping a std UnixListener must leave a SOCKET file behind"
    );
    let leftover_cfg = dir.join("cfg-p2-leftover");
    write_config(
        &leftover_cfg,
        sshd.port,
        dir,
        &user,
        &format!("{dangling_base}    IdentityAgent {}\n", leftover.display()),
    )?;

    let mut legs: Vec<Leg> = Vec::new();

    // =================================================================
    // Probe 1 — a key the agent did not list
    // =================================================================

    // (1a) The agent holds A only. `-vvv` here purely for the transcript;
    // every assertion below is on the record.
    let l = run_leg(
        "probe 1a — unlisted plain key (agent holds A, sshd authorizes B)",
        &plain_cfg,
        &["-vvv", "probe-host", "true"],
        &home,
        &recorded,
        None,
    )
    .await?;
    // The record first: it is the probe's thesis, and the exit code only
    // corroborates it.
    ensure!(
        kind_count(&l.record, REQUEST_IDENTITIES) >= 1,
        "1a: the relay WAS reached — at least one REQUEST_IDENTITIES: {}",
        render(&l.record)
    );
    ensure!(
        !signed_blobs(&l.record).iter().any(|b| *b == blob_b),
        "1a: NO sign request may carry B's blob: {}",
        render(&l.record)
    );
    ensure!(
        kind_count(&l.record, SIGN_REQUEST) == 0,
        "1a: no sign request at all: {}",
        render(&l.record)
    );
    ensure!(
        l.run.code == 255,
        "1a: a client with no key source must fail; code {} stderr {} B",
        l.run.code,
        l.run.stderr.len()
    );
    legs.push(l);

    // (1b) The same question with a CERTIFICATE identity (open question 2).
    let l = run_leg(
        "probe 1b — unlisted certificate identity (agent holds A)",
        &cert_cfg,
        &["probe-host", "true"],
        &home,
        &recorded,
        None,
    )
    .await?;
    ensure!(
        l.run.code == 255,
        "1b: code {} {:?}",
        l.run.code,
        l.run.stderr
    );
    ensure!(
        kind_count(&l.record, REQUEST_IDENTITIES) >= 1,
        "1b: the relay was reached: {}",
        render(&l.record)
    );
    ensure!(
        kind_count(&l.record, SIGN_REQUEST) == 0,
        "1b: a certificate does not buy a signature the agent cannot make: {}",
        render(&l.record)
    );
    legs.push(l);

    // (1c) CONTROL for the certificate leg: the agent gains C.
    agent_add(&agent_socket, &vault.join("certkey"))?;
    let l = run_leg(
        "probe 1c — certificate control (agent now holds C)",
        &cert_cfg,
        &["probe-host", "true"],
        &home,
        &recorded,
        None,
    )
    .await?;
    ensure!(
        l.run.code == 0,
        "1c: the certificate control must succeed; code {} stderr {:?}",
        l.run.code,
        l.run.stderr
    );
    let blobs = signed_blobs(&l.record);
    ensure!(
        blobs.iter().any(|b| *b == blob_c),
        "1c: the sign request carries C's PLAIN key blob: {}",
        render(&l.record)
    );
    // OBSERVED, and the reason this leg is worth keeping: the client asks the
    // agent to sign with the plain key, NOT with the certificate blob — so a
    // certificate identity changes nothing the agent (or a broker in front of
    // it) sees.
    ensure!(
        !blobs.iter().any(|b| *b == blob_cert),
        "1c: the certificate blob itself is NOT what the agent is asked for: {}",
        render(&l.record)
    );
    legs.push(l);

    // (1d) CONTROL for the plain leg: the agent gains B.
    agent_add(&agent_socket, &vault.join("clientkey"))?;
    let l = run_leg(
        "probe 1d — plain control (agent now holds B)",
        &plain_cfg,
        &["probe-host", "true"],
        &home,
        &recorded,
        None,
    )
    .await?;
    ensure!(
        l.run.code == 0,
        "1d: the control must succeed; code {} stderr {:?}",
        l.run.code,
        l.run.stderr
    );
    ensure!(
        signed_blobs(&l.record).iter().any(|b| *b == blob_b),
        "1d: a sign request carrying B's blob: {}",
        render(&l.record)
    );
    legs.push(l);

    // =================================================================
    // Probe 2 — a dangling IdentityAgent. The agent now holds B, so the
    // operator's keys WOULD work; every leg below sets SSH_AUTH_SOCK to the
    // relay, which is what a fallback would find.
    // =================================================================

    let l = run_leg(
        "probe 2a — IdentityAgent at an ABSENT path",
        &absent_cfg,
        &["probe-host", "true"],
        &home,
        &recorded,
        Some(&relay_socket),
    )
    .await?;
    ensure!(
        accepts(&l.record) == 0,
        "2a: the operator's agent must never be reached: {}",
        render(&l.record)
    );
    ensure!(
        l.run.code == 255,
        "2a: code {} stderr {:?}",
        l.run.code,
        l.run.stderr
    );
    ensure!(
        !absent_agent.exists(),
        "2a's path really is absent: {}",
        absent_agent.display()
    );
    legs.push(l);

    let l = run_leg(
        "probe 2b — IdentityAgent at a LEFTOVER socket file",
        &leftover_cfg,
        &["-vvv", "probe-host", "true"],
        &home,
        &recorded,
        Some(&relay_socket),
    )
    .await?;
    ensure!(
        accepts(&l.record) == 0,
        "2b: the operator's agent must never be reached: {}",
        render(&l.record)
    );
    ensure!(
        l.run.code == 255,
        "2b: code {} stderr {} B",
        l.run.code,
        l.run.stderr.len()
    );
    // The relay record cannot tell 2b from 2a — both are "nothing arrived".
    // The forms are distinguished HERE, on the file the client was pointed
    // at: 2a's path does not exist, 2b's is a socket with nothing behind it,
    // and it is still a socket afterwards (the client neither created nor
    // cleared it). Unlinking it before the leg turns 2b INTO 2a.
    ensure!(
        std::fs::symlink_metadata(&leftover)
            .map(|m| m.file_type().is_socket())
            .unwrap_or(false),
        "2b: the leftover socket is still there afterwards (2a's path is not): {}",
        leftover.display()
    );
    legs.push(l);

    let l = run_leg(
        "probe 2 control — no IdentityAgent line (SSH_AUTH_SOCK -> the relay)",
        &control_cfg,
        &["probe-host", "true"],
        &home,
        &recorded,
        Some(&relay_socket),
    )
    .await?;
    ensure!(
        l.run.code == 0,
        "2 control: the operator's agent still works; code {} stderr {:?}",
        l.run.code,
        l.run.stderr
    );
    ensure!(
        accepts(&l.record) >= 1 && signed_blobs(&l.record).iter().any(|b| *b == blob_b),
        "2 control: the relay was reached and signed with B: {}",
        render(&l.record)
    );
    legs.push(l);

    relay.abort();

    // ---- Evidence (written only when the seam's dir is set) ----
    if let Some(out) = std::env::var_os("PROXENOS_LIVE_SSH_TRANSCRIPT_DIR") {
        let seat = std::env::var("PROXENOS_LIVE_SSH_SEAT").unwrap_or_else(|_| {
            std::process::Command::new("hostname")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|_| "unknown".into())
        });
        let banner = |args: &[&str]| {
            std::process::Command::new(args[0])
                .args(&args[1..])
                .output()
                .map(|o| {
                    let text = if o.stderr.is_empty() {
                        &o.stdout
                    } else {
                        &o.stderr
                    };
                    String::from_utf8_lossy(text).trim().to_string()
                })
                .unwrap_or_default()
        };
        let sshd_bin = sshd_path().expect("checked by the skip reason");
        let mut text = format!(
            "# gortyn/4.4 C9 — OpenSSH probes 1 and 2 on a recording relay (P4-53)\n\
             seat: {seat}\nssh: {}\nsshd: {}\nstand-in sshd port: {}\n\
             agent: one real ssh-agent behind the rig's recording relay\n\
             keys: A (agent-only, never authorized) · B (sshd-authorized) · \
             C + certificate (CA-signed, NOT in authorized_keys)\n\
             redaction: the local account name and the tempdir path are \
             replaced below with <user> / <tmp>\n\n\
             Every assertion in this test is on the `relay record` lines; the \
             `-vvv` stderr at the end is transcript only.\n\n",
            banner(&["ssh", "-V"]),
            banner(&[&sshd_bin.to_string_lossy(), "-V"]),
            sshd.port,
        );
        let mut verbose = String::new();
        for l in &legs {
            text.push_str(&format!(
                "## {}\n$ {}\nexit={} stdout={} B stderr={} B\nrelay record: {}\n\n",
                l.name,
                l.command,
                l.run.code,
                l.run.stdout.len(),
                l.run.stderr.len(),
                render(&l.record),
            ));
            if l.run.args.iter().any(|a| a == "-vvv") {
                verbose.push_str(&format!(
                    "\n## {} — ssh -vvv (stderr)\n{}",
                    l.name, l.run.stderr
                ));
            }
        }
        text.push_str(&verbose);
        let redacted = text
            .replace(&dir.display().to_string(), "<tmp>")
            .replace(&user, "<user>");
        let path = Path::new(&out).join(format!("M4.4-probe-{seat}.txt"));
        std::fs::write(&path, redacted).with_context(|| format!("write {}", path.display()))?;
        eprintln!("transcript: {}", path.display());
    }
    Ok(())
}

/// The local account name: `USER`, then `LOGNAME`, then `id -un`.
fn local_user() -> Option<String> {
    for var in ["USER", "LOGNAME"] {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
        {
            return Some(v);
        }
    }
    let out = std::process::Command::new("id").arg("-un").output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !name.is_empty()).then_some(name)
}

/// The config's basename, so the transcript names the leg's stanza without
/// carrying a tempdir path into every `$` line.
fn cfg_name(cfg: &Path) -> String {
    cfg.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
