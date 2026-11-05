// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-7 against the recorded exchanges: the pass (7.0's G1 vector, end to
//! end), the re-issue after a measured touch-window expiry, and every
//! failure, each at its place in the readiness order or after `ready`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use p256::ecdsa::signature::hazmat::PrehashVerifier as _;
use p256::ecdsa::{Signature, VerifyingKey};

use super::*;
use crate::protocol::{hex, unhex};
use crate::rig::{
    Clock, FakeDesktop, G1_DIGEST, ReplayCard, ReplayCards, Sent, Step, recorded_one,
};

/// 7.0's G1 request (`docs/prds/gortyn/results/transcripts/M7.0-g1-vector.txt`).
const G1_REQUEST: &str = "70726f78656e6f732d617070726f76616c2d76310000000000000000087373682d7369676e000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f4ee6f8515170e090669387ae3f7fd9f109a47ba2be609bb7225ad7e5759d6ff3";
/// Its low-S r‖s, as 7.1 pinned it.
const G1_SIGNATURE: &str = "9a99c24febac6fa4a9047422d4ddf37d7c719f60f75697909e60e9ed0b55163548e9e5be86fca86e083719833d5ff91861a0650fc78f59d07f349ebca18cfaf5";
const PUBLIC_KEY: &str = "0433ce403c1e60c661e234ac8925785cd65b3a7a2df9abbbc2fa586314c5f6107af33c58b180a1685ed856a92466b8395d07113dee8cfd4ad49483522412214be2";
const SHEET: &str = "sign in to seat ab12…cd as \"git\" for sandbox \"demo\" (recipe claude-code #3f9a1c2d…) with key SHA256:abcdefgh — one signature; this ask uses one use of allowance \"a1\"";
const PIN: &[u8] = b"271828";

struct Rig {
    _dir: tempfile::TempDir,
    factor_file: PathBuf,
    clock: Clock,
}

impl Rig {
    fn new() -> Self {
        Self::with_file(&factor_json(39_070_350, PUBLIC_KEY))
    }

    fn with_file(json: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let factor_file = dir.path().join("yubikey_piv-39070350-9c.json");
        std::fs::write(&factor_file, json).unwrap();
        // The daemon's mode, as `enroll` writes it.
        #[cfg(unix)]
        std::fs::set_permissions(
            &factor_file,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        )
        .unwrap();
        Self {
            _dir: dir,
            factor_file,
            clock: Clock::new(),
        }
    }

    /// The token, scripted from SELECT on.
    fn card(&self, steps: Vec<Step>) -> (ReplayCard, Rc<RefCell<Sent>>) {
        ReplayCard::new(steps, &self.clock)
    }

    /// Run one ask; return the lines written.
    fn run(
        &self,
        establish: impl FnOnce() -> Result<ReplayCards, CardError>,
        desktop: &mut FakeDesktop,
        stdin: &str,
    ) -> Vec<String> {
        let mut out = Vec::new();
        let clock = self.clock.clone();
        run(
            &self.factor_file,
            establish,
            desktop,
            &mut stdin.as_bytes(),
            &mut out,
            move || clock.now(),
        );
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn factor_json(serial: u32, public_key: &str) -> String {
    format!(
        r#"{{"format": 2, "factor_kind": "yubikey_piv", "policy": "pin_touch",
            "public_key_sec1_hex": "{public_key}", "created_at": "2026-10-14T00:00:00Z",
            "yubikey_piv": {{"serial": {serial}, "slot": "9c", "firmware": "5.8.0",
                             "attestation_der_hex": "30", "attestation_issuer_der_hex": "30"}}}}"#
    )
}

fn stdin() -> String {
    format!("{G1_REQUEST}\n{SHEET}\n")
}

/// SELECT, GET SERIAL, the 9c key and the PIN counter: readiness 1–6 passing.
fn ready_steps() -> Vec<Step> {
    vec![
        recorded_one("select_piv"),
        recorded_one("get_serial_39070350"),
        recorded_one("select_piv"),
        recorded_one("get_metadata_9c_39070350"),
        recorded_one("get_metadata_80_3_of_3"),
    ]
}

