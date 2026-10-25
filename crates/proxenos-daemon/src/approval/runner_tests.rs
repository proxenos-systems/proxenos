// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P6-1's table: a fake helper (a shell script; the runner is Unix-only) driven
//! through every behaviour the protocol names, each mapping to exactly ONE
//! outcome per phase. Which phase an outcome lands in is what 6.4b's spend
//! accounting keys on: a [`Readiness::Failed`] is before the spend (nothing
//! spent), an [`Answer`] after it.

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use proxenos_grants::approval::{FACTOR_FAILURES, FACTOR_KINDS, FactorPublicKey, SshSignApproval};

use super::*;

struct Rig {
    tmp: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        Self {
            tmp: tempfile::TempDir::new().unwrap(),
        }
    }

    fn dir(&self) -> &Path {
        self.tmp.path()
    }

    /// A fake helper whose body runs under `/bin/sh` with `$D` set to the
    /// rig's directory (for its argv/stdin/pid records).
    fn helper(&self, name: &str, body: &str) -> PathBuf {
        let path = self.dir().join(name);
        let script = format!("#!/bin/sh\nD='{}'\n{body}\n", self.dir().display());
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn factor_file(&self) -> PathBuf {
        self.dir().join("macos_secure_enclave.json")
    }

    fn record(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir().join(name)).unwrap_or_default()
    }
}

const V: &str = "echo proxenos-approval/1";
const READY: &str = "echo proxenos-approval/1; echo ready; read -r req; read -r sheet";

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

fn request() -> ApprovalRequest {
    ApprovalRequest::ssh_sign(
        &[7; 32],
        &SshSignApproval {
            key_blob: b"\0\0\0\x0bssh-ed25519",
            data: b"fixture",
            flags: 0,
            grant_id: "github-push-mac-dev",
            sandbox_id: "0f5d6c1e-8a3b-4d2f-9e71-6b8c2a4d9f10",
        },
    )
}

fn sheet() -> SheetText {
    SheetText::new("sign in to github.com as \u{201c}git\u{201d} for sandbox demo-agent").unwrap()
}

async fn readiness(rig: &Rig, body: &str) -> Readiness {
    let helper = rig.helper("h", body);
    start_sign(&helper, &rig.factor_file(), soon()).await
}

fn failed(r: &Readiness) -> Option<FactorFailure> {
    match r {
        Readiness::Failed(f) => Some(*f),
        _ => None,
    }
}

async fn answer(rig: &Rig, body: &str) -> Answer {
    let helper = rig.helper("h", body);
    match start_sign(&helper, &rig.factor_file(), soon()).await {
        Readiness::Ready(pending) => pending.ask(&request(), &sheet(), soon()).await,
        other => panic!("expected ready, got {other:?}"),
    }
}

const HU: FactorFailure = FactorFailure::HelperUnavailable;

#[tokio::test]
async fn ready_is_ready() {
    let rig = Rig::new();
    assert!(matches!(readiness(&rig, READY).await, Readiness::Ready(_)));
}

/// Every kind the helper may report, before `ready`: exactly that failure, and
/// nothing reaches a sheet.
#[tokio::test]
async fn each_failed_kind_before_ready_is_that_failure() {
    let rig = Rig::new();
    for failure in FACTOR_FAILURES.iter().filter(|f| f.helper_may_report()) {
        let r = readiness(&rig, &format!("{V}; echo 'failed {}'", failure.as_str())).await;
        assert_eq!(failed(&r), Some(*failure), "{failure:?}");
    }
}

#[tokio::test]
async fn a_malformed_readiness_is_helper_unavailable() {
    let rig = Rig::new();
    let rows = [
        (
            "wrong version",
            "echo proxenos-approval/2; echo ready".to_owned(),
        ),
        ("no version", "echo ready".to_owned()),
        (
            "version with a trailing space",
            "echo 'proxenos-approval/1 '; echo ready".to_owned(),
        ),
        ("garbage", format!("{V}; echo maybe")),
        (
            "daemon-only kind",
            format!("{V}; echo 'failed signature_invalid'"),
        ),
        (
            "unknown kind",
            format!("{V}; echo 'failed other_CryptoTokenKit_-3'"),
        ),
        ("bare failed", format!("{V}; echo failed")),
        ("declined before ready", format!("{V}; echo declined")),
        (
            "ok before ready",
            format!("{V}; echo 'ok {}'", "ab".repeat(64)),
        ),
        ("CRLF", format!("{V}; printf 'ready\\r\\n'")),
        ("oversize", format!("{V}; printf '%0300d\\n' 0")),
        (
            "oversize without newline",
            format!("{V}; printf '%04000d' 0"),
        ),
        ("partial then exit", format!("{V}; printf rea")),
        ("exit after version", V.to_owned()),
        ("exit with nothing", "exit 0".to_owned()),
        ("crash", "kill -9 $$".to_owned()),
        ("killed mid-line", format!("{V}; printf rea; kill -9 $$")),
        ("non-ASCII", format!("{V}; printf 'r\\303\\251ady\\n'")),
    ];
    for (what, body) in rows {
        assert_eq!(failed(&readiness(&rig, &body).await), Some(HU), "{what}");
    }
}

