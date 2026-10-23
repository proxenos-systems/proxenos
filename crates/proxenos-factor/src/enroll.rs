// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-factor enroll <dir> --serial <n> [--replace]` (gortyn/phase-7,
//! P7-8): write this seat's format-2 enrollment for the YubiKey's slot 9c,
//! after proving it. `enroll` NEVER generates a key (decision 17): the slot's
//! key comes from `ykman piv keys generate … 9c` beforehand.
//!
//! **In order, every refusal BEFORE the PIN is asked** (the proving signature
//! is the only step that touches a PIN retry):
//! 0. the directory, as proxd's read requires it: a directory (not a link),
//!    this euid's, writable by no one else — created 0700 first when absent,
//!    with at most its absent parent (owed/gortyn/phase-7/01);
//! 1. the token with `--serial`, by the same serial pin as `sign`;
//! 2. GET METADATA 9c: present (firmware < 5.3 has no GET METADATA), P-256,
//!    generated ON the token (origin 1; an imported key is refused), PIN
//!    ALWAYS + touch ALWAYS;
//! 3. ATTEST 9c (absent for an imported key: refused), decoded through
//!    decision 18's ONE function — which refuses a non-ALWAYS policy pair
//!    itself — then its ONE refusal predicate (firmware ≥ 5.3, slot 9c);
//! 4. the cross-check (decision 18's caller 2): the attested public key ==
//!    GET METADATA's, the attested serial == GET SERIAL's == `--serial`;
//!    any disagreement is `BadToken`;
//! 5. the issuer: GET DATA on f9, stored AS GIVEN, never decoded (it has no
//!    slot name and no policy extension; the chain is `future/0242`'s);
//! 6. the file: absent, unless `--replace`;
//! 7. PIN retries left (sign's step 6): a blocked PIN refuses untyped;
//! 8. no temporary left by an interrupted enroll (its one dot-prefixed name
//!    per serial and slot);
//! 9. a prompt in reach (the same steps 7–8 as `sign`);
//! 10. ONE PIN entry, ONE VERIFY, ONE touch: a signature over a fresh
//!     challenge that must verify under the slot's key (a PIN outside 6–8
//!     bytes is refused unsent, no retry spent). `enroll` says "touch" and
//!     waits [`TOUCH_DEADLINE`] for it;
//! 11. the write: the temporary created (0600, `O_CREAT|O_EXCL|O_NOFOLLOW`),
//!     written, synced, then linked into place (refusing a file that
//!     appeared meanwhile) or, with `--replace`, renamed over it — the Swift
//!     helper's pattern.

use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use p256::ecdsa::signature::hazmat::PrehashVerifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use proxenos_piv_attestation::{Attestation, AttestationError, Refusal};
use proxenos_piv_card::cross_check::{self, Disagreement, SlotRefusal};
use proxenos_piv_card::readiness;
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::apdu::{self, KeyMetadata};
use crate::card::{self, Card, CardError, Cards, OpenFailure};
use crate::protocol::{Answer, Failure, hex};
use crate::sign::{Desktop, PinEntry, Touch, Untouched};