fn with(mut steps: Vec<Step>, more: impl IntoIterator<Item = Step>) -> Vec<Step> {
    steps.extend(more);
    steps
}

fn ok(card: ReplayCard) -> impl FnOnce() -> Result<ReplayCards, CardError> {
    move || Ok(ReplayCards::one(card))
}

fn verify_with(pin: &[u8]) -> Vec<u8> {
    crate::apdu::verify(pin).unwrap().to_vec()
}

#[test]
fn the_g1_vector_signs_end_to_end() {
    let rig = Rig::new();
    let (card, sent) = rig.card(with(
        ready_steps(),
        [
            recorded_one("select_piv"),
            recorded_one("verify_ok"),
            recorded_one("general_authenticate_g1_signed"),
        ],
    ));
    let mut desktop = FakeDesktop::entering(PIN);
    let lines = rig.run(ok(card), &mut desktop, &stdin());
    assert_eq!(
        lines,
        [
            "proxenos-approval/1",
            "ready",
            &format!("ok {G1_SIGNATURE}")
        ]
    );
    // The prompt text is the sheet line; one VERIFY of the entered PIN.
    // Each phase re-selects PIV (the card is shared). Only SELECT + VERIFY +
    // GA run in a transaction: nothing may land between the VERIFY and the
    // signature it authorizes (#643's review).
    assert_eq!(desktop.asked.as_deref(), Some(SHEET));
    // The banner (P7-12) carries the same line, posted just before the prompt.
    assert_eq!(
        desktop.calls,
        [format!("banner {SHEET}"), format!("pin {SHEET}")]
    );
    let sent = sent.borrow();
    assert_eq!(
        sent.instructions(),
        vec![0xa4, 0xf8, 0xa4, 0xf7, 0xf7, 0xa4, 0x20, 0x87]
    );
    assert_eq!(sent.commands[6].0, verify_with(PIN));
    assert_eq!(sent.transactions, 1);
    let in_transaction: Vec<Option<usize>> = sent.commands.iter().map(|(_, t)| *t).collect();
    let (out, one) = (None, Some(1));
    assert_eq!(in_transaction, [out, out, out, out, out, one, one, one]);
    assert_eq!(hex(&Sha256::digest(unhex(G1_REQUEST).unwrap())), G1_DIGEST);
}

#[test]
fn a_touch_window_expiry_is_re_issued_without_a_second_verify() {
    // G2 ran on the slot's key BEFORE G5 regenerated it, over G1's request.
    let metadata = recorded_one("get_metadata_9c_39070350_before_regeneration");
    let (data, _) = crate::apdu::split_status(metadata.resp.as_ref().unwrap()).unwrap();
    let key = crate::apdu::parse_key_metadata(data).unwrap().public_key;
    let rig = Rig::with_file(&factor_json(39_070_350, &hex(&key)));
    let (card, sent) = rig.card(vec![
        recorded_one("select_piv"),
        recorded_one("get_serial_39070350"),
        recorded_one("select_piv"),
        metadata,
        recorded_one("get_metadata_80_3_of_3"),
        recorded_one("select_piv"),
        recorded_one("verify_ok"),
        // 14.48 s, SW 6982 (G2's 15 s loop), then G2's re-issue arm, signed.
        recorded_one("general_authenticate_touch_expired"),
        recorded_one("general_authenticate_reissue_signed"),
    ]);
    let lines = rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin());
    let rs = lines[2].strip_prefix("ok ").expect("signed");
    let signature = Signature::from_slice(&unhex(rs).unwrap()).unwrap();
    assert_eq!(signature.normalize_s(), signature, "low-S");
    VerifyingKey::from_sec1_bytes(&key)
        .unwrap()
        .verify_prehash(&unhex(G1_DIGEST).unwrap(), &signature)
        .unwrap();
    assert_eq!(
        sent.borrow().instructions(),
        vec![0xa4, 0xf8, 0xa4, 0xf7, 0xf7, 0xa4, 0x20, 0x87, 0x87],
        "one VERIFY"
    );
}

