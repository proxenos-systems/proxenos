// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-8 against the recorded exchanges: every refusal before the PIN, the
//! cross-check, the proof (on a software key — no recording can sign a
//! fresh challenge), and the write.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use p256::ecdsa::signature::hazmat::PrehashSigner as _;
use p256::ecdsa::{Signature, SigningKey};

use super::*;
use crate::card::Transmit;
use crate::rig::{Clock, FakeDesktop, ReplayCard, ReplayCards, Step, recorded, recorded_one};

const SERIAL: u32 = 39_070_350;

/// The token after 7.0 regenerated its 9c key: SELECT, serial, metadata,
/// the chained ATTEST, GET SERIAL, the chained f9 — every read `enroll`
/// makes before the PIN.
fn reads() -> Vec<Step> {
    let mut steps = vec![
        recorded_one("select_piv"),
        recorded_one("get_serial_regenerated"),
        recorded_one("get_metadata_9c_regenerated"),
    ];
    steps.extend(recorded("attest_9c_39070350"));
    steps.push(recorded_one("get_serial_regenerated"));
    steps.extend(recorded("get_data_f9_39070350"));
    // Sign's step 6, before the prompt (#647's review, F5).
    steps.push(recorded_one("get_metadata_80_3_of_3"));
    steps
}

struct Rig {
    dir: tempfile::TempDir,
    clock: Clock,
}

impl Rig {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            clock: Clock::new(),
        }
    }

    fn enroll(
        &self,
        steps: Vec<Step>,
        desktop: &mut FakeDesktop,
        replace: bool,
    ) -> Result<PathBuf, Refused> {
        let (card, _) = ReplayCard::new(steps, &self.clock);
        let clock = self.clock.clone();
        run(
            &Request {
                dir: self.dir.path(),
                serial: SERIAL,
                replace,
            },
            move || Ok(ReplayCards::one(card)),
            desktop,
            &mut |_| {},
            move || clock.now(),
            OffsetDateTime::UNIX_EPOCH,
        )
    }
}

/// With no prompt in reach, `enroll` stops at its last step before the PIN:
/// every read and check before it passed on the real recordings.
#[test]
fn the_recorded_token_passes_every_check_before_the_pin() {
    let rig = Rig::new();
    let mut desktop = FakeDesktop::entering(b"123456");
    desktop.in_reach = Err(Failure::PinRequired);
    assert_eq!(
        rig.enroll(reads(), &mut desktop, false),
        Err(Refused::NoPrompt(Failure::PinRequired))
    );
    assert!(desktop.asked.is_none());
    assert_eq!(std::fs::read_dir(rig.dir.path()).unwrap().count(), 0);
}

#[test]
fn each_refusal_before_the_pin() {
    let metadata = |resp: &str| Step::sw(&apdu::get_metadata(0x9c), resp, Duration::ZERO);
    let head = || {
        vec![
            recorded_one("select_piv"),
            recorded_one("get_serial_regenerated"),
        ]
    };
    let good = recorded_one("get_metadata_9c_regenerated").resp.unwrap();
    let good_hex = crate::protocol::hex(&good);
    // The regenerated slot's metadata with one field changed.
    let policy = good_hex.replacen("02020302", "02020102", 1);
    let origin = good_hex.replacen("030101", "030102", 1);
    let with = |mut a: Vec<Step>, b: Vec<Step>| {
        a.extend(b);
        a
    };
    let table: Vec<(&str, Vec<Step>, Refused)> = vec![
        (
            "firmware < 5.3",
            with(head(), vec![metadata("6d00")]),
            Refused::NoMetadata,
        ),
        (
            "empty slot",
            with(head(), vec![metadata("6a88")]),
            Refused::NoMetadata,
        ),
        (
            "not P-256",
            with(head(), vec![metadata("010114020203020301019000")]),
            Refused::NotP256,
        ),
        (
            "imported (metadata)",
            with(head(), vec![recorded_one("get_metadata_9c_imported")]),
            Refused::Imported,
        ),
        (
            "imported (origin)",
            with(head(), vec![metadata(&origin)]),
            Refused::Imported,
        ),
        (
            "policy",
            with(head(), vec![metadata(&policy)]),
            Refused::PolicyNotAlways {
                pin: 0x01,
                touch: 0x02,
            },
        ),
        (
            "no attestation",
            with(
                head(),
                vec![
                    recorded_one("get_metadata_9c_regenerated"),
                    Step::sw(&apdu::attest(0x9c), "6a80", Duration::ZERO),
                ],
            ),
            Refused::NoAttestation,
        ),
        (
            // 31781758's attestation on 39070350's slot: a different key.
            "another token's attestation",
            with(
                head(),
                [
                    vec![recorded_one("get_metadata_9c_regenerated")],
                    recorded("attest_9c_31781758"),
                ]
                .concat(),
            ),
            Refused::BadToken("the attested public key is not slot 9c's"),
        ),
    ];
    for (name, steps, refused) in table {
        let rig = Rig::new();
        let mut desktop = FakeDesktop::entering(b"123456");
        assert_eq!(
            rig.enroll(steps, &mut desktop, false),
            Err(refused),
            "{name}"
        );
        assert!(desktop.asked.is_none(), "{name}");
    }
}