#[tokio::test]
async fn a_helper_that_cannot_run_is_helper_unavailable() {
    let rig = Rig::new();
    let missing = rig.dir().join("absent");
    assert_eq!(
        failed(&start_sign(&missing, &rig.factor_file(), soon()).await),
        Some(HU)
    );
    // Relative: refused before any spawn — the runner never searches PATH.
    assert_eq!(
        failed(&start_sign(Path::new("sh"), &rig.factor_file(), soon()).await),
        Some(HU)
    );
    let not_exec = rig.helper("noexec", READY);
    std::fs::set_permissions(&not_exec, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        failed(&start_sign(&not_exec, &rig.factor_file(), soon()).await),
        Some(HU)
    );
}

/// Whatever the helper writes to stderr is not the protocol, and a flood of it
/// cannot block the helper (stderr is discarded, not piped).
#[tokio::test]
async fn stderr_is_discarded_even_in_bulk() {
    let rig = Rig::new();
    let body = format!("head -c 262144 /dev/zero >&2; echo 'failed not_matched' >&2; {READY}");
    assert!(matches!(readiness(&rig, &body).await, Readiness::Ready(_)));
}

/// The cap is enforced while reading, not after: a line with no end is refused
/// once it passes the cap, instead of being buffered until the deadline.
#[tokio::test]
async fn an_endless_line_is_refused_at_the_cap_not_at_the_deadline() {
    let rig = Rig::new();
    let helper = rig.helper(
        "h",
        &format!("{V}; head -c 1000000 /dev/zero | tr '\\0' a; exec sleep 30"),
    );
    let started = std::time::Instant::now();
    let r = start_sign(
        &helper,
        &rig.factor_file(),
        Instant::now() + Duration::from_secs(3),
    )
    .await;
    assert_eq!(failed(&r), Some(HU), "{r:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn silence_past_the_deadline_is_deadline_passed_and_prompt() {
    let rig = Rig::new();
    let helper = rig.helper("h", &format!("{V}; exec sleep 30"));
    let started = std::time::Instant::now();
    let r = start_sign(
        &helper,
        &rig.factor_file(),
        Instant::now() + Duration::from_millis(300),
    )
    .await;
    assert!(matches!(r, Readiness::DeadlinePassed), "{r:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Q03's order inside the runner: a deadline that is already due wins over a
/// line that is already there.
#[tokio::test]
async fn the_deadline_is_checked_before_the_line() {
    let rig = Rig::new();
    let helper = rig.helper("h", READY);
    let r = start_sign(&helper, &rig.factor_file(), Instant::now()).await;
    assert!(matches!(r, Readiness::DeadlinePassed), "{r:?}");

    let helper = rig.helper("h2", &format!("{READY}; echo declined"));
    let Readiness::Ready(pending) = start_sign(&helper, &rig.factor_file(), soon()).await else {
        panic!("expected ready");
    };
    // Give the helper time to answer, so the answer is ALREADY buffered.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        pending.ask(&request(), &sheet(), Instant::now()).await,
        Answer::DeadlinePassed
    );
}

/// proxd's half of the framing, as the helper receives it: argv `sign
/// <factor file>`, then the request as lowercase hex, then the sheet text.
#[tokio::test]
async fn the_helper_receives_argv_the_request_hex_and_the_sheet_line() {
    let rig = Rig::new();
    let body = format!(
        "printf '%s\\n' \"$@\" > \"$D/argv\"; {READY}; \
         printf '%s\\n%s\\n' \"$req\" \"$sheet\" > \"$D/stdin\"; echo declined"
    );
    assert_eq!(answer(&rig, &body).await, Answer::Declined);
    assert_eq!(
        rig.record("argv"),
        format!("sign\n{}\n", rig.factor_file().display())
    );
    assert_eq!(
        rig.record("stdin"),
        format!(
            "{}\n{}\n",
            encode_lower_hex(request().as_bytes()),
            "sign in to github.com as \u{201c}git\u{201d} for sandbox demo-agent"
        )
    );
}

fn test_key() -> SigningKey {
    let mut scalar = [0u8; 32];
    scalar[0] = 0x11;
    scalar[31] = 0x2b;
    SigningKey::from_slice(&scalar).unwrap()
}

fn enrolled(key: &SigningKey) -> FactorPublicKey {
    FactorPublicKey::from_sec1(key.verifying_key().to_encoded_point(false).as_bytes()).unwrap()
}

fn hex_sig(key: &SigningKey, bytes: &[u8]) -> String {
    let sig: Signature = key.sign(bytes);
    encode_lower_hex(&sig.to_bytes())
}

/// `ok` returns the signature UNVERIFIED; the caller's verify decides. Over the
/// request proxd built it verifies, and a signature over any other request is
/// the caller's `signature_invalid`.
#[tokio::test]
async fn ok_returns_the_signature_and_only_the_built_request_verifies_it() {
    let rig = Rig::new();
    let key = test_key();
    let good = hex_sig(&key, request().as_bytes());
    let Answer::Signed(sig) = answer(&rig, &format!("{READY}; echo 'ok {good}'")).await else {
        panic!("expected a signature");
    };
    assert!(enrolled(&key).verify(&request(), &sig));

    let other = ApprovalRequest::ssh_sign(
        &[8; 32],
        &SshSignApproval {
            key_blob: b"\0\0\0\x0bssh-ed25519",
            data: b"fixture",
            flags: 0,
            grant_id: "github-push-mac-dev",
            sandbox_id: "0f5d6c1e-8a3b-4d2f-9e71-6b8c2a4d9f10",
        },
    );
    let stale = hex_sig(&key, other.as_bytes());
    let Answer::Signed(sig) = answer(&rig, &format!("{READY}; echo 'ok {stale}'")).await else {
        panic!("expected a signature");
    };
    assert!(!enrolled(&key).verify(&request(), &sig));
}

#[tokio::test]
async fn declined_is_declined() {
    let rig = Rig::new();
    assert_eq!(
        answer(&rig, &format!("{READY}; echo declined")).await,
        Answer::Declined
    );
}

#[tokio::test]
async fn each_failed_kind_after_ready_is_that_failure() {
    let rig = Rig::new();
    for failure in FACTOR_FAILURES.iter().filter(|f| f.helper_may_report()) {
        let got = answer(
            &rig,
            &format!("{READY}; echo 'failed {}'", failure.as_str()),
        )
        .await;
        assert_eq!(got, Answer::Failed(*failure), "{failure:?}");
    }
}

#[tokio::test]
async fn a_malformed_answer_is_helper_unavailable() {
    let rig = Rig::new();
    let sig = "ab".repeat(64);
    let rows = [
        ("127 hex", format!("{READY}; echo 'ok {}'", &sig[..127])),
        ("129 hex", format!("{READY}; echo 'ok {sig}a'")),
        ("130 hex", format!("{READY}; echo 'ok {sig}ab'")),
        (
            "uppercase hex",
            format!("{READY}; echo 'ok {}'", sig.to_ascii_uppercase()),
        ),
        ("double space", format!("{READY}; echo 'ok  {sig}'")),
        ("bare ok", format!("{READY}; echo ok")),
        (
            "daemon-only kind",
            format!("{READY}; echo 'failed signature_invalid'"),
        ),
        (
            "unknown kind",
            format!("{READY}; echo 'failed user_cancel'"),
        ),
        ("Declined", format!("{READY}; echo Declined")),
        ("oversize", format!("{READY}; printf 'ok %0300d\\n' 0")),
        ("exit with no answer", READY.to_owned()),
        (
            "killed mid-answer",
            format!("{READY}; printf 'ok abab'; kill -9 $$"),
        ),
        ("killed with no answer", format!("{READY}; kill -9 $$")),
        (
            "helper gone before the request",
            format!("{V}; echo ready; exit 0"),
        ),
    ];
    for (what, body) in rows {
        assert_eq!(answer(&rig, &body).await, Answer::Failed(HU), "{what}");
    }
}

fn gone_or_zombie(pid: &str) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid.trim()])
        .output()
        .unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    stat.trim().is_empty() || stat.trim_start().starts_with('Z')
}