#[test]
fn a_6982_sooner_than_the_floor_ends_the_ask_and_the_floor_itself_re_issues() {
    let ga = crate::apdu::general_authenticate(&unhex(G1_DIGEST).unwrap().try_into().unwrap());
    let expired = |took| Step::sw(&ga, "6982", took);
    let just_under = TOUCH_WINDOW_FLOOR - Duration::from_millis(1);

    let rig = Rig::new();
    let (card, _) = rig.card(with(
        ready_steps(),
        [
            recorded_one("select_piv"),
            recorded_one("verify_ok"),
            expired(just_under),
        ],
    ));
    let lines = rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin());
    assert_eq!(lines[2], "failed helper_unavailable");

    let rig = Rig::new();
    let (card, _) = rig.card(with(
        ready_steps(),
        [
            recorded_one("select_piv"),
            recorded_one("verify_ok"),
            expired(TOUCH_WINDOW_FLOOR),
            recorded_one("general_authenticate_g1_signed"),
        ],
    ));
    let lines = rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin());
    assert_eq!(lines[2], format!("ok {G1_SIGNATURE}"));
}

#[test]
fn the_high_s_twin_normalizes_to_the_low_s_vector() {
    let low = Signature::from_slice(&unhex(G1_SIGNATURE).unwrap()).unwrap();
    let (r, s) = low.split_scalars();
    let high = Signature::from_scalars(r, -*s).unwrap();
    assert_ne!(high.normalize_s(), high, "the twin is high-S");
    assert_eq!(hex(&low_s(high.to_der().as_bytes()).unwrap()), G1_SIGNATURE);
    assert_eq!(hex(&low_s(low.to_der().as_bytes()).unwrap()), G1_SIGNATURE);
    assert!(low_s(&[0x30, 0x00]).is_none());
}