/// Step 0, before the token is even looked for: a directory proxd's read
/// would refuse (or that cannot be written) never costs a PIN and a touch.
#[test]
fn a_directory_proxd_would_not_read_is_refused_first() {
    use std::os::unix::fs::PermissionsExt as _;

    let base = tempfile::tempdir().unwrap();
    let real = base.path().join("factors");
    std::fs::create_dir(&real).unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = base.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let file = base.path().join("file");
    std::fs::write(&file, "").unwrap();
    let open = base.path().join("open");
    std::fs::create_dir(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o770)).unwrap();

    // Absent three levels deep: `enroll` creates at most two (the
    // owed/gortyn/phase-7/01 rows below), so this still refuses.
    let missing = base.path().join("none").join("approval").join("factors");
    for (dir, why) in [
        (missing, "cannot be read (missing?)"),
        (file, "not a directory"),
        (link, "not a directory"),
        (open, "writable by group or others"),
    ] {
        let mut desktop = FakeDesktop::entering(b"123456");
        let refused = run::<ReplayCards>(
            &Request {
                dir: &dir,
                serial: SERIAL,
                replace: false,
            },
            || panic!("the token is never looked for"),
            &mut desktop,
            &mut |_| {},
            Instant::now,
            OffsetDateTime::UNIX_EPOCH,
        );
        assert_eq!(refused, Err(Refused::Dir(dir.clone(), why)), "{dir:?}");
        assert!(desktop.asked.is_none());
    }
    assert!(!base.path().join("none").exists(), "nothing is created");
}

/// owed/gortyn/phase-7/01: a fresh seat has no factors directory. An absent
/// one is created 0700 before step 0 judges it, with its absent parent when
/// the state directory exists; an existing parent keeps its mode; the token
/// is then looked for (`Smartcard` here: no reader). Absent three levels
/// deep still refuses (the row above).
#[test]
fn an_absent_factors_directory_is_created_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;

    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let attempt = |dir: &Path| {
        run::<ReplayCards>(
            &Request {
                dir,
                serial: SERIAL,
                replace: false,
            },
            || Err(CardError::Unavailable),
            &mut FakeDesktop::entering(b"123456"),
            &mut |_| {},
            Instant::now,
            OffsetDateTime::UNIX_EPOCH,
        )
    };

    // The parent present: the leaf alone.
    let state = tempfile::tempdir().unwrap();
    let approval = state.path().join("approval");
    std::fs::create_dir(&approval).unwrap();
    std::fs::set_permissions(&approval, std::fs::Permissions::from_mode(0o755)).unwrap();
    let factors = approval.join("factors");
    assert_eq!(attempt(&factors), Err(Refused::Smartcard));
    assert_eq!(mode(&factors), 0o700);
    assert_eq!(mode(&approval), 0o755, "an existing parent keeps its mode");

    // The parent absent, the state directory present: both.
    let state = tempfile::tempdir().unwrap();
    let approval = state.path().join("approval");
    let factors = approval.join("factors");
    assert_eq!(attempt(&factors), Err(Refused::Smartcard));
    assert_eq!((mode(&approval), mode(&factors)), (0o700, 0o700));
    assert_eq!(std::fs::read_dir(&factors).unwrap().count(), 0);

    // A second enroll over what the failed first left: every check before
    // the PIN passes on the recordings (the rig cannot sign a fresh
    // challenge, so the PIN step is as far as a replay goes).
    let rig = Rig::new();
    let (card, _) = ReplayCard::new(reads(), &rig.clock);
    let mut desktop = FakeDesktop::entering(b"123456");
    desktop.in_reach = Err(Failure::PinRequired);
    let clock = rig.clock.clone();
    assert_eq!(
        run(
            &Request {
                dir: &factors,
                serial: SERIAL,
                replace: false,
            },
            move || Ok(ReplayCards::one(card)),
            &mut desktop,
            &mut |_| {},
            move || clock.now(),
            OffsetDateTime::UNIX_EPOCH,
        ),
        Err(Refused::NoPrompt(Failure::PinRequired))
    );
    assert_eq!(mode(&factors), 0o700);
}

