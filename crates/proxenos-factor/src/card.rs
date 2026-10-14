// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The transport under the APDU module: the smart-card service, its readers,
//! one card, one exchange. Two implementers of each seam: PC/SC through
//! `pcsc` on Linux (`pcsc_cards`), and the test rig's replay of the
//! exchanges 7.0 recorded.
//!
//! **Serial pinning (§7.0).** [`open_pinned`] is the ONLY way to a card the
//! helper will VERIFY or sign on. Only readers whose PC/SC name identifies a
//! Yubico device are queried ([`is_yubico_reader`]); every other reader is
//! skipped without a command, so a non-Yubico card is never sent anything
//! (the operator's ruling 2026-10-14: "we'll just do yubikeys for now; other
//! devices can come based on feedback" — `future/0258`). Each Yubico reader
//! is connected SHARED, SELECTs PIV and answers GET SERIAL; one whose serial
//! differs is dropped at once and is sent nothing else — never a VERIFY,
//! never a reset. A SECOND YubiKey still receives that SELECT PIV + GET
//! SERIAL (7.0's ruling Q-B), which changes its selected applet (gpg-agent's
//! OpenPGP, say) — twice when its serial does not answer the first time
//! (the one retry below), and never any other command.
//!
//! **Waiting on another client.** A client holding the card EXCLUSIVELY
//! (scdaemon) fails our connect at once: `token_busy` (7.0, G3). A client
//! holding a PC/SC TRANSACTION on a shared card makes EVERY call wait until
//! it ends — measured on odin's pcsc-lite, 2026-10-14 (`future/0259`): a
//! fresh SHARED connect waited 10.0 s and a plain SELECT on an open
//! connection 6.0 s, each exactly the holder's remaining hold, then
//! succeeded, with no `SharingViolation`; `SCardBeginTransaction` waits the
//! same way. So a card held in another client's transaction delays
//! readiness until that transaction ends, inside proxd's deadline, before
//! `ready`, nothing spent. The scan and readiness steps 5–6 are plain
//! commands, each re-selecting PIV, with one bounded retry where another
//! client's applet switch can land between two of them; only SELECT +
//! VERIFY + GENERAL AUTHENTICATE, after `ready`, run in one transaction, so
//! no other client can land between the VERIFY and the signature it
//! authorizes (#643's review, the operator's rulings 2026-10-14).

use std::ffi::{CStr, CString};

use crate::apdu;

/// Why an exchange (or the service) failed, by what the helper does about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardError {
    /// The smart-card service cannot be reached, or refused this caller.
    Unavailable,
    /// Another process holds the card exclusively.
    Busy,
    /// The card left the reader.
    Removed,
    /// The card was reset, unpowered or stopped answering under us — still
    /// in the reader (another client's reset is the common cause).
    Reset,
    /// A response this module will not read: no status word, over the size
    /// bound, or a chaining loop.
    Malformed,
    /// Any other service or reader fault.
    Other,
}

/// One command APDU out, the raw response (data + status word) back.
pub(crate) trait Transmit {
    fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>, CardError>;
}

/// A connected card.
pub(crate) trait Card: Transmit {
    /// Run `f` inside one exclusive transaction, so no other client's SELECT
    /// can land between a VERIFY and the GENERAL AUTHENTICATE it authorizes.
    fn transaction<R>(&mut self, f: impl FnOnce(&mut dyn Transmit) -> R) -> Result<R, CardError>;
    /// Reconnect a handle another client's reset left stale
    /// (`SCardReconnect`: shared, the card left as it is).
    fn reconnect(&mut self) -> Result<(), CardError>;
}

/// Run `f` in one transaction AFTER the PIN prompt. The card was shared
/// while the person typed, and another client's reset leaves our handle
/// answering `SCARD_W_RESET_CARD` until it reconnects: a reset at the begin
/// is reconnected ONCE and the transaction begun again (#644's delta
/// review). The begin is the only thing retried — a transaction that began
/// has run `f`, so `f` runs at most once.
pub(crate) fn transaction_after_prompt<C: Card, R>(
    card: &mut C,
    mut f: impl FnMut(&mut dyn Transmit) -> R,
) -> Result<R, CardError> {
    match card.transaction(&mut f) {
        Err(CardError::Reset) => {
            card.reconnect()?;
            card.transaction(f)
        }
        done => done,
    }
}

/// The smart-card service: its readers, and a SHARED connection to one.
pub(crate) trait Cards {
    type Card: Card;
    /// Every reader; none attached is an empty list, not an error.
    fn readers(&mut self) -> Result<Vec<CString>, CardError>;
    fn connect(&mut self, reader: &CStr) -> Result<Self::Card, CardError>;
}