/// Every readiness failure, at its place: the token is sent nothing past
/// the step that failed, the desktop is not asked, nothing is read.
#[test]
fn each_readiness_failure_is_its_string_before_ready() {
    let pin_counter = |remaining: &str| {
        Step::sw(
            &crate::apdu::get_metadata(0x80),
            &format!("0101ff05010106020{remaining}9000"),
            Duration::ZERO,
        )
    };
    type Script = Vec<Step>;
    let other_key = || recorded_one("get_metadata_9c_imported");
    // Every verdict an answer gives is confirmed by one more pass, from a
    // fresh SELECT (#643's delta review): the same answer twice.
    let twice = |answer: Step| {
        vec![
            recorded_one("select_piv"),
            recorded_one("get_serial_39070350"),
            recorded_one("select_piv"),
            answer.clone(),
            recorded_one("select_piv"),
            answer,
        ]
    };
    let table: Vec<(&str, Script, &str)> = vec![
        (
            "the slot holds another key",
            twice(other_key()),
            "key_invalidated",
        ),
        (
            "the slot is empty",
            twice(Step::sw(
                &crate::apdu::get_metadata(0x9c),
                "6a88",
                Duration::ZERO,
            )),
            "key_invalidated",
        ),
        (
            "the token does not know GET METADATA",
            vec![
                recorded_one("select_piv"),
                recorded_one("get_serial_39070350"),
                recorded_one("select_piv"),
                Step::sw(&crate::apdu::get_metadata(0x9c), "6d00", Duration::ZERO),
                // An unexpected answer is asked once more, from a fresh SELECT.
                recorded_one("select_piv"),
                Step::sw(&crate::apdu::get_metadata(0x9c), "6d00", Duration::ZERO),
            ],
            "helper_unavailable",
        ),
        (
            // 6a82 was never recorded: it says nothing about the key.
            "the slot answers 6a82",
            vec![
                recorded_one("select_piv"),
                recorded_one("get_serial_39070350"),
                recorded_one("select_piv"),
                Step::sw(&crate::apdu::get_metadata(0x9c), "6a82", Duration::ZERO),
                // An unexpected answer is asked once more, from a fresh SELECT.
                recorded_one("select_piv"),
                Step::sw(&crate::apdu::get_metadata(0x9c), "6a82", Duration::ZERO),
            ],
            "helper_unavailable",
        ),
        (
            // Reset in place is another client acting on the card: busy, as
            // a reset during identification reads (#643's delta review).
            "the token was reset before ready",
            with(
                ready_steps()[..4].to_vec(),
                [Step::error(
                    &crate::apdu::get_metadata(0x80),
                    CardError::Reset,
                )],
            ),
            "token_busy",
        ),
        (
            "the token left before ready",
            with(
                ready_steps()[..4].to_vec(),
                [Step::error(
                    &crate::apdu::get_metadata(0x80),
                    CardError::Removed,
                )],
            ),
            "token_absent",
        ),
        (
            // Another key type now holds 9c (here P-384, `01 14`): GET
            // METADATA answers, with no P-256 point (#644's delta review).
            "the slot holds a key of another algorithm",
            twice(Step::sw(
                &crate::apdu::get_metadata(0x9c),
                "010114020203020301019000",
                Duration::ZERO,
            )),
            "key_invalidated",
        ),
        (
            "the slot answers garbage",
            twice(Step::sw(
                &crate::apdu::get_metadata(0x9c),
                "01019000",
                Duration::ZERO,
            )),
            "helper_unavailable",
        ),
        (
            // No status word: unreadable, retried like any answer PIV
            // would not give, whichever command drew it.
            "the slot's answer is unreadable",
            twice(Step::sw(
                &crate::apdu::get_metadata(0x9c),
                "90",
                Duration::ZERO,
            )),
            "helper_unavailable",
        ),
        (
            "the PIN is blocked",
            with(
                ready_steps()[..4].to_vec(),
                [
                    pin_counter("300"),
                    recorded_one("select_piv"),
                    recorded_one("get_metadata_9c_39070350"),
                    pin_counter("300"),
                ],
            ),
            "pin_blocked",
        ),
        (
            "the PIN counter is unreadable",
            with(
                ready_steps()[..4].to_vec(),
                [
                    Step::sw(&crate::apdu::get_metadata(0x80), "6d00", Duration::ZERO),
                    // Asked once more, from a fresh SELECT.
                    recorded_one("select_piv"),
                    recorded_one("get_metadata_9c_39070350"),
                    Step::sw(&crate::apdu::get_metadata(0x80), "6d00", Duration::ZERO),
                ],
            ),
            "helper_unavailable",
        ),
        (
            "the token left mid-check",
            with(
                ready_steps()[..3].to_vec(),
                [Step::error(
                    &crate::apdu::get_metadata(0x9c),
                    CardError::Other,
                )],
            ),
            "helper_unavailable",
        ),
    ];
    for (name, script, failure) in table {
        let rig = Rig::new();
        let (card, _) = rig.card(script);
        let mut desktop = FakeDesktop::entering(PIN);
        let lines = rig.run(ok(card), &mut desktop, &stdin());
        assert_eq!(
            lines,
            ["proxenos-approval/1", &format!("failed {failure}")],
            "{name}"
        );
        assert!(desktop.asked.is_none(), "{name}");
        assert!(desktop.calls.is_empty(), "no banner before ready: {name}");
    }

    // Another client's applet switch between SELECT and GET METADATA: the
    // first pass draws another applet's answer — unknown, `6a88` (an empty
    // slot's word), or unreadable — and the second (fresh SELECT) the key:
    // ready, and the key is never called invalidated on one answer.
    for raced in ["6d00", "6a88", "90"] {
        let rig = Rig::new();
        let (card, _) = rig.card(vec![
            recorded_one("select_piv"),
            recorded_one("get_serial_39070350"),
            recorded_one("select_piv"),
            Step::sw(&crate::apdu::get_metadata(0x9c), raced, Duration::ZERO),
            recorded_one("select_piv"),
            recorded_one("get_metadata_9c_39070350"),
            recorded_one("get_metadata_80_3_of_3"),
            recorded_one("select_piv"),
            recorded_one("verify_ok"),
            recorded_one("general_authenticate_g1_signed"),
        ]);
        assert_eq!(
            rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin())[1],
            "ready",
            "a raced {raced} pass is asked once more"
        );
    }

    // The two retries left still pass step 6.
    let rig = Rig::new();
    let (card, _) = rig.card(with(
        ready_steps()[..4].to_vec(),
        [
            pin_counter("302"),
            recorded_one("select_piv"),
            recorded_one("verify_ok"),
            recorded_one("general_authenticate_g1_signed"),
        ],
    ));
    assert_eq!(
        rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin())[1],
        "ready"
    );
}

