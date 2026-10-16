// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The ask's tables over a FIXED enrolled set, on `ask_tests.rs`'s rig: they
//! write the factors they need, so they run once (never in the two-factor
//! build, `ask_two_factor_tests.rs`).

use super::*;

// ============================================================================
// gortyn/7.1 (P7-3, P7-5) — a format-2 file is read, validated and dropped
// until its kind's helper lands: inert beside Touch ID, and alone it asks
// nothing, exactly as a seat with no helper
// ============================================================================

impl Rig {
    /// Enroll gortyn/7.0's recorded 5.8.0 token beside whatever is there: a
    /// VALID format-2 file (the read accepts it), whose kind no helper serves.
    fn enroll_token(&self) {
        use crate::approval::enrollment::tests::{token_580, v2_name, v2_value};
        let token = token_580();
        let path = self.file("factors").join(v2_name(token.serial, "9c"));
        std::fs::write(&path, v2_value(&token).to_string()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let read = crate::approval::enrollment::read_enrolled(
            &self.file("factors"),
            rustix::process::geteuid().as_raw(),
        );
        assert!(read.rejected.is_empty(), "{:?}", read.rejected);
        assert!(
            read.factors
                .iter()
                .any(|e| e.factor.kind == proxenos_grants::approval::FactorKind::YubikeyPiv),
            "the token file is a usable enrollment to the read"
        );
    }
}

/// P7-5: a valid format-2 file beside the Touch ID file changes nothing — the
/// ask runs Touch ID's helper (the token's file sorts after it, and its kind
/// has no helper), and the approval is the rig's Touch ID stand-in's.
#[tokio::test]
async fn a_token_file_beside_touch_id_changes_nothing() {
    let rig = Rig::new(EnforcePosture::On);
    rig.enroll_token();
    rig.install(&[allowance("allow").uses(3)]);
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    let Row::Allowed(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_kind, "macos_secure_enclave");
    assert_eq!(row.factor_policy, "biometry_current_set");
    assert_eq!(rig.started().len(), 1, "one helper, Touch ID's");
}

/// P7-3 / P7-5: a seat whose ONLY enrollment is a format-2 file asks nothing —
/// no helper starts, nothing is spent — and its decision and rows are exactly
/// those of a seat with no helper at all (today's `prompt_unavailable`).
#[tokio::test]
async fn only_a_token_file_asks_nothing_like_a_seat_with_no_helper() {
    let token_only = Rig::new(EnforcePosture::On);
    std::fs::remove_file(token_only.file("factors").join("macos_secure_enclave.json")).unwrap();
    token_only.enroll_token();
    let no_helper = Rig::with(
        EnforcePosture::On,
        30,
        Duration::from_millis(200),
        Helper::None,
    );
    let mut outcomes = Vec::new();
    for rig in [&token_only, &no_helper] {
        rig.install(&[allowance("allow").uses(3)]);
        let a = sandbox(1);
        let decision = rig
            .sign(a, rig.inputs(&Rig::line(), "A", rig.withdrawal()))
            .await;
        assert_eq!(denied(&decision), DenyReason::PromptUnavailable);
        assert!(rig.started().is_empty(), "no helper starts");
        assert_eq!(rig.ledger.uses("allow"), 0, "nothing is spent");
        let rows: Vec<Row> = rig.rows().into_iter().map(|(_, row)| row).collect();
        outcomes.push((decision.verdict, rows));
    }
    assert_eq!(outcomes[0], outcomes[1]);
}

// ============================================================================
// gortyn/7.3 (P7-16, P7-17) — the ordered selection and the fallback inside
// one ask: Touch ID's puppet in the rig's directory, the YubiKey's in `yk/`,
// so each factor's helper is driven on its own
// ============================================================================

/// The YubiKey kind's puppet: its control files under `yk/`.
struct Yk {
    dir: PathBuf,
}

impl Yk {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn started(&self) -> Vec<String> {
        std::fs::read_to_string(self.file("started"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn ready_line(&self, line: &str) {
        std::fs::write(self.file("ready-line"), line).unwrap();
    }

    fn hold_ready(&self) {
        std::fs::write(self.file("hold-ready"), "").unwrap();
    }

    async fn nth_started(&self, rig: &Rig, n: usize) -> String {
        rig.until(&format!("YubiKey helper {n} to start"), || {
            self.started().len() >= n
        })
        .await;
        self.started()[n - 1].clone()
    }

    /// A PIN and a touch: the token's key signs exactly what helper `pid` was
    /// asked.
    async fn approve(&self, rig: &Rig, pid: &str) {
        self.approve_as(rig, pid, &token_key()).await;
    }

    /// `key` signs exactly what helper `pid` was asked.
    async fn approve_as(&self, rig: &Rig, pid: &str, key: &SigningKey) {
        let path = self.file(&format!("req.{pid}"));
        rig.until(&format!("a request from YubiKey helper {pid}"), || {
            path.exists()
        })
        .await;
        let request =
            crate::approval::decode_lower_hex(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let signature: Signature = key.sign(&request);
        let tmp = self.file(&format!(".answer.{pid}"));
        std::fs::write(
            &tmp,
            format!("ok {}\n", encode_lower_hex(&signature.to_bytes())),
        )
        .unwrap();
        std::fs::rename(tmp, self.file(&format!("answer.{pid}"))).unwrap();
    }
}

/// A rig with BOTH kinds enrolled and served, each by its own puppet, under
/// `prefer` and `selection`.
fn two_kinds(prefer: Option<FactorKind>, selection: Selection) -> (Arc<Rig>, Yk) {
    let mut rig = Rig::build(
        EnforcePosture::On,
        30,
        Duration::from_millis(200),
        Helper::Puppet,
    );
    let yk = Yk {
        dir: rig.file("yk"),
    };
    std::fs::create_dir(&yk.dir).unwrap();
    enroll_token_key(&rig.file("factors"), &token_key());
    let helper = rig.file("proxenos-factor");
    std::fs::write(&helper, puppet(&yk.dir)).unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
    rig.approvals = Arc::new(
        Approvals::scaled(
            30,
            None,
            rig.file("factors"),
            rustix::process::geteuid().as_raw(),
            Duration::from_millis(200),
        )
        .with_factors(
            Helpers::of([
                (
                    FactorKind::MacosSecureEnclave,
                    rig.file("proxenos-approval"),
                ),
                (FactorKind::YubikeyPiv, helper),
            ]),
            prefer,
        )
        .with_selection(selection),
    );
    (Arc::new(rig), yk)
}

/// The enrolled fingerprint of `kind`'s factor in the rig.
fn fingerprint(rig: &Rig, kind: FactorKind) -> String {
    crate::approval::enrollment::read_enrolled(
        &rig.file("factors"),
        rustix::process::geteuid().as_raw(),
    )
    .factors
    .into_iter()
    .find(|e| e.factor.kind == kind)
    .unwrap()
    .factor
    .public_key
    .fingerprint()
}

/// Q1: the skipped factor's WARN is pinned through a THREAD-LOCAL subscriber
/// writing to a file (the `grants/install.rs` pattern — never global). The
/// tables run on tokio's current-thread runtime, so the ask's task, and the
/// WARN it emits, run on the subscribed thread.
fn capture_warnings() -> (tempfile::NamedTempFile, tracing::subscriber::DefaultGuard) {
    let log = tempfile::NamedTempFile::new().unwrap();
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .with_writer(log.reopen().unwrap())
            .finish(),
    );
    (log, guard)
}

/// Each "skipped before ready" WARN line in `log`.
fn skipped(log: &tempfile::NamedTempFile) -> Vec<String> {
    std::fs::read_to_string(log.path())
        .unwrap()
        .lines()
        .filter(|l| l.contains("failed before ready; asking with the next"))
        .map(str::to_owned)
        .collect()
}

/// P7-16's order, as a table over the pure function: `prefer` first, then
/// native first, and the input's (file-name) order within a kind.
#[test]
fn the_order_is_preferred_then_native_then_file_name() {
    use FactorKind::{MacosSecureEnclave as Se, YubikeyPiv as Yk};
    let set = [
        (Yk, "yubikey_piv-1-9c.json"),
        (Se, "a-touch-id.json"),
        (Yk, "yubikey_piv-2-9c.json"),
        (Se, "macos_secure_enclave.json"),
    ];
    let names = |prefer| -> Vec<&str> {
        ordered(&set, prefer, |(kind, _)| *kind)
            .into_iter()
            .map(|(_, name)| *name)
            .collect()
    };
    let native = [
        "a-touch-id.json",
        "macos_secure_enclave.json",
        "yubikey_piv-1-9c.json",
        "yubikey_piv-2-9c.json",
    ];
    assert_eq!(
        names(None),
        native,
        "native first, file names within a kind"
    );
    assert_eq!(
        names(Some(Se)),
        native,
        "preferring the native kind is the default"
    );
    assert_eq!(
        names(Some(Yk)),
        [
            "yubikey_piv-1-9c.json",
            "yubikey_piv-2-9c.json",
            "a-touch-id.json",
            "macos_secure_enclave.json",
        ],
        "prefer_factor moves ONE kind to the front, nothing else moves"
    );
    assert!(ordered(&[] as &[(FactorKind, &str)], Some(Yk), |(k, _)| *k).is_empty());
}

/// P7-17, the first ordering: the first factor fails BEFORE `ready` (Touch ID
/// unreachable: a closed laptop on a dock) and the second answers — inside
/// the one ask, one spend, one sheet; the row names the factor that answered
/// `ready`; the skipped factor is a WARN only; a finite allowance is counted,
/// an unlimited one never.
#[tokio::test]
async fn a_factor_failing_before_ready_falls_back_inside_the_one_ask() {
    for uses in [Some(3), None] {
        let (log, _guard) = capture_warnings();
        let (rig, yk) = two_kinds(None, Selection::Live);
        let record = allowance("allow");
        rig.install(&[match uses {
            Some(n) => record.uses(n),
            None => record,
        }]);
        rig.ready_line("failed biometry_unavailable");
        let (a, line) = (sandbox(1), Rig::line());
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        let pid = yk.nth_started(&rig, 1).await;
        yk.approve(&rig, &pid).await;
        assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign, "{uses:?}");
        let Row::Allowed(row) = rig.row(a) else {
            panic!("{uses:?}")
        };
        assert_eq!(row.factor_kind, "yubikey_piv", "{uses:?}");
        assert_eq!(row.factor_policy, "pin_touch", "{uses:?}");
        assert_eq!(
            row.factor_key_fp,
            fingerprint(&rig, FactorKind::YubikeyPiv),
            "{uses:?}"
        );
        assert_eq!(row.counted, uses.is_some(), "{uses:?}");
        assert_eq!(
            rig.ledger.uses("allow"),
            u32::from(uses.is_some()),
            "one spend"
        );
        assert_eq!(rig.started().len(), 1, "Touch ID tried once");
        assert_eq!(yk.started().len(), 1, "the YubiKey once");
        assert!(rig.sheets().is_empty(), "Touch ID showed nothing");
        assert_eq!(
            std::fs::read_to_string(yk.file("sheets"))
                .unwrap()
                .lines()
                .count(),
            1,
            "one sheet"
        );
        assert_eq!(line.streak().0, 0, "an approval resets the streak");
        let warned = skipped(&log);
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(
            warned[0].contains("WARN")
                && warned[0].contains("macos_secure_enclave")
                && warned[0].contains(&fingerprint(&rig, FactorKind::MacosSecureEnclave))
                && warned[0].contains("biometry_unavailable"),
            "{warned:?}"
        );
    }
}

/// P7-17, the second ordering: the first factor answers `ready`, then fails —
/// no fallback (decision 5: after `ready` the use is spent and the human may be
/// mid-answer). The second helper never starts.
#[tokio::test]
async fn a_factor_failing_after_ready_never_falls_back() {
    let (log, _guard) = capture_warnings();
    let (rig, yk) = two_kinds(None, Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.request(&pid).await;
    rig.answer(&pid, "failed not_matched");
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalFailed);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_kind, "macos_secure_enclave");
    assert_eq!(row.factor_failure.as_deref(), Some("not_matched"));
    assert_eq!(row.counted, Some(true), "spent at ready");
    assert_eq!(rig.ledger.uses("allow"), 1, "one spend");
    assert!(yk.started().is_empty(), "no fallback after ready");
    assert!(skipped(&log).is_empty());
}

/// Every candidate fails before `ready`: ONE exit (one streak advance, H2),
/// nothing spent, the row carries ONLY the last-tried factor's failure and no
/// factor fields; the earlier factor's failure is the WARN.
#[tokio::test]
async fn every_factor_failing_before_ready_is_one_exit_with_the_last_failure() {
    let (log, _guard) = capture_warnings();
    let (rig, yk) = two_kinds(None, Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    rig.ready_line("failed biometry_unavailable");
    yk.ready_line("failed token_absent");
    let (a, line) = (sandbox(1), Rig::line());
    let decision = rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
    assert_eq!(denied(&decision), DenyReason::ApprovalFailed);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_failure.as_deref(), Some("token_absent"));
    assert_eq!(row.factor_kind, "", "no factor answered ready");
    assert_eq!(row.factor_key_fp, "");
    assert_eq!(row.counted, Some(false));
    assert_eq!(rig.ledger.uses("allow"), 0);
    assert_eq!((rig.started().len(), yk.started().len()), (1, 1));
    assert_eq!(
        line.streak(),
        (1, Some(30)),
        "one advance, not one per factor"
    );
    let warned = skipped(&log);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("biometry_unavailable"), "{warned:?}");
}

/// The ONE deadline: it runs from enqueue across every try, and its passing
/// during a later try is `approval_timeout` — not a failure to fall back from,
/// and the earlier try's failure stays a WARN, off the row.
#[tokio::test]
async fn the_deadline_during_a_later_try_times_out_with_no_failure_on_the_row() {
    let (log, _guard) = capture_warnings();
    let (rig, yk) = two_kinds(None, Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    rig.ready_line("failed biometry_unavailable");
    yk.hold_ready();
    let (a, line) = (sandbox(1), Rig::line());
    let decision = rig.sign(a, rig.inputs(&line, "A", rig.withdrawal())).await;
    assert_eq!(denied(&decision), DenyReason::ApprovalTimeout);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_failure, None);
    assert_eq!(row.factor_kind, "");
    assert_eq!(row.counted, Some(false));
    assert_eq!(rig.ledger.uses("allow"), 0);
    assert_eq!(yk.started().len(), 1);
    assert!(
        rig.gone(&yk.started()[0]).await,
        "the held helper is killed"
    );
    assert_eq!(skipped(&log).len(), 1);
}

/// A withdrawal while a later candidate is getting ready ends the ask
/// unspent, and kills that helper.
#[tokio::test]
async fn a_withdrawal_during_a_later_try_ends_the_ask_unspent() {
    let (rig, yk) = two_kinds(None, Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    rig.ready_line("failed biometry_unavailable");
    yk.hold_ready();
    let (a, line) = (sandbox(1), Rig::line());
    let withdraw = rig.withdrawal();
    let ask = rig.spawn(a, rig.inputs(&line, "A", withdraw.clone()));
    let pid = yk.nth_started(&rig, 1).await;
    withdraw.cancel();
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalWithdrawn);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!((row.factor_kind.as_str(), row.factor_failure), ("", None));
    assert_eq!(rig.ledger.uses("allow"), 0);
    assert!(rig.gone(&pid).await, "the helper getting ready is killed");
}

/// `prefer_factor = "yubikey_piv"` (decision 16): the token is tried first;
/// with the token absent before `ready`, the native factor answers (the
/// mac-dev demo's shape).
#[tokio::test]
async fn prefer_factor_tries_the_token_first_and_touch_id_answers_without_it() {
    let (rig, yk) = two_kinds(Some(FactorKind::YubikeyPiv), Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    yk.ready_line("failed token_absent");
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    assert_eq!(yk.started().len(), 1, "the token was tried first");
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    let Row::Allowed(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_kind, "macos_secure_enclave");
    assert_eq!(
        row.factor_key_fp,
        fingerprint(&rig, FactorKind::MacosSecureEnclave)
    );
}

/// Native first is NOT file-name order: a Touch ID file named to sort after
/// the token's (format 1 has no file-name rule) still leads when the selection
/// is live. Dark (the production path until the security review): the first
/// file by name, alone — its failure before `ready` ends the ask, no fallback.
#[tokio::test]
async fn native_first_is_not_file_name_order_and_dark_keeps_the_first_file() {
    for selection in [Selection::Live, Selection::Dark] {
        let (rig, yk) = two_kinds(None, selection);
        std::fs::rename(
            rig.file("factors").join("macos_secure_enclave.json"),
            rig.file("factors").join("zz-touch-id.json"),
        )
        .unwrap();
        rig.install(&[allowance("allow").uses(3)]);
        yk.ready_line("failed token_absent");
        let (a, line) = (sandbox(1), Rig::line());
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        match selection {
            Selection::Live => {
                let pid = rig.nth_started(1).await;
                rig.approve(&pid).await;
                assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
                assert!(yk.started().is_empty(), "Touch ID led and answered");
            }
            Selection::Dark => {
                assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalFailed);
                let Row::Denied(row) = rig.row(a) else {
                    panic!()
                };
                assert_eq!(row.factor_failure.as_deref(), Some("token_absent"));
                assert_eq!(yk.started().len(), 1, "the first file, by name");
                assert!(rig.started().is_empty(), "dark: no fallback");
            }
        }
    }
}

/// The trap: the candidates are fixed from the ONE enrollment read at the
/// ask's start. A factor enrolled while the ask is under way is never tried.
#[tokio::test]
async fn a_factor_enrolled_mid_ask_is_never_a_candidate() {
    let (rig, yk) = two_kinds(None, Selection::Live);
    let token_file = std::fs::read_dir(rig.file("factors"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("yubikey_piv-")
        })
        .unwrap();
    let held = rig.file("token-file-held-back");
    std::fs::rename(&token_file, &held).unwrap();
    rig.install(&[allowance("allow").uses(3)]);
    rig.hold_ready();
    rig.ready_line("failed biometry_unavailable");
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    std::fs::rename(&held, &token_file).unwrap();
    rig.go(&pid);
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalFailed);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_failure.as_deref(), Some("biometry_unavailable"));
    assert!(yk.started().is_empty(), "the late file was never read");
}