/// Why `enroll` wrote nothing — one line each, for the operator's terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refused {
    Smartcard,
    TokenAbsent,
    TokenBusy,
    /// GET METADATA unsupported: firmware older than 5.3.
    NoMetadata,
    NotP256,
    Imported,
    PolicyNotAlways {
        pin: u8,
        touch: u8,
    },
    NoAttestation,
    Attestation(String),
    /// The token and its attestation disagree (`BadToken`).
    BadToken(&'static str),
    NoIssuer,
    Exists(PathBuf),
    NoPrompt(Failure),
    Declined,
    NoPin,
    /// A PIN no token accepts (outside 6–8 bytes): never sent.
    PinLength,
    PinWrong,
    PinBlocked,
    /// The PIN was accepted, but no touch came before [`TOUCH_DEADLINE`].
    NoTouch,
    ProofFailed,
    Card(&'static str),
    /// A temporary left by an interrupted enroll.
    Leftover(PathBuf),
    /// The directory the daemon would not read the file from.
    Dir(PathBuf, &'static str),
    Write(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Smartcard => write!(f, "the smart-card service (pcscd) cannot be reached"),
            Self::TokenAbsent => write!(f, "no attached YubiKey has that serial"),
            Self::TokenBusy => write!(
                f,
                "the YubiKey is held by another program (scdaemon, yubikey-agent?)"
            ),
            Self::NoMetadata => write!(
                f,
                "slot 9c answers no metadata: empty, or firmware older than 5.3"
            ),
            Self::NotP256 => write!(f, "slot 9c does not hold a P-256 key"),
            Self::Imported => write!(f, "slot 9c's key was imported, not generated on the token"),
            Self::PolicyNotAlways { pin, touch } => write!(
                f,
                "slot 9c's policy is not PIN ALWAYS + touch ALWAYS (pin {pin:#04x}, touch {touch:#04x})"
            ),
            Self::NoAttestation => write!(f, "slot 9c has no attestation (an imported key?)"),
            Self::Attestation(why) => write!(f, "the attestation is refused: {why}"),
            Self::BadToken(what) => write!(f, "the token and its attestation disagree: {what}"),
            Self::NoIssuer => write!(f, "the f9 attestation certificate cannot be read"),
            Self::Exists(path) => write!(
                f,
                "{} exists (pass --replace to replace it)",
                path.display()
            ),
            Self::NoPrompt(failure) => write!(
                f,
                "no PIN prompt in reach ({}): run enroll at this seat's unlocked desktop",
                failure.as_str()
            ),
            Self::Declined => write!(f, "the PIN prompt was cancelled"),
            Self::NoPin => write!(f, "the PIN prompt gave no answer"),
            Self::PinLength => write!(
                f,
                "a PIV PIN is 6 to 8 characters (nothing sent, no retry spent)"
            ),
            Self::PinWrong => write!(f, "wrong PIN (one retry spent)"),
            Self::PinBlocked => write!(
                f,
                "the PIN is blocked: unblock it with the PUK (ykman piv access unblock-pin)"
            ),
            Self::NoTouch => write!(
                f,
                "no touch within {} s (the PIN was accepted, so no retry was spent)",
                TOUCH_DEADLINE.as_secs()
            ),
            Self::ProofFailed => write!(
                f,
                "the token's signature does not verify under slot 9c's key"
            ),
            Self::Card(what) => write!(f, "the token failed: {what}"),
            Self::Leftover(path) => write!(
                f,
                "{} exists, left by an interrupted enroll: remove it and run enroll again",
                path.display()
            ),
            Self::Dir(dir, why) => write!(
                f,
                "{}: {why}, so proxd would never read an enrollment there",
                dir.display()
            ),
            Self::Write(why) => write!(f, "writing the enrollment failed: {why}"),
        }
    }
}

/// What `enroll` was asked.
pub(crate) struct Request<'a> {
    pub(crate) dir: &'a Path,
    pub(crate) serial: u32,
    pub(crate) replace: bool,
}

/// Enroll; the written file's path.
pub(crate) fn run<C: Cards>(
    request: &Request<'_>,
    establish: impl FnOnce() -> Result<C, CardError>,
    desktop: &mut impl Desktop,
    say: &mut dyn FnMut(&str),
    now: impl Fn() -> Instant,
    created_at: OffsetDateTime,
) -> Result<PathBuf, Refused> {
    create_absent(request.dir);
    check_dir(request.dir)?;
    let mut cards = establish().map_err(|_| Refused::Smartcard)?;
    let mut card = card::open_pinned(&mut cards, request.serial).map_err(|e| match e {
        OpenFailure::Unavailable => Refused::Smartcard,
        OpenFailure::Absent => Refused::TokenAbsent,
        OpenFailure::Busy => Refused::TokenBusy,
    })?;
    let metadata = slot_metadata(&mut card)?;
    let leaf = command(&mut card, &apdu::attest(apdu::SLOT_9C))?.ok_or(Refused::NoAttestation)?;
    let attestation = attested(&leaf)?;
    cross_check(&attestation, &metadata, &mut card, request.serial)?;
    let issuer = command(&mut card, &apdu::get_f9_certificate())?
        .as_deref()
        .and_then(apdu::parse_certificate_object)
        .map(<[u8]>::to_vec)
        .ok_or(Refused::NoIssuer)?;

    let name = format!("yubikey_piv-{}-9c.json", request.serial);
    let path = request.dir.join(&name);
    if !request.replace && std::fs::symlink_metadata(&path).is_ok() {
        return Err(Refused::Exists(path));
    }
    pin_retries_left(&mut card)?;
    // A temporary left by an interrupted enroll is refused here, before the
    // PIN; the temporary itself is created only after the signature, so an
    // enroll interrupted at the prompt or the touch leaves nothing (#647's
    // delta review, D1 and D2).
    let temp = Temp::path(request.dir, &name);
    if std::fs::symlink_metadata(&temp).is_ok() {
        return Err(Refused::Leftover(temp));
    }

    let created_at = created_at
        .replace_nanosecond(0)
        .ok()
        .and_then(|t| t.format(&Rfc3339).ok())
        .ok_or_else(|| Refused::Write("the clock".to_owned()))?;
    prove(
        &mut card,
        desktop,
        say,
        &metadata.public_key,
        request.serial,
        &created_at,
        now,
    )?;

    let text = file_text(
        request.serial,
        &metadata.public_key,
        &created_at,
        &attestation.firmware.to_string(),
        &leaf,
        &issuer,
    );
    Temp::create(request.dir, &name)?.place(
        request.dir,
        &name,
        text.as_bytes(),
        request.replace,
    )?;
    Ok(path)
}