async fn eventually_gone(pid: &str) -> bool {
    for _ in 0..50 {
        if gone_or_zombie(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

/// The deadline kills the helper (the sheet's dismissal, G4), and so does
/// dropping a pending ask — the caller's withdrawal is its drop.
#[tokio::test]
async fn the_deadline_and_a_drop_each_kill_the_helper() {
    let rig = Rig::new();
    let body = format!("echo $$ > \"$D/pid\"; {READY}; exec sleep 30");
    let helper = rig.helper("h", &body);
    let Readiness::Ready(pending) = start_sign(&helper, &rig.factor_file(), soon()).await else {
        panic!("expected ready");
    };
    let pid = rig.record("pid");
    assert!(!gone_or_zombie(&pid), "the helper is alive while it waits");
    let got = pending
        .ask(
            &request(),
            &sheet(),
            Instant::now() + Duration::from_millis(300),
        )
        .await;
    assert_eq!(got, Answer::DeadlinePassed);
    assert!(
        eventually_gone(&pid).await,
        "the deadline killed the helper"
    );

    let helper = rig.helper("h2", &body);
    let Readiness::Ready(pending) = start_sign(&helper, &rig.factor_file(), soon()).await else {
        panic!("expected ready");
    };
    let pid = rig.record("pid");
    assert!(!gone_or_zombie(&pid));
    drop(pending);
    assert!(eventually_gone(&pid).await, "the drop killed the helper");
}

#[tokio::test]
async fn the_helper_is_told_proxds_pid() {
    // #647's delta review, D5/D6: the helper arms its parent watch from
    // this, never from its own first read of the parent pid.
    let rig = Rig::new();
    let helper = rig.helper(
        "parent",
        &format!("printf %s \"${PARENT_PID_ENV}\" > \"$D/parent\"; {V}; echo failed pin_required"),
    );
    let got = start_sign(&helper, &rig.factor_file(), soon()).await;
    assert!(
        matches!(got, Readiness::Failed(FactorFailure::PinRequired)),
        "{got:?}"
    );
    assert_eq!(rig.record("parent"), std::process::id().to_string());
}

/// gortyn/7.2a (the operator's ruling, 2026-10-14): a process the helper
/// started — the Linux PIN prompt — dies with it, on the deadline, on the
/// caller's drop, and when readiness fails; a prompt that outlived the
/// helper would stay on the desktop taking a PIN that goes nowhere.
/// Splice: drop `.process_group(0)` (the prompt shares proxd's group, so the
/// group kill misses it) or the `HelperGroup` kill — this goes red.
#[tokio::test]
async fn whatever_the_helper_started_dies_with_it() {
    let rig = Rig::new();
    let prompt = "sleep 60 & echo $! > \"$D/prompt\"";
    let ready = format!("{prompt}; {READY}; exec sleep 30");

    let helper = rig.helper("deadline", &ready);
    let Readiness::Ready(pending) = start_sign(&helper, &rig.factor_file(), soon()).await else {
        panic!("expected ready");
    };
    let pid = rig.record("prompt");
    assert!(
        !gone_or_zombie(&pid),
        "the prompt is up while the helper waits"
    );
    let got = pending
        .ask(
            &request(),
            &sheet(),
            Instant::now() + Duration::from_millis(300),
        )
        .await;
    assert_eq!(got, Answer::DeadlinePassed);
    assert!(
        eventually_gone(&pid).await,
        "the deadline killed the prompt"
    );

    let helper = rig.helper("drop", &ready);
    let Readiness::Ready(pending) = start_sign(&helper, &rig.factor_file(), soon()).await else {
        panic!("expected ready");
    };
    let pid = rig.record("prompt");
    drop(pending);
    assert!(eventually_gone(&pid).await, "the drop killed the prompt");

    let helper = rig.helper(
        "failed",
        &format!("{prompt}; {V}; echo failed pin_required"),
    );
    let got = start_sign(&helper, &rig.factor_file(), soon()).await;
    assert!(
        matches!(got, Readiness::Failed(FactorFailure::PinRequired)),
        "{got:?}"
    );
    assert!(
        eventually_gone(&rig.record("prompt")).await,
        "a refusal leaves nothing behind"
    );
}

#[test]
fn sheet_text_is_one_bounded_line() {
    assert!(SheetText::new("sign in to github.com as \u{201c}git\u{201d}").is_some());
    assert!(SheetText::new(&"x".repeat(MAX_SHEET_TEXT_BYTES)).is_some());
    for bad in ["", "a\nb", "a\rb", "a\tb", "a\0b", "a\u{7f}b", "a\u{85}b"] {
        assert!(SheetText::new(bad).is_none(), "{bad:?}");
    }
    assert!(SheetText::new(&"x".repeat(MAX_SHEET_TEXT_BYTES + 1)).is_none());
}

#[test]
fn the_helper_is_beside_the_resolved_executable() {
    assert_eq!(
        helper_beside(
            Path::new("/Applications/Proxenos.app/Contents/MacOS/proxd"),
            HELPER_FILE_NAME
        ),
        Some(PathBuf::from(
            "/Applications/Proxenos.app/Contents/MacOS/proxenos-approval"
        ))
    );
    assert_eq!(
        helper_beside(
            Path::new("/h/.proxenos/selfhost/bin/builds/0123abc/proxd"),
            HELPER_FILE_NAME
        ),
        Some(PathBuf::from(
            "/h/.proxenos/selfhost/bin/builds/0123abc/proxenos-approval"
        ))
    );
    assert_eq!(helper_beside(Path::new("/"), HELPER_FILE_NAME), None);
}

/// gortyn/7.1 (P7-3): the STAGED map, on every platform from any lane.
/// Touch ID's helper on macOS only; `yubikey_piv` on a platform only once its
/// helper there can serve an ask — Linux's `proxenos-factor` since 7.2a, and
/// macOS's `proxenos-approval` (the Swift helper's format-2 mode) since 7.2b,
/// each changing this table on purpose.
#[test]
fn the_helper_map_is_staged_by_kind() {
    for platform in Platform::ALL {
        assert_eq!(
            helper_file_name_on(FactorKind::MacosSecureEnclave, platform),
            (platform == Platform::Macos).then_some("proxenos-approval"),
            "{platform:?}"
        );
        assert_eq!(
            helper_file_name_on(FactorKind::YubikeyPiv, platform),
            match platform {
                Platform::Macos => Some("proxenos-approval"),
                Platform::Linux => Some("proxenos-factor"),
                Platform::Windows => None,
            },
            "{platform:?}"
        );
    }
    for kind in FACTOR_KINDS {
        assert_eq!(
            helper_file_name(*kind),
            helper_file_name_on(*kind, Platform::CURRENT)
        );
    }

    let helpers = helpers_beside(Path::new("/h/builds/0123abc/proxd"));
    assert_eq!(
        helpers.for_kind(FactorKind::YubikeyPiv),
        match Platform::CURRENT {
            Platform::Macos => Some(Path::new("/h/builds/0123abc/proxenos-approval")),
            Platform::Linux => Some(Path::new("/h/builds/0123abc/proxenos-factor")),
            Platform::Windows => None,
        }
    );
    assert_eq!(
        helpers.for_kind(FactorKind::MacosSecureEnclave),
        cfg!(target_os = "macos").then_some(Path::new("/h/builds/0123abc/proxenos-approval"))
    );
    assert_eq!(helpers.is_empty(), Platform::CURRENT == Platform::Windows);
}

/// Each platform's helpers resolve beside this test binary's resolved path:
/// on macOS both kinds' — ONE binary, `proxenos-approval` (decision 3;
/// 7.2b) — and on Linux the YubiKey kind's (gortyn/7.2a). A mapped helper
/// absent beside the executable is `helper_unavailable` at an ask, never a
/// PATH lookup and never a silent "no factor".
#[test]
fn resolve_helpers_names_this_platforms_helpers_beside_the_executable() {
    let resolved = resolve_helpers();
    // Beside THIS executable's resolved path (V8/A5-3): an absolute path with
    // the right file name in some other directory (the working directory,
    // say) is no helper of this build.
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let expected: &[(FactorKind, &str)] = match Platform::CURRENT {
        Platform::Macos => &[
            (FactorKind::MacosSecureEnclave, HELPER_FILE_NAME),
            (FactorKind::YubikeyPiv, HELPER_FILE_NAME),
        ],
        Platform::Linux => &[(FactorKind::YubikeyPiv, LINUX_FACTOR_HELPER_FILE_NAME)],
        Platform::Windows => &[],
    };
    for kind in FACTOR_KINDS {
        let name = expected.iter().find(|(k, _)| k == kind).map(|(_, n)| *n);
        match (resolved.for_kind(*kind), name) {
            (Some(path), Some(name)) => {
                assert!(path.is_absolute(), "{kind:?}");
                assert_eq!(path.file_name().unwrap(), name, "{kind:?}");
                assert_eq!(path.parent(), exe.parent(), "{kind:?}");
            }
            (None, None) => {}
            (path, name) => panic!("{kind:?}: resolved {path:?}, expected {name:?}"),
        }
    }
}