#[test]
fn the_service_and_the_reader_steps_come_first() {
    let rig = Rig::new();
    let mut desktop = FakeDesktop::entering(PIN);
    let lines = rig.run(|| Err(CardError::Unavailable), &mut desktop, "");
    assert_eq!(
        lines,
        ["proxenos-approval/1", "failed smartcard_unavailable"]
    );

    let lines = rig.run(
        || {
            Ok(ReplayCards {
                readers: Ok(vec![]),
            })
        },
        &mut desktop,
        "",
    );
    assert_eq!(lines[1], "failed token_absent");

    let lines = rig.run(
        || {
            Ok(ReplayCards {
                readers: Ok(vec![(
                    c"Yubico YubiKey OTP+FIDO+CCID r".to_owned(),
                    Err(CardError::Busy),
                )]),
            })
        },
        &mut desktop,
        "",
    );
    assert_eq!(lines[1], "failed token_busy");
    assert!(desktop.asked.is_none());
}

#[test]
fn an_unreadable_factor_file_refuses_before_the_service_is_touched() {
    for json in [
        "not json".to_owned(),
        factor_json(39_070_350, PUBLIC_KEY).replace("pin_touch", "pin"),
        factor_json(39_070_350, PUBLIC_KEY).replace(r#""9c""#, r#""9a""#),
        factor_json(39_070_350, PUBLIC_KEY).replace(r#""format": 2"#, r#""format": 1"#),
        factor_json(39_070_350, &PUBLIC_KEY[..128]),
        factor_json(39_070_350, PUBLIC_KEY).replace(r#""policy""#, r#""extra": 1, "policy""#),
    ] {
        let rig = Rig::with_file(&json);
        let lines = rig.run(
            || panic!("the service is never reached"),
            &mut FakeDesktop::entering(PIN),
            "",
        );
        assert_eq!(
            lines,
            ["proxenos-approval/1", "failed helper_unavailable"],
            "{json}"
        );
    }
}

/// #643 review (operator ruling 2026-10-14): the helper opens the factor file
/// as the daemon does — a link, a group- or world-readable file, a directory,
/// a FIFO and a file over the daemon's 16 KiB are each refused before the
/// service is touched.
#[cfg(unix)]
#[test]
fn the_factor_file_is_opened_as_the_daemon_opens_it() {
    use std::os::unix::fs::PermissionsExt as _;

    let refused = |rig: &Rig| {
        rig.run(
            || panic!("the service is never reached"),
            &mut FakeDesktop::entering(PIN),
            "",
        )
    };
    let expected = ["proxenos-approval/1", "failed helper_unavailable"];

    let rig = Rig::new();
    std::fs::set_permissions(&rig.factor_file, std::fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(refused(&rig), expected, "group-readable");

    let rig = Rig::new();
    let target = rig.factor_file.with_extension("real");
    std::fs::rename(&rig.factor_file, &target).unwrap();
    std::os::unix::fs::symlink(&target, &rig.factor_file).unwrap();
    assert_eq!(refused(&rig), expected, "a link");

    let rig = Rig::new();
    std::fs::remove_file(&rig.factor_file).unwrap();
    std::fs::create_dir(&rig.factor_file).unwrap();
    assert_eq!(refused(&rig), expected, "a directory");

    let rig = Rig::new();
    std::fs::remove_file(&rig.factor_file).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(&rig.factor_file)
        .status()
        .unwrap();
    assert!(made.success());
    assert_eq!(refused(&rig), expected, "a FIFO, without hanging");

    // The cap is the daemon's, to the byte: a file at it is read, one byte
    // over is refused.
    let json = factor_json(39_070_350, PUBLIC_KEY);
    let cap = usize::try_from(proxenos_piv_attestation::MAX_ENROLLMENT_FILE_BYTES).unwrap();
    let padded = |len: usize| json.replacen('{', &format!("{{{}", " ".repeat(len - json.len())), 1);
    assert!(
        crate::factor_file::read(Rig::with_file(&padded(cap)).factor_file.as_path()).is_some(),
        "at the cap"
    );
    let rig = Rig::with_file(&padded(cap + 1));
    assert_eq!(refused(&rig), expected, "one byte over the cap");
}

/// Steps 7 and 8 are the desktop's: their failure is written before `ready`,
/// stdin is never read, and the token is sent nothing past step 6.
#[test]
fn the_desktop_check_is_the_last_step_before_ready() {
    for failure in [Failure::SessionLocked, Failure::PinRequired] {
        let rig = Rig::new();
        let (card, sent) = rig.card(ready_steps());
        let mut desktop = FakeDesktop::entering(PIN);
        desktop.in_reach = Err(failure);
        let lines = rig.run(ok(card), &mut desktop, "never read\n");
        assert_eq!(
            lines,
            [
                "proxenos-approval/1",
                &format!("failed {}", failure.as_str())
            ]
        );
        assert!(desktop.asked.is_none());
        assert_eq!(
            sent.borrow().instructions(),
            vec![0xa4, 0xf8, 0xa4, 0xf7, 0xf7]
        );
    }
}

/// After `ready`: each way the ask ends without a signature, and what reached
/// the token.
#[test]
fn after_ready_each_end_is_one_line_and_no_pin_is_sent_without_an_entry() {
    use crate::sign::PinEntry;
    let rig_with = |entry: PinEntry, more: Vec<Step>, stdin: &str| {
        let rig = Rig::new();
        let (card, sent) = rig.card(with(ready_steps(), more));
        let mut desktop = FakeDesktop::entering(PIN);
        desktop.entry = Some(entry);
        let lines = rig.run(ok(card), &mut desktop, stdin);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[1], "ready");
        let sent = sent.borrow().instructions()[5..].to_vec();
        (lines[2].clone(), sent)
    };
    let entered = |pin: &[u8]| PinEntry::Entered(zeroize::Zeroizing::new(pin.to_vec()));

    assert_eq!(
        rig_with(PinEntry::Cancelled, vec![], &stdin()),
        ("declined".into(), vec![])
    );
    assert_eq!(
        rig_with(PinEntry::NoAnswer, vec![], &stdin()),
        ("failed helper_unavailable".into(), vec![])
    );
    // A PIN no token accepts is never sent.
    assert_eq!(
        rig_with(entered(b"12345"), vec![], &stdin()),
        ("failed pin_wrong".into(), vec![])
    );
    // A wrong PIN: one VERIFY, no GA, no re-prompt (the fake asks once).
    let wrong = Step::sw(&verify_with(PIN)[..5], "63c2", Duration::from_millis(9));
    assert_eq!(
        rig_with(
            entered(PIN),
            vec![recorded_one("select_piv"), wrong],
            &stdin()
        ),
        ("failed pin_wrong".into(), vec![0xa4, 0x20])
    );
    let blocked = Step::sw(&verify_with(PIN)[..5], "6983", Duration::from_millis(9));
    assert_eq!(
        rig_with(
            entered(PIN),
            vec![recorded_one("select_piv"), blocked],
            &stdin()
        ),
        ("failed pin_blocked".into(), vec![0xa4, 0x20])
    );
    // A request that is not the protocol: nothing asked, nothing sent.
    for bad in [
        "",
        "ABCD\nsheet\n",
        "abc\nsheet\n",
        "abcd\n\n",
        "abcd\nbell\x07\n",
    ] {
        assert_eq!(
            rig_with(PinEntry::Cancelled, vec![], bad),
            ("failed helper_unavailable".into(), vec![]),
            "{bad:?}"
        );
    }
    // The token left during the touch wait: `token_absent`, the fact
    // (operator ruling 2026-10-14); a reset there stays `helper_unavailable`.
    let ga = crate::apdu::general_authenticate(&unhex(G1_DIGEST).unwrap().try_into().unwrap());
    for (fault, want) in [
        (CardError::Removed, "failed token_absent"),
        (CardError::Reset, "failed helper_unavailable"),
    ] {
        assert_eq!(
            rig_with(
                entered(PIN),
                vec![
                    recorded_one("select_piv"),
                    recorded_one("verify_ok"),
                    Step::error(&ga, fault)
                ],
                &stdin()
            ),
            (want.into(), vec![0xa4, 0x20, 0x87]),
            "{fault:?}"
        );
    }
}

/// The one transaction (SELECT + VERIFY + GA, after `ready`) failing to
/// begin is the card's failure — `token_busy` when another client holds the
/// card — and no VERIFY is sent outside it.
/// #644's delta review: another client resets the card while the PIN is
/// typed. Our handle then answers `SCARD_W_RESET_CARD` until it reconnects:
/// reconnected ONCE, the transaction begun again, the ONE VERIFY sent once.
/// A second reset ends the ask with nothing sent.
#[test]
fn a_reset_during_the_prompt_is_reconnected_once() {
    let rig = Rig::new();
    let (mut card, sent) = rig.card(with(
        ready_steps(),
        [
            recorded_one("select_piv"),
            recorded_one("verify_ok"),
            recorded_one("general_authenticate_g1_signed"),
        ],
    ));
    card.fail_next_transaction(CardError::Reset);
    let lines = rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin());
    assert_eq!(
        lines[1..],
        ["ready".to_owned(), format!("ok {G1_SIGNATURE}")]
    );
    let sent = sent.borrow();
    assert_eq!((sent.reconnects, sent.transactions), (1, 1));
    assert_eq!(
        sent.instructions().iter().filter(|i| **i == 0x20).count(),
        1,
        "one VERIFY"
    );

    let rig = Rig::new();
    let (mut card, sent) = rig.card(ready_steps());
    card.fail_transactions(CardError::Reset);
    let lines = rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin());
    assert_eq!(lines[1..], ["ready", "failed helper_unavailable"]);
    assert_eq!(sent.borrow().reconnects, 1, "once, never a loop");
    assert!(
        !sent.borrow().instructions().contains(&0x20),
        "no VERIFY sent"
    );
}

#[test]
fn a_transaction_that_cannot_begin_sends_no_verify() {
    let rig = Rig::new();
    let (mut card, sent) = rig.card(ready_steps());
    card.fail_transactions(CardError::Busy);
    let lines = rig.run(ok(card), &mut FakeDesktop::entering(PIN), &stdin());
    assert_eq!(lines[1..], ["ready", "failed token_busy"]);
    assert_eq!(
        sent.borrow().instructions(),
        vec![0xa4, 0xf8, 0xa4, 0xf7, 0xf7]
    );
}

#[test]
fn an_over_long_sheet_or_request_is_refused_unread() {
    let rig = Rig::new();
    let (card, _) = rig.card(ready_steps());
    let mut desktop = FakeDesktop::entering(PIN);
    let sheet = "a".repeat(crate::protocol::MAX_SHEET_BYTES + 1);
    let lines = rig.run(ok(card), &mut desktop, &format!("{G1_REQUEST}\n{sheet}\n"));
    assert_eq!(lines[2], "failed helper_unavailable");
    assert!(desktop.asked.is_none());
}