#[test]
fn an_existing_file_is_refused_unless_replace() {
    let rig = Rig::new();
    let path = rig.dir.path().join("yubikey_piv-39070350-9c.json");
    std::fs::write(&path, "{}").unwrap();
    let mut desktop = FakeDesktop::entering(b"123456");
    // Refused before the PIN counter is read.
    let mut before = reads();
    before.pop();
    assert_eq!(
        rig.enroll(before, &mut desktop, false),
        Err(Refused::Exists(path.clone()))
    );
    assert!(desktop.asked.is_none());
    // With --replace the checks go on (to the prompt, refused here).
    desktop.in_reach = Err(Failure::SessionLocked);
    assert_eq!(
        rig.enroll(reads(), &mut desktop, true),
        Err(Refused::NoPrompt(Failure::SessionLocked))
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
}

/// A card that signs whatever digest GENERAL AUTHENTICATE carries with a
/// software key, after a scripted VERIFY answer — the proof's own logic,
/// which no recording can exercise (the challenge is fresh).
struct SigningCard {
    key: SigningKey,
    verify_sw: &'static str,
    sent: Rc<RefCell<Vec<Vec<u8>>>>,
    /// `Some`: nobody touches — each GA waits out a 14.5 s window on this
    /// clock and answers 6982.
    untouched: Option<Clock>,
}

impl Transmit for SigningCard {
    fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>, CardError> {
        self.sent.borrow_mut().push(apdu.to_vec());
        match apdu[1] {
            // The SELECT PIV that opens the VERIFY + GA transaction.
            0xa4 => Ok(vec![0x90, 0x00]),
            0x20 => {
                // Untouched, the card is also slow to answer VERIFY (another
                // client's transaction ahead of ours): 20 s.
                if let Some(clock) = &self.untouched {
                    clock.advance(Duration::from_secs(20));
                }
                Ok(crate::protocol::unhex(self.verify_sw).unwrap())
            }
            0x87 if self.untouched.is_some() => {
                self.untouched
                    .as_ref()
                    .unwrap()
                    .advance(Duration::from_millis(14_500));
                Ok(vec![0x69, 0x82])
            }
            0x87 => {
                let digest = &apdu[11..43];
                let signature: Signature = self.key.sign_prehash(digest).unwrap();
                let der = signature.to_der();
                let mut inner = vec![0x82, der.as_bytes().len() as u8];
                inner.extend_from_slice(der.as_bytes());
                let mut out = vec![0x7c, inner.len() as u8];
                out.extend_from_slice(&inner);
                out.extend_from_slice(&[0x90, 0x00]);
                Ok(out)
            }
            _ => panic!("unexpected {apdu:02x?}"),
        }
    }
}

impl Card for SigningCard {
    fn transaction<R>(&mut self, f: impl FnOnce(&mut dyn Transmit) -> R) -> Result<R, CardError> {
        Ok(f(self))
    }

    fn reconnect(&mut self) -> Result<(), CardError> {
        Ok(())
    }
}

struct Proved {
    result: Result<(), Refused>,
    sent: Vec<Vec<u8>>,
    asked: Option<String>,
    said: Vec<String>,
}

fn prove_with(
    key: &SigningKey,
    enrolled: &SigningKey,
    verify_sw: &'static str,
    pin: &[u8],
) -> Proved {
    prove_on(key, enrolled, verify_sw, pin, false)
}

fn prove_on(
    key: &SigningKey,
    enrolled: &SigningKey,
    verify_sw: &'static str,
    pin: &[u8],
    untouched: bool,
) -> Proved {
    let clock = Clock::new();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut card = SigningCard {
        key: key.clone(),
        verify_sw,
        sent: Rc::clone(&sent),
        untouched: untouched.then(|| clock.clone()),
    };
    let public: [u8; 65] = enrolled
        .verifying_key()
        .to_encoded_point(false)
        .as_bytes()
        .try_into()
        .unwrap();
    let mut desktop = FakeDesktop::entering(pin);
    let mut said = Vec::new();
    let result = prove(
        &mut card,
        &mut desktop,
        &mut |line| said.push(line.to_owned()),
        &public,
        SERIAL,
        "1970-01-01T00:00:00Z",
        move || clock.now(),
    );
    let sent = sent.borrow().clone();
    Proved {
        result,
        sent,
        asked: desktop.asked,
        said,
    }
}

#[test]
fn the_proof_is_one_pin_one_verify_one_signature_under_the_slots_key() {
    let key = SigningKey::from_slice(&[7u8; 32]).unwrap();
    let Proved {
        result,
        sent,
        asked,
        said,
    } = prove_with(&key, &key, "9000", b"123456");
    assert_eq!(result, Ok(()));
    // The operator is told to touch (#647's review, F2).
    assert_eq!(said, ["touch YubiKey 39070350 now (it blinks; 30 s)"]);
    assert_eq!(
        sent.iter().map(|c| c[1]).collect::<Vec<_>>(),
        vec![0xa4, 0x20, 0x87]
    );
    assert_eq!(sent[1], apdu::verify(b"123456").unwrap().to_vec());
    assert_eq!(
        asked.as_deref(),
        Some("enroll YubiKey 39070350 slot 9c as this seat's approval factor")
    );

    // A signature that does not verify under the slot's key.
    let other = SigningKey::from_slice(&[9u8; 32]).unwrap();
    assert_eq!(
        prove_with(&other, &key, "9000", b"123456").result,
        Err(Refused::ProofFailed)
    );
    // A wrong PIN: one VERIFY, no GA.
    let Proved {
        result, sent, said, ..
    } = prove_with(&key, &key, "63c2", b"123456");
    assert!(
        said.is_empty(),
        "no touch line for a wrong PIN (#647's delta review, D3)"
    );
    assert_eq!(
        (result, sent.len()),
        (Err(Refused::PinWrong), 2),
        "SELECT + one VERIFY, no GA"
    );
    // A PIN no token accepts is never sent, and says so: no retry spent.
    let Proved { result, sent, .. } = prove_with(&key, &key, "9000", b"123");
    assert_eq!((result, sent.len()), (Err(Refused::PinLength), 0));
    assert!(Refused::PinLength.to_string().contains("no retry spent"));
}

/// #647's review, F2: with no touch, `enroll` issues no GA at or after its
/// 30 s budget — windows start 0, 14.5 and 29 s into it, none at 43.5 s —
/// then refuses, truthfully. The budget starts at the touch line, after the
/// VERIFY: the 20 s the card took to answer it are not taken from it
/// (#647's delta review, D4).
#[test]
fn no_touch_within_the_deadline_refuses_after_it() {
    let key = SigningKey::from_slice(&[7u8; 32]).unwrap();
    let Proved {
        result, sent, said, ..
    } = prove_on(&key, &key, "9000", b"123456", true);
    assert_eq!(result, Err(Refused::NoTouch));
    assert_eq!(
        sent.iter().map(|c| c[1]).collect::<Vec<_>>(),
        vec![0xa4, 0x20, 0x87, 0x87, 0x87],
        "three touch windows, no fourth"
    );
    assert_eq!(said.len(), 1);
    assert!(Refused::NoTouch.to_string().contains("no retry was spent"));
}

/// #647's review, F5 and F7: a blocked PIN, and a temporary left by an
/// interrupted enroll, each refuse before the prompt — nothing typed.
#[test]
fn a_blocked_pin_and_a_stale_temporary_refuse_before_the_prompt() {
    let rig = Rig::new();
    let mut desktop = FakeDesktop::entering(b"123456");
    let mut blocked = reads();
    *blocked.last_mut().unwrap() = Step::sw(
        &apdu::get_metadata(apdu::SLOT_PIN),
        "0101ff050101060203009000",
        Duration::ZERO,
    );
    assert_eq!(
        rig.enroll(blocked, &mut desktop, false),
        Err(Refused::PinBlocked)
    );
    assert!(desktop.asked.is_none());

    // An earlier enroll's leftover — its name carries no pid, so any run
    // finds it (#647's delta review, D2).
    let stale = rig
        .dir
        .path()
        .join(format!(".yubikey_piv-{SERIAL}-9c.json.tmp"));
    std::fs::write(&stale, "").unwrap();
    assert_eq!(
        rig.enroll(reads(), &mut desktop, false),
        Err(Refused::Leftover(stale.clone()))
    );
    assert!(desktop.asked.is_none());
    assert!(stale.exists(), "not ours to remove");
}

/// #647's delta review, D1: while the PIN is asked (and through the touch),
/// nothing of this enroll is on disk — an interrupt there leaves no litter.
#[test]
fn nothing_is_on_disk_while_the_pin_is_asked() {
    struct Looking<'a> {
        dir: &'a Path,
        seen: Option<usize>,
    }
    impl Desktop for Looking<'_> {
        fn prompt_in_reach(&mut self) -> Result<(), Failure> {
            Ok(())
        }
        fn banner(&mut self, _sheet: &str) {
            unreachable!("enroll posts no banner")
        }
        fn ask_pin(&mut self, _sheet: &str) -> PinEntry {
            self.seen = Some(std::fs::read_dir(self.dir).unwrap().count());
            PinEntry::Cancelled
        }
    }
    let rig = Rig::new();
    let (card, _) = ReplayCard::new(reads(), &rig.clock);
    let clock = rig.clock.clone();
    let mut desktop = Looking {
        dir: rig.dir.path(),
        seen: None,
    };
    let refused = run(
        &Request {
            dir: rig.dir.path(),
            serial: SERIAL,
            replace: false,
        },
        move || Ok(ReplayCards::one(card)),
        &mut desktop,
        &mut |_| {},
        move || clock.now(),
        OffsetDateTime::UNIX_EPOCH,
    );
    assert_eq!(refused, Err(Refused::Declined));
    assert_eq!(
        desktop.seen,
        Some(0),
        "an empty directory while the PIN is asked"
    );
}