/// The longest response one command may return, `61xx` chaining included:
/// the attestation crate's DER bound plus the object's TLV framing.
pub(crate) const MAX_RESPONSE_BYTES: usize =
    proxenos_piv_attestation::MAX_ATTESTATION_DER_BYTES + 256;

/// The most GET RESPONSE rounds one command may take (each returns up to 256
/// bytes, so [`MAX_RESPONSE_BYTES`] needs at most 65).
const MAX_CHAINED: usize = 80;

/// A response, chaining resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Response {
    pub(crate) data: Vec<u8>,
    pub(crate) sw: u16,
}

impl Response {
    pub(crate) fn ok(&self) -> bool {
        self.sw == apdu::SW_OK
    }
}

/// Send `command` and follow `61xx` with GET RESPONSE, bounded in bytes and in
/// rounds. The command itself is sent once and never copied (a VERIFY carries
/// the PIN).
pub(crate) fn exchange<T: Transmit + ?Sized>(
    card: &mut T,
    command: &[u8],
) -> Result<Response, CardError> {
    let mut data = Vec::new();
    let mut raw = card.transmit(command)?;
    for round in 0..=MAX_CHAINED {
        let (chunk, sw) = apdu::split_status(&raw).ok_or(CardError::Malformed)?;
        if data.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(CardError::Malformed);
        }
        data.extend_from_slice(chunk);
        if sw >> 8 != 0x61 {
            return Ok(Response { data, sw });
        }
        if round == MAX_CHAINED {
            break;
        }
        raw = card.transmit(&apdu::get_response(sw as u8))?;
    }
    Err(CardError::Malformed)
}

/// Why no card was opened — readiness steps 1–3, in their strings' order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenFailure {
    /// `smartcard_unavailable`.
    Unavailable,
    /// `token_absent`: no reader answered the enrolled serial.
    Absent,
    /// `token_busy`: no reader answered it, and one or more was held.
    Busy,
}

/// The reader holding `serial`, connected SHARED with PIV selected. A reader
/// whose card has no PIV application (SELECT not `9000`), no serial, or an
/// unreadable answer is skipped; one that is held or errors mid-identification
/// counts as busy (a service that drops away is `smartcard_unavailable`, as at
/// connect), so a held enrolled token reads `token_busy`, never `token_absent`.
pub(crate) fn open_pinned<C: Cards>(cards: &mut C, serial: u32) -> Result<C::Card, OpenFailure> {
    let readers = cards.readers().map_err(|_| OpenFailure::Unavailable)?;
    let mut busy = false;
    for reader in readers.into_iter().filter(|r| is_yubico_reader(r)) {
        let mut card = match cards.connect(&reader) {
            Ok(card) => card,
            Err(CardError::Unavailable) => return Err(OpenFailure::Unavailable),
            Err(CardError::Busy | CardError::Other) => {
                busy = true;
                continue;
            }
            // A mute or unpowered card cannot be identified, and may be any
            // card (one left in a laptop's reader): skipped, so it never
            // turns an unplugged token into `token_busy`.
            Err(CardError::Removed | CardError::Reset | CardError::Malformed) => continue,
        };
        match identify(&mut card) {
            Ok(Some(found)) if found == serial => return Ok(card),
            // Not ours, or nothing this module can read (a card that answers
            // with no status word): skipped, never `token_busy`.
            Ok(_) | Err(CardError::Removed | CardError::Malformed) => {}
            Err(CardError::Unavailable) => return Err(OpenFailure::Unavailable),
            // Held, reset mid-identification, or another PC/SC fault: it may
            // be the enrolled token, held by someone else.
            Err(CardError::Busy | CardError::Reset | CardError::Other) => busy = true,
        }
        // Dropped here: disconnected LeaveCard, never reset.
    }
    Err(if busy {
        OpenFailure::Busy
    } else {
        OpenFailure::Absent
    })
}

/// Whether a PC/SC reader name is a Yubico device's: pcsc-lite's CCID driver
/// names a YubiKey's reader from its USB product string, `Yubico YubiKey
/// <interfaces>` (7.0 recorded `Yubico YubiKey FIDO+CCID` and `Yubico YubiKey
/// OTP+FIDO+CCID`). Compared WITH case, on purpose: the YubiKey 4 and NEO
/// spell it `Yubikey`, and neither can be the enrolled token (`enroll` needs
/// GET METADATA, firmware 5.3), so they are never sent a command — querying
/// them would only move a second key's selected applet under scdaemon on
/// every ask (#643's delta review, the operator's ruling 2026-10-14).
pub(crate) fn is_yubico_reader(name: &CStr) -> bool {
    name.to_bytes().starts_with(b"Yubico YubiKey")
}