/// Review F12: `prefer_factor` names a KNOWN kind whose helper may not exist
/// on this seat. The helpers are a platform's own map (`helper_file_name_on`),
/// and BOTH unix maps run on every lane, so the Mac lane proves the
/// no-helper case too: on Linux's map Touch ID has no helper, so its file is
/// dropped by the read and the preferred kind never leads — the token
/// answers; on macOS's map both kinds are served, and the preference leads.
/// `Platform::CURRENT`, the map the daemon actually uses, is pinned to this
/// lane's, one of the two.
#[tokio::test]
async fn a_preferred_kind_leads_only_where_its_platform_serves_it() {
    use crate::approval::runner::{Platform, helper_file_name_on};
    // The daemon resolves its helpers by `Platform::CURRENT`: pin it to this
    // lane's map, one of the two the table runs (a Mac resolving as Linux, or
    // the reverse, turns this red).
    let lane = if cfg!(target_os = "macos") {
        Platform::Macos
    } else {
        Platform::Linux
    };
    assert_eq!(Platform::CURRENT, lane);
    for (platform, want) in [
        (Platform::Linux, FactorKind::YubikeyPiv),
        (Platform::Macos, FactorKind::MacosSecureEnclave),
    ] {
        let mut rig = Rig::build(
            EnforcePosture::On,
            30,
            Duration::from_millis(200),
            Helper::None,
        );
        let control = rig.file("control");
        std::fs::create_dir(&control).unwrap();
        enroll_token_key(&rig.file("factors"), &token_key());
        let helpers = Helpers::of(
            [FactorKind::MacosSecureEnclave, FactorKind::YubikeyPiv]
                .into_iter()
                .filter_map(|kind| {
                    let path = rig.file(helper_file_name_on(kind, platform)?);
                    std::fs::write(&path, puppet(&control)).unwrap();
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
                        .unwrap();
                    Some((kind, path))
                }),
        );
        rig.approvals = Arc::new(
            Approvals::scaled(
                30,
                None,
                rig.file("factors"),
                rustix::process::geteuid().as_raw(),
                Duration::from_millis(200),
            )
            .with_factors(helpers, Some(FactorKind::MacosSecureEnclave))
            .with_selection(Selection::Live),
        );
        let rig = Arc::new(rig);
        let yk = Yk { dir: control };
        rig.install(&[allowance("allow").uses(3)]);
        let (a, line) = (sandbox(1), Rig::line());
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        let pid = yk.nth_started(&rig, 1).await;
        match want {
            FactorKind::MacosSecureEnclave => yk.approve_as(&rig, &pid, &rig.key).await,
            FactorKind::YubikeyPiv => yk.approve(&rig, &pid).await,
        }
        assert_eq!(
            ask.await.unwrap().verdict,
            SigningVerdict::Sign,
            "{platform:?}"
        );
        let Row::Allowed(row) = rig.row(a) else {
            panic!("{platform:?}")
        };
        assert_eq!(row.factor_kind, want.as_str(), "{platform:?}");
        assert_eq!(yk.started().len(), 1, "{platform:?}: one try");
    }
}