#[test]
fn the_write_is_0600_atomic_and_never_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let name = "yubikey_piv-39070350-9c.json";
    write(d, name, b"one\n", false).unwrap();
    let path = d.join(name);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");
    use std::os::unix::fs::PermissionsExt as _;
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // No temporary left behind.
    assert_eq!(std::fs::read_dir(d).unwrap().count(), 1);

    assert_eq!(
        write(d, name, b"two\n", false),
        Err(Refused::Exists(path.clone()))
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");
    write(d, name, b"two\n", true).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
    assert_eq!(std::fs::read_dir(d).unwrap().count(), 1);

    // A link planted at the temporary name is refused, not followed: O_EXCL
    // refuses any existing name, a link included (O_NOFOLLOW is a second
    // guard this case cannot tell apart).
    let target = d.join("elsewhere");
    let temp = d.join(format!(".{name}.tmp"));
    std::os::unix::fs::symlink(&target, &temp).unwrap();
    assert_eq!(
        write(d, name, b"three\n", true),
        Err(Refused::Leftover(temp.clone()))
    );
    assert!(!target.exists());
    assert!(temp.is_symlink(), "a planted link is not ours to remove");
}

/// The file `enroll` writes is the shape `sign` reads (and the daemon's
/// strict reader: the same field set, `deny_unknown_fields` on both).
#[test]
fn the_written_shape_is_the_one_sign_reads() {
    let (leaf, issuer) = (vec![0x30, 0x00], vec![0x30, 0x01]);
    let text = file_text(
        SERIAL,
        &[4u8; 65],
        "1970-01-01T00:00:00Z",
        "5.8.0",
        &leaf,
        &issuer,
    );
    let enrolled = crate::factor_file::parse(&text).unwrap();
    assert_eq!((enrolled.serial, enrolled.public_key), (SERIAL, [4u8; 65]));
}