/// Format 2 (decision 4), every field; the daemon re-derives the key,
/// serial, slot, firmware and policy from the leaf on every read.
pub(crate) fn file_text(
    serial: u32,
    public_key: &[u8; apdu::SEC1_P256_LEN],
    created_at: &str,
    firmware: &str,
    leaf: &[u8],
    issuer: &[u8],
) -> String {
    let file = serde_json::json!({
        "format": 2,
        "factor_kind": "yubikey_piv",
        "policy": "pin_touch",
        "public_key_sec1_hex": hex(public_key),
        "created_at": created_at,
        "yubikey_piv": {
            "serial": serial,
            "slot": "9c",
            "firmware": firmware,
            "attestation_der_hex": hex(leaf),
            "attestation_issuer_der_hex": hex(issuer),
        },
    });
    format!("{file:#}\n")
}

/// One command; its data on `9000`, `None` on any other status word.
fn command(card: &mut impl Card, apdu: &[u8]) -> Result<Option<Vec<u8>>, Refused> {
    let response = card::exchange(card, apdu).map_err(card_refused)?;
    Ok(response.ok().then_some(response.data))
}

/// Step 2, through `proxenos-piv-card`'s rules (shared with the Mac
/// helper's FFI, 7.2b).
fn slot_metadata(card: &mut impl Card) -> Result<KeyMetadata, Refused> {
    cross_check::slot_metadata(card).map_err(|refusal| match refusal {
        SlotRefusal::Card(e) => card_refused(e),
        SlotRefusal::NoMetadata => Refused::NoMetadata,
        SlotRefusal::NotP256 => Refused::NotP256,
        SlotRefusal::Imported => Refused::Imported,
        SlotRefusal::PolicyNotAlways { pin, touch } => Refused::PolicyNotAlways { pin, touch },
    })
}

/// Decision 18's decode, then its two-arm predicate — the same the daemon
/// re-applies on every read.
fn attested(leaf: &[u8]) -> Result<Attestation, Refused> {
    let attestation = proxenos_piv_attestation::decode(leaf).map_err(|e| {
        Refused::Attestation(match e {
            AttestationError::TooLarge => "too large".to_owned(),
            AttestationError::Malformed(why) => format!("malformed ({why})"),
            AttestationError::PolicyRefused { pin, touch } => {
                format!("policy pin {pin:#04x} / touch {touch:#04x} is not ALWAYS / ALWAYS")
            }
        })
    })?;
    proxenos_piv_attestation::check(&attestation).map_err(|r| {
        Refused::Attestation(match r {
            Refusal::FirmwareTooOld(firmware) => format!("firmware {firmware} is older than 5.3"),
            Refusal::WrongSlot(slot) => format!("it attests slot {slot:02x}, not 9c"),
        })
    })?;
    Ok(attestation)
}