/// G6's second token at one seat: gortyn/7.0's recorded 5.7.1 key, spliced
/// to its own key (so the fingerprint says which token answered), in the file
/// that sorts BEFORE the rig's 39070350 token. Its file name.
fn enroll_first_token(rig: &Rig) -> String {
    use crate::approval::enrollment::tests::{splice_hex, token_571, v2_name, v2_value};
    let mut scalar = [0u8; 32];
    scalar[0] = 0x21;
    scalar[31] = 0x0d;
    let first_key = SigningKey::from_slice(&scalar).unwrap();
    let mut token = token_571();
    let key_hex = encode_lower_hex(first_key.verifying_key().to_encoded_point(false).as_bytes());
    token.leaf_hex = splice_hex(&token.leaf_hex, &token.key_hex, &key_hex);
    token.key_hex = key_hex;
    let first = v2_name(token.serial, "9c");
    let path = rig.file("factors").join(&first);
    std::fs::write(&path, v2_value(&token).to_string()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(first, "yubikey_piv-31781758-9c.json");
    first
}

/// gortyn/7.0's G6 shape (two keys of ONE kind at one seat): file-name order
/// within the kind — `yubikey_piv-31781758-9c.json` sorts before
/// `…-39070350-9c.json` — and the first key absent before `ready` hands the
/// ask to the second, nothing spent; the row names the key that answered.
#[tokio::test]
async fn two_tokens_of_one_kind_go_in_file_name_order_and_the_second_answers() {
    let (rig, yk) = two_kinds(Some(FactorKind::YubikeyPiv), Selection::Live);
    let first = enroll_first_token(&rig);
    rig.install(&[allowance("allow").uses(3)]);
    std::fs::write(
        yk.file(&format!("ready-line.{first}")),
        "failed token_absent",
    )
    .unwrap();
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = yk.nth_started(&rig, 2).await;
    yk.approve(&rig, &pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    let Row::Allowed(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_kind, "yubikey_piv");
    let second = crate::approval::enrollment::read_enrolled(
        &rig.file("factors"),
        rustix::process::geteuid().as_raw(),
    )
    .factors
    .into_iter()
    .find(|e| e.path.ends_with("yubikey_piv-39070350-9c.json"))
    .unwrap();
    assert_eq!(
        row.factor_key_fp,
        second.factor.public_key.fingerprint(),
        "the 39070350 file's key, not the absent first token's"
    );
    assert_eq!(rig.ledger.uses("allow"), 1);
    assert!(rig.started().is_empty(), "Touch ID never needed");
}

// ============================================================================
// gortyn/7 secreview S11, S12, S23 (V8's test gaps) — the rules above, each
// pinned where the review found it undiscriminated
// ============================================================================

/// S11: the answer is verified against the key of the factor that answered
/// `ready`, never against whichever enrolled key fits. Each kind in turn
/// answers `ready`, and the "human" signs exactly the request asked — with
/// the OTHER enrolled factor's key (a helper signing on the wrong token): no
/// approval, `signature_invalid`, the use spent at `ready`, and the row names
/// the factor that answered `ready`.
#[tokio::test]
async fn a_signature_by_another_enrolled_factors_key_is_signature_invalid() {
    for answering in [FactorKind::MacosSecureEnclave, FactorKind::YubikeyPiv] {
        let (rig, yk) = two_kinds(Some(answering), Selection::Live);
        rig.install(&[allowance("allow").uses(3)]);
        let (a, line) = (sandbox(1), Rig::line());
        let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
        // `rig.key` is Touch ID's in this (one-factor) build.
        let started = match answering {
            FactorKind::MacosSecureEnclave => {
                let pid = rig.nth_started(1).await;
                let request = rig.request(&pid).await;
                let signature: Signature = token_key().sign(&request);
                rig.answer(
                    &pid,
                    &format!("ok {}", encode_lower_hex(&signature.to_bytes())),
                );
                (1, 0)
            }
            FactorKind::YubikeyPiv => {
                let pid = yk.nth_started(&rig, 1).await;
                yk.approve_as(&rig, &pid, &rig.key).await;
                (0, 1)
            }
        };
        assert_eq!(
            denied(&ask.await.unwrap()),
            DenyReason::ApprovalFailed,
            "{answering:?}"
        );
        let Row::Denied(row) = rig.row(a) else {
            panic!("{answering:?}")
        };
        assert_eq!(
            row.factor_failure.as_deref(),
            Some("signature_invalid"),
            "{answering:?}"
        );
        assert_eq!(row.factor_kind, answering.as_str());
        assert_eq!(row.factor_key_fp, fingerprint(&rig, answering));
        assert_eq!(row.counted, Some(true), "{answering:?}: spent at ready");
        assert_eq!(rig.ledger.uses("allow"), 1, "{answering:?}");
        assert_eq!(
            (rig.started().len(), yk.started().len()),
            started,
            "{answering:?}: one try, no fallback after ready"
        );
    }
}

/// S12: ONE deadline across every try (P7-17), with the first factor failing
/// LATE — at 0.6 of the timeout `T` — so a try that took a fresh deadline
/// would end at 1.6 T at the earliest; the one deadline ends it at T. The
/// bound is the midpoint, 1.3 T. `later_readies`: the second factor holds
/// before `ready` (a fresh READINESS deadline would show), or answers `ready`
/// and its sheet goes unanswered (a fresh ANSWER deadline would show, and the
/// use is spent).
async fn the_one_deadline_holds_when_the_first_factor_fails_late(later_readies: bool) {
    let (rig, yk) = two_kinds(None, Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    rig.ready_line("failed biometry_unavailable");
    rig.hold_ready();
    if !later_readies {
        yk.hold_ready();
    }
    let timeout = rig.approvals.timeout();
    let (a, line) = (sandbox(1), Rig::line());
    let start = tokio::time::Instant::now();
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    tokio::time::sleep_until(start + timeout * 3 / 5).await;
    rig.go(&pid);
    assert_eq!(denied(&ask.await.unwrap()), DenyReason::ApprovalTimeout);
    let Row::Denied(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(yk.started().len(), 1, "the later try ran");
    let waited = Duration::from_millis(row.approval_wait_ms.unwrap());
    assert!(
        waited < timeout * 13 / 10,
        "the ask waited {waited:?} on a {timeout:?} timeout: a try took a fresh deadline"
    );
    assert_eq!(row.counted, Some(later_readies), "spent only at ready");
    assert_eq!(row.factor_failure, None);
}

#[tokio::test]
async fn the_one_deadline_holds_through_a_later_readiness() {
    the_one_deadline_holds_when_the_first_factor_fails_late(false).await;
}

#[tokio::test]
async fn the_one_deadline_holds_through_a_later_sheet() {
    the_one_deadline_holds_when_the_first_factor_fails_late(true).await;
}

/// V8/U1, the rule as built: a helper that dies before `ready` (killed after
/// its version line: EOF, `helper_unavailable`) is a `Readiness::Failed` like
/// any other, so the next factor is tried (P7-17: the next only after
/// `Failed`) and its failure is the WARN.
#[tokio::test]
async fn a_helper_dying_before_ready_falls_back_like_any_failure() {
    let (log, _guard) = capture_warnings();
    let (rig, yk) = two_kinds(None, Selection::Live);
    rig.install(&[allowance("allow").uses(3)]);
    rig.crash_before_ready();
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = yk.nth_started(&rig, 1).await;
    yk.approve(&rig, &pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    let Row::Allowed(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_kind, "yubikey_piv");
    assert_eq!(rig.started().len(), 1, "Touch ID tried once");
    let warned = skipped(&log);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(
        warned[0].contains("macos_secure_enclave") && warned[0].contains("helper_unavailable"),
        "{warned:?}"
    );
}

/// V8/U4: the tries run to the end of the candidates, not a fixed count. G6's
/// shape with BOTH tokens absent before `ready`: two consecutive failures
/// (each a WARN) hand the ask to the third factor, Touch ID, which answers.
#[tokio::test]
async fn two_failures_before_ready_hand_the_ask_to_the_third_factor() {
    let (log, _guard) = capture_warnings();
    let (rig, yk) = two_kinds(Some(FactorKind::YubikeyPiv), Selection::Live);
    let first = enroll_first_token(&rig);
    let second = "yubikey_piv-39070350-9c.json";
    assert!(rig.file("factors").join(second).is_file());
    for name in [first.as_str(), second] {
        std::fs::write(
            yk.file(&format!("ready-line.{name}")),
            "failed token_absent",
        )
        .unwrap();
    }
    rig.install(&[allowance("allow").uses(3)]);
    let (a, line) = (sandbox(1), Rig::line());
    let ask = rig.spawn(a, rig.inputs(&line, "A", rig.withdrawal()));
    let pid = rig.nth_started(1).await;
    rig.approve(&pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
    let Row::Allowed(row) = rig.row(a) else {
        panic!()
    };
    assert_eq!(row.factor_kind, "macos_secure_enclave");
    assert_eq!(yk.started().len(), 2, "both tokens tried, in order");
    assert_eq!(rig.started().len(), 1);
    assert_eq!(rig.ledger.uses("allow"), 1, "one spend");
    let warned = skipped(&log);
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert!(
        warned.iter().all(|w| w.contains("token_absent")),
        "{warned:?}"
    );
}

/// Decision 10: the production path is DARK until the security review clears
/// — `Approvals::new` takes [`SELECTION`], and it is `Dark`. gortyn/7.5 flips
/// the constant, and this pin with it.
#[test]
fn the_production_selection_is_dark_until_the_review() {
    assert_eq!(SELECTION, Selection::Dark);
    let approvals = Approvals::new(
        &crate::approval::Settings {
            timeout_secs: 30,
            prefer_factor: Some(FactorKind::YubikeyPiv),
        },
        Helpers::default(),
        Path::new("/state"),
        501,
    );
    assert_eq!(approvals.selection, Selection::Dark);
    assert_eq!(approvals.prefer_factor, Some(FactorKind::YubikeyPiv));
}

// ============================================================================
// gortyn/7 secreview S10 — an enrollment refused after startup is logged, once
// ============================================================================

/// The per-ask read logs a refusal when it first appears, and again only
/// when the refusal changes (here, its reason): never at every read, since
/// the read runs per sign and per identities request. The WARN names the
/// entry and the reason's string, never the file's bytes.
#[tokio::test]
async fn a_refusal_after_startup_warns_once_and_again_only_when_it_changes() {
    let (log, _guard) = capture_warnings();
    let state = tempfile::tempdir().unwrap();
    let factors = state.path().join("factors");
    std::fs::create_dir(&factors).unwrap();
    std::fs::set_permissions(&factors, std::fs::Permissions::from_mode(0o700)).unwrap();
    let approvals = Approvals::scaled(
        30,
        Some(state.path().join("helper")),
        factors.clone(),
        rustix::process::geteuid().as_raw(),
        Duration::from_millis(1),
    );
    let warnings = || -> Vec<String> {
        std::fs::read_to_string(log.path())
            .unwrap()
            .lines()
            .filter(|l| l.contains("approval enrollment entry is not usable"))
            .map(str::to_owned)
            .collect()
    };

    assert!(!approvals.can_ask(AgentApproval::Prompt).await);
    assert!(warnings().is_empty(), "nothing refused, nothing logged");

    // Enrolled after startup, and refused by the read.
    let late = factors.join("late.json");
    std::fs::write(&late, "{\"format\": 1, \"secret\": \"never logged\"").unwrap();
    std::fs::set_permissions(&late, std::fs::Permissions::from_mode(0o600)).unwrap();
    for _ in 0..3 {
        assert!(!approvals.can_ask(AgentApproval::Prompt).await);
    }
    let lines = warnings();
    assert_eq!(lines.len(), 1, "one WARN across three reads: {lines:?}");
    assert!(lines[0].contains("late.json"), "{lines:?}");
    assert!(lines[0].contains("reason=\"malformed\""), "{lines:?}");
    assert!(!lines[0].contains("never logged"), "no file bytes: {lines:?}");

    // The same entry, refused for another reason: logged once more.
    std::fs::set_permissions(&late, std::fs::Permissions::from_mode(0o644)).unwrap();
    for _ in 0..2 {
        assert!(!approvals.can_ask(AgentApproval::Prompt).await);
    }
    let lines = warnings();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].contains("reason=\"wrong_mode\""), "{lines:?}");
}

// ============================================================================
// gortyn/7 Astra A1 (operator ruling C, 2026-10-16) — the hard-core-limit-0
// warning at the first ask that finds a YubiKey, once per process with the
// startup line's
// ============================================================================

/// A rig at `posture` whose only factor kind is the YubiKey's, served by the
/// rig's puppet, read from `state`'s factors directory — the one
/// `log_startup` reads — so a test runs the startup line and the asks over
/// one enrollment. Nothing is enrolled until the test writes the token's file
/// (its key is the one `Yk::approve` signs with). The factors directory, and
/// the helpers the startup line is handed.
fn yubikey_rig(state: &Path, posture: EnforcePosture) -> (Arc<Rig>, Yk, PathBuf, Helpers) {
    let mut rig = Rig::build(
        posture,
        30,
        Duration::from_millis(200),
        Helper::Puppet,
    );
    let factors = crate::approval::enrollment::factors_dir(state);
    std::fs::create_dir_all(&factors).unwrap();
    std::fs::set_permissions(&factors, std::fs::Permissions::from_mode(0o700)).unwrap();
    let helpers = Helpers::only(FactorKind::YubikeyPiv, rig.file("proxenos-approval"));
    rig.approvals = Arc::new(
        Approvals::scaled(
            30,
            None,
            factors.clone(),
            rustix::process::geteuid().as_raw(),
            Duration::from_millis(200),
        )
        .with_factors(helpers.clone(), None),
    );
    let yk = Yk {
        dir: rig.dir.path().to_path_buf(),
    };
    (Arc::new(rig), yk, factors, helpers)
}

/// The startup line, at `on`, over `state` with `helpers`.
fn startup(state: &Path, helpers: &Helpers) {
    crate::approval::log_startup(
        &crate::approval::Settings {
            timeout_secs: 30,
            prefer_factor: None,
        },
        state,
        helpers,
        EnforcePosture::On,
    );
}

/// The `n`-th ask of the test, by sandbox 1 on `line`, approved with the
/// token's key: a real ask through the YubiKey's helper, signed.
async fn approved_ask(rig: &Arc<Rig>, yk: &Yk, line: &Arc<SandboxLine>, n: usize) {
    let ask = rig.spawn(sandbox(1), rig.inputs(line, "A", rig.withdrawal()));
    let pid = rig.nth_started(n).await;
    yk.approve(rig, &pid).await;
    assert_eq!(ask.await.unwrap().verdict, SigningVerdict::Sign);
}

/// Each logged hard-core-limit-0 line in `log`, each asserted to be `WARN`
/// and the approved text once.
fn hard_0_lines(log: &tempfile::NamedTempFile) -> usize {
    let text = std::fs::read_to_string(log.path()).unwrap();
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains(crate::approval::HARD_CORE_LIMIT_0))
        .collect();
    for line in &lines {
        assert_eq!(
            line.trim(),
            format!("WARN {}", crate::approval::HARD_CORE_LIMIT_0),
            "at WARN, the approved text once"
        );
    }
    lines.len()
}

/// This process's hard core limit to 0: each caller runs alone in its process
/// (`declines_outside_nextest`, first in each test).
fn hard_core_limit_0() {
    use rustix::process::{Resource, Rlimit, setrlimit};
    setrlimit(
        Resource::Core,
        Rlimit {
            current: Some(0),
            maximum: Some(0),
        },
    )
    .expect("lowering the core limit to 0");
}

/// What a due warning logs here: once on Linux, never elsewhere (both sites
/// are `cfg(target_os = "linux")`).
const ONCE_ON_LINUX: usize = if cfg!(target_os = "linux") { 1 } else { 0 };

/// Order (1): a YubiKey enrolled before startup at a hard core limit of 0 —
/// the startup line warns (on Linux), and no ask after it does: the two
/// sites share one latch, so the process warns once.
#[tokio::test]
async fn after_the_startup_warning_no_ask_warns_at_a_hard_core_limit_of_0() {
    if crate::approval::declines_outside_nextest() {
        return;
    }
    hard_core_limit_0();
    let state = tempfile::tempdir().unwrap();
    let (rig, yk, factors, helpers) = yubikey_rig(state.path(), EnforcePosture::On);
    enroll_token_key(&factors, &token_key());
    let (log, _guard) = capture_warnings();
    startup(state.path(), &helpers);
    assert_eq!(hard_0_lines(&log), ONCE_ON_LINUX, "the startup line warned");
    rig.install(&[allowance("allow").uses(3)]);
    let line = Rig::line();
    approved_ask(&rig, &yk, &line, 1).await;
    approved_ask(&rig, &yk, &line, 2).await;
    assert_eq!(hard_0_lines(&log), ONCE_ON_LINUX, "no ask warned again");
}

/// Order (2), the primary flow: startup at a hard core limit of 0 with
/// nothing enrolled is silent; a YubiKey enrolled after it; the first ask
/// that finds it warns once, as `WARN` and the approved text (on Linux); the
/// second ask does not.
#[tokio::test]
async fn after_a_silent_startup_the_first_ask_to_find_a_yubikey_warns_once() {
    if crate::approval::declines_outside_nextest() {
        return;
    }
    hard_core_limit_0();
    let state = tempfile::tempdir().unwrap();
    let (rig, yk, factors, helpers) = yubikey_rig(state.path(), EnforcePosture::On);
    let (log, _guard) = capture_warnings();
    startup(state.path(), &helpers);
    assert_eq!(hard_0_lines(&log), 0, "nothing enrolled at startup: silent");
    enroll_token_key(&factors, &token_key());
    rig.install(&[allowance("allow").uses(3)]);
    let line = Rig::line();
    approved_ask(&rig, &yk, &line, 1).await;
    assert_eq!(hard_0_lines(&log), ONCE_ON_LINUX, "the first ask warned");
    approved_ask(&rig, &yk, &line, 2).await;
    assert_eq!(hard_0_lines(&log), ONCE_ON_LINUX, "the second ask did not");
}

/// At a nonzero hard core limit an ask that finds the YubiKey is silent, and
/// spends nothing: once the limit is 0, the next ask warns (on Linux). A
/// runner already at a hard 0 cannot run it and says so.
#[tokio::test]
async fn an_ask_at_a_nonzero_hard_core_limit_is_silent_and_leaves_the_warning_due() {
    use rustix::process::{Resource, getrlimit};
    if crate::approval::declines_outside_nextest() {
        return;
    }
    if getrlimit(Resource::Core).maximum == Some(0) {
        println!("SKIP: this runner's hard core limit is already 0");
        return;
    }
    let state = tempfile::tempdir().unwrap();
    let (rig, yk, factors, helpers) = yubikey_rig(state.path(), EnforcePosture::On);
    enroll_token_key(&factors, &token_key());
    let (log, _guard) = capture_warnings();
    startup(state.path(), &helpers);
    rig.install(&[allowance("allow").uses(3)]);
    let line = Rig::line();
    approved_ask(&rig, &yk, &line, 1).await;
    assert_eq!(hard_0_lines(&log), 0, "a nonzero hard limit: silent");
    hard_core_limit_0();
    approved_ask(&rig, &yk, &line, 2).await;
    assert_eq!(
        hard_0_lines(&log),
        ONCE_ON_LINUX,
        "the silent ask left the process's one warning unspent"
    );
}

/// Silent where no PIN prompt can run, and the latch left unspent (the
/// narrowed review's F2): at a hard core limit of 0 with the token enrolled
/// and its helper served, an identities read at `on` (`Approvals::can_ask`,
/// the read behind the door's pointer) logs nothing, nor does `audit`'s
/// would-be ask — judged as `on` would judge it, signed with no helper —
/// though each reads the enrollment an ask reads. The next ask at `on` then
/// warns (on Linux): neither spent the process's one warning. The read runs
/// first, so a warning moved into `Approvals::enrolled` fails there, and one
/// moved above `decide`'s advisory arm fails at the would-be ask.
#[tokio::test]
async fn an_audit_ask_and_an_identities_read_at_a_hard_core_limit_of_0_are_silent() {
    if crate::approval::declines_outside_nextest() {
        return;
    }
    hard_core_limit_0();
    let (log, _guard) = capture_warnings();

    let state = tempfile::tempdir().unwrap();
    let (rig, yk, factors, _) = yubikey_rig(state.path(), EnforcePosture::On);
    enroll_token_key(&factors, &token_key());
    assert!(
        rig.approvals.can_ask(AgentApproval::Prompt).await,
        "the read finds the served token"
    );
    assert_eq!(hard_0_lines(&log), 0, "an identities read: silent");

    let audit_state = tempfile::tempdir().unwrap();
    let (audit, _, audit_factors, _) = yubikey_rig(audit_state.path(), EnforcePosture::Audit);
    enroll_token_key(&audit_factors, &token_key());
    audit.install(&[allowance("allow").uses(3)]);
    let decision = audit
        .sign(sandbox(1), audit.inputs(&Rig::line(), "A", audit.withdrawal()))
        .await;
    assert_eq!(decision.verdict, SigningVerdict::Sign);
    assert!(
        matches!(
            audit.row(sandbox(1)),
            Row::Allowed(ref row) if row.advisory && row.human_in_loop == Some(true)
        ),
        "the would-be ask's advisory allow: {:?}",
        audit.row(sandbox(1))
    );
    assert!(audit.started().is_empty(), "audit ran no helper");
    assert_eq!(hard_0_lines(&log), 0, "audit's would-be ask: silent");

    rig.install(&[allowance("allow").uses(3)]);
    approved_ask(&rig, &yk, &Rig::line(), 1).await;
    assert_eq!(
        hard_0_lines(&log),
        ONCE_ON_LINUX,
        "neither the read nor the would-be ask spent the warning"
    );
}