/// SELECT PIV + GET SERIAL: the token's serial, or `None` when the card has
/// no PIV application or no readable serial. On a shared connection another
/// client (scdaemon selecting OpenPGP) can land between the two, so a SELECT
/// that answers but a serial that does not is asked once more before the
/// card counts as serial-less — bounded, and never a wait (#643's review).
fn identify<T: Transmit + ?Sized>(card: &mut T) -> Result<Option<u32>, CardError> {
    for _ in 0..2 {
        if !exchange(card, &apdu::select())?.ok() {
            return Ok(None);
        }
        let serial = exchange(card, &apdu::get_serial())?;
        if let Some(serial) = serial
            .ok()
            .then(|| apdu::parse_serial(&serial.data))
            .flatten()
        {
            return Ok(Some(serial));
        }
    }
    // A PIV card with no serial (not a YubiKey): skipped, never busy.
    Ok(None)
}

/// PC/SC through `pcsc` (pcsc-lite's `libpcsclite.so.1` and pcscd). No
/// `unsafe` here: the FFI is `pcsc-sys`'s.
#[cfg(target_os = "linux")]
pub(crate) mod pcsc_cards {
    use std::ffi::{CStr, CString};

    use pcsc::{Context, Disposition, Error, Protocols, Scope, ShareMode};

    use super::{Card, CardError, Cards, Transmit};

    pub(crate) struct PcscCards(Context);

    impl PcscCards {
        /// `SCardEstablishContext`: fails when pcscd is absent or refuses
        /// this caller (polkit, 7.0 G3).
        pub(crate) fn establish() -> Result<Self, CardError> {
            Context::establish(Scope::User)
                .map(Self)
                .map_err(|_| CardError::Unavailable)
        }
    }

    impl Cards for PcscCards {
        type Card = PcscCard;

        fn readers(&mut self) -> Result<Vec<CString>, CardError> {
            match self.0.list_readers_owned() {
                Ok(readers) => Ok(readers),
                Err(Error::NoReadersAvailable) => Ok(Vec::new()),
                Err(e) => Err(map(e)),
            }
        }

        fn connect(&mut self, reader: &CStr) -> Result<PcscCard, CardError> {
            self.0
                .connect(reader, ShareMode::Shared, Protocols::ANY)
                .map(|card| PcscCard(Some(card)))
                .map_err(map)
        }
    }

    /// A connected card, disconnected with `LeaveCard` on drop: `pcsc`'s own
    /// drop RESETS the card, which would clear another client's state on a
    /// reader whose serial was not ours.
    pub(crate) struct PcscCard(Option<pcsc::Card>);

    impl Drop for PcscCard {
        fn drop(&mut self) {
            if let Some(card) = self.0.take()
                && let Err((card, _)) = card.disconnect(Disposition::LeaveCard)
            {
                // Never the resetting drop: the handle dies with the process.
                std::mem::forget(card);
            }
        }
    }

    fn transmit(card: &pcsc::Card, apdu: &[u8]) -> Result<Vec<u8>, CardError> {
        // Short APDUs only: at most 256 data bytes + the status word per
        // response, the rest chained with `61xx` by `exchange`.
        let mut buf = [0u8; pcsc::MAX_BUFFER_SIZE];
        card.transmit(apdu, &mut buf)
            .map(<[u8]>::to_vec)
            .map_err(map)
    }

    impl Transmit for PcscCard {
        fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>, CardError> {
            transmit(self.0.as_ref().ok_or(CardError::Other)?, apdu)
        }
    }

    struct InTransaction<'a>(&'a pcsc::Card);

    impl Transmit for InTransaction<'_> {
        fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>, CardError> {
            transmit(self.0, apdu)
        }
    }

    impl Card for PcscCard {
        fn transaction<R>(
            &mut self,
            f: impl FnOnce(&mut dyn Transmit) -> R,
        ) -> Result<R, CardError> {
            let card = self.0.as_mut().ok_or(CardError::Other)?;
            let tx = card.transaction().map_err(map)?;
            let result = f(&mut InTransaction(&tx));
            // The transaction's drop ends it with `LeaveCard`.
            drop(tx);
            Ok(result)
        }

        fn reconnect(&mut self) -> Result<(), CardError> {
            self.0
                .as_mut()
                .ok_or(CardError::Other)?
                .reconnect(ShareMode::Shared, Protocols::ANY, Disposition::LeaveCard)
                .map_err(map)
        }
    }

    fn map(e: Error) -> CardError {
        match e {
            Error::NoService | Error::ServiceStopped | Error::InvalidHandle | Error::NoAccess => {
                CardError::Unavailable
            }
            Error::SharingViolation => CardError::Busy,
            Error::NoSmartcard
            | Error::RemovedCard
            | Error::ReaderUnavailable
            | Error::UnknownReader => CardError::Removed,
            Error::ResetCard | Error::UnpoweredCard | Error::UnresponsiveCard => CardError::Reset,
            Error::InsufficientBuffer => CardError::Malformed,
            _ => CardError::Other,
        }
    }
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