/// Decision 18's caller 2: the attestation against the token itself, through
/// `proxenos-piv-card` (shared with the Mac helper's FFI, 7.2b).
fn cross_check(
    attestation: &Attestation,
    metadata: &KeyMetadata,
    card: &mut impl Card,
    serial: u32,
) -> Result<(), Refused> {
    cross_check::token_is_attested(card, attestation, metadata, serial).map_err(|d| match d {
        Disagreement::Card(e) => card_refused(e),
        Disagreement::NoSerial => Refused::Card("GET SERIAL"),
        Disagreement::Key => Refused::BadToken("the attested public key is not slot 9c's"),
        Disagreement::Serial => Refused::BadToken("the attested serial is not the token's"),
    })
}

/// Sign's readiness step 6 (its one read, `readiness::pin_retries`), before the
/// prompt: a blocked PIN refuses with nothing typed (#647's review, F5).
fn pin_retries_left(card: &mut impl Card) -> Result<(), Refused> {
    match readiness::pin_retries(card).map_err(card_refused)? {
        None => Err(Refused::Card("the PIN's retry counter")),
        Some(0) => Err(Refused::PinBlocked),
        Some(_) => Ok(()),
    }
}

/// How long `enroll` keeps asking for the touch: proxd's default ask
/// deadline (`approval.rs`, `DEFAULT_TIMEOUT_SECS` = 30). No GENERAL
/// AUTHENTICATE starts at or after it; one already waiting runs out its
/// window (≤ ~14.5 s, 7.0 G2), so `enroll` gives up within ~45 s
/// (#647's review, F2).
const TOUCH_DEADLINE: Duration = Duration::from_secs(30);

/// The one proving signature: ONE PIN entry, ONE VERIFY, the touch, over the
/// SHA-256 of a challenge naming this enrollment; it must verify under the
/// slot's key.
fn prove(
    card: &mut impl Card,
    desktop: &mut impl Desktop,
    say: &mut dyn FnMut(&str),
    public_key: &[u8; apdu::SEC1_P256_LEN],
    serial: u32,
    created_at: &str,
    now: impl Fn() -> Instant,
) -> Result<(), Refused> {
    desktop.prompt_in_reach().map_err(Refused::NoPrompt)?;
    let sheet = format!("enroll YubiKey {serial} slot 9c as this seat's approval factor");
    let pin = match desktop.ask_pin(&sheet) {
        PinEntry::Entered(pin) => pin,
        PinEntry::Cancelled => return Err(Refused::Declined),
        PinEntry::NoAnswer => return Err(Refused::NoPin),
    };
    let verify = apdu::verify(&pin).ok_or(Refused::PinLength)?;
    drop(pin);
    let challenge = format!("proxenos-factor enroll v1\n{serial}\n9c\n{created_at}\n");
    let digest: [u8; 32] = Sha256::digest(challenge.as_bytes()).into();
    // Said only after the VERIFY passed; the budget starts as it is said.
    let mut prompt = || {
        say(&format!(
            "touch YubiKey {serial} now (it blinks; {} s)",
            TOUCH_DEADLINE.as_secs()
        ));
    };
    let mut touch = Some(Touch {
        within: TOUCH_DEADLINE,
        prompt: &mut prompt,
    });
    // Held until a transaction begins (sign's `answer` does the same: a
    // reset during the prompt is reconnected once).
    let mut verify = Some(verify);
    let answer = card::transaction_after_prompt(card, |tx| {
        let verify = verify.take().expect("the transaction runs once");
        crate::sign::sign(tx, verify, &digest, &now, touch.take())
    })
    .map_err(card_refused)?
    .map_err(|Untouched| Refused::NoTouch)?;
    let rs = match answer {
        Answer::Signed(rs) => rs,
        Answer::Failed(Failure::PinWrong) => return Err(Refused::PinWrong),
        Answer::Failed(Failure::PinBlocked) => return Err(Refused::PinBlocked),
        Answer::Declined | Answer::Failed(_) => return Err(Refused::Card("the proving signature")),
    };
    let key = VerifyingKey::from_sec1_bytes(public_key).map_err(|_| Refused::NotP256)?;
    let signature = Signature::from_slice(&rs).map_err(|_| Refused::ProofFailed)?;
    key.verify_prehash(&digest, &signature)
        .map_err(|_| Refused::ProofFailed)
}

/// A fresh seat has no factors directory: nothing on Linux makes
/// `<state_dir>/approval/factors` (owed/gortyn/phase-7/01). Make `dir` and
/// its parent, each 0700 by ONE non-recursive `mkdir`: the parent's fails
/// unless the state directory exists, so a wrong path or a seat that never
/// started still refuses, and neither touches anything already there. Every
/// failure is left for [`check_dir`], unchanged, to judge. The Mac helper
/// creates at write time with every intermediate; here it is two levels at
/// most, before the token step.
fn create_absent(dir: &Path) {
    use std::os::unix::fs::DirBuilderExt as _;

    let mut builder = std::fs::DirBuilder::new();
    builder.mode(0o700);
    if let Some(parent) = dir.parent() {
        let _ = builder.create(parent);
    }
    let _ = builder.create(dir);
}

/// The directory as the daemon's read requires it
/// (`approval/enrollment.rs::read_enrolled`): a directory itself, not a link,
/// owned by this euid, writable by no one else. Checked before the token and
/// the PIN, so a PIN and a touch are never spent on a file proxd would refuse
/// to read, or could not be written (sub-PR 2's local review).
fn check_dir(dir: &Path) -> Result<(), Refused> {
    use std::os::unix::fs::MetadataExt as _;

    let refused = |why| Err(Refused::Dir(dir.to_path_buf(), why));
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return refused("cannot be read (missing?)");
    };
    if !meta.file_type().is_dir() {
        return refused("not a directory");
    }
    if meta.uid() != rustix::process::geteuid().as_raw() {
        return refused("owned by another user");
    }
    if meta.mode() & 0o022 != 0 {
        return refused("writable by group or others");
    }
    Ok(())
}

/// The enrollment's temporary file: 0600, `O_CREAT|O_EXCL|O_NOFOLLOW`,
/// dot-prefixed (proxd's read skips dot-files), ONE name per serial and slot
/// — no pid — so a leftover from an interrupted enroll is found and refused
/// before the next one's PIN ([`Refused::Leftover`]). Created only after the
/// signature, for the milliseconds of write, sync and link; removed on drop
/// (#647's review F7, its delta review D1 and D2).
struct Temp {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl Temp {
    fn path(dir: &Path, name: &str) -> PathBuf {
        dir.join(format!(".{name}.tmp"))
    }

    fn create(dir: &Path, name: &str) -> Result<Self, Refused> {
        let path = Self::path(dir, name);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(&path)
            .map_err(|e| match e.kind() {
                // Appeared since the check before the PIN.
                std::io::ErrorKind::AlreadyExists => Refused::Leftover(path.clone()),
                _ => Refused::Write(e.to_string()),
            })?;
        Ok(Self {
            path,
            file: Some(file),
        })
    }

    /// Write, sync and put the file in place atomically: renamed over the
    /// old one with `--replace`, else hard-linked (a link refuses an existing
    /// name, so a file that appeared since the check is never overwritten).
    /// Once linked, the enrollment IS in place: the temporary's removal is
    /// best effort, and a leftover dot-file is skipped by proxd's read.
    fn place(mut self, dir: &Path, name: &str, text: &[u8], replace: bool) -> Result<(), Refused> {
        let mut file = self.file.take().expect("placed once");
        let written = file.write_all(text).and_then(|()| file.sync_all());
        drop(file);
        written.map_err(|e| Refused::Write(e.to_string()))?;
        let path = dir.join(name);
        let placed = if replace {
            std::fs::rename(&self.path, &path)
        } else {
            std::fs::hard_link(&self.path, &path)
        };
        placed.map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Refused::Exists(path),
            _ => Refused::Write(e.to_string()),
        })
        // `self` drops here: the temporary is removed (a no-op after the
        // rename), whatever the outcome.
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// [`Temp::create`] then [`Temp::place`], for the tests.
#[cfg(test)]
fn write(dir: &Path, name: &str, text: &[u8], replace: bool) -> Result<(), Refused> {
    Temp::create(dir, name)?.place(dir, name, text, replace)
}

fn card_refused(e: CardError) -> Refused {
    match e {
        CardError::Busy => Refused::TokenBusy,
        CardError::Unavailable => Refused::Smartcard,
        CardError::Removed => Refused::Card("it left the reader"),
        CardError::Reset => Refused::Card("it was reset or stopped answering"),
        CardError::Malformed => Refused::Card("a malformed response"),
        CardError::Other => Refused::Card("a reader error"),
    }
}

#[cfg(test)]
#[path = "enroll_tests.rs"]
mod tests;
