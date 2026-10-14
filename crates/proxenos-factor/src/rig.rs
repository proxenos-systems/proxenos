// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The test rig: the second implementer of each transport seam. It replays
//! the PC/SC exchanges the 7.0 spike recorded (`tests/vectors/
//! recorded-7.0.json`), checks every command the helper sends against the
//! script, and advances a fake clock by each exchange's recorded time, so the
//! sign loop's touch-window floor is judged on measured durations.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::card::{Card, CardError, Cards, Transmit};
use crate::protocol::{Failure, hex, unhex};
use crate::sign::{Desktop, PinEntry};

/// One scripted exchange: the command expected (VERIFY: its 5-byte header
/// only — the PIN data is captured, never scripted), the raw response, and
/// how long the card took.
#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub(crate) cmd: Vec<u8>,
    pub(crate) resp: Result<Vec<u8>, CardError>,
    pub(crate) took: Duration,
}

impl Step {
    pub(crate) fn sw(cmd: &[u8], resp_hex: &str, took: Duration) -> Self {
        Self {
            cmd: cmd.to_vec(),
            resp: Ok(unhex(resp_hex).expect("hex")),
            took,
        }
    }

    pub(crate) fn error(cmd: &[u8], error: CardError) -> Self {
        Self {
            cmd: cmd.to_vec(),
            resp: Err(error),
            took: Duration::ZERO,
        }
    }
}

/// The recorded exchanges of one named command, as steps.
pub(crate) fn recorded(name: &str) -> Vec<Step> {
    static LIBRARY: OnceLock<serde_json::Value> = OnceLock::new();
    let library = LIBRARY.get_or_init(|| {
        serde_json::from_str(include_str!("../tests/vectors/recorded-7.0.json"))
            .expect("vector JSON")
    });
    library["exchanges"][name]["exchanges"]
        .as_array()
        .unwrap_or_else(|| panic!("no recorded exchange {name}"))
        .iter()
        .map(|x| Step {
            cmd: unhex(x["cmd"].as_str().expect("cmd")).expect("cmd hex"),
            resp: Ok(unhex(x["resp"].as_str().expect("resp")).expect("resp hex")),
            took: Duration::from_micros(x["us"].as_u64().expect("us")),
        })
        .collect()
}

/// The one recorded exchange of `name` (panics if it chained).
pub(crate) fn recorded_one(name: &str) -> Step {
    let mut steps = recorded(name);
    assert_eq!(steps.len(), 1, "{name} chained");
    steps.remove(0)
}

/// A fake clock: `now()` is a fixed origin plus what the card has taken.
#[derive(Clone)]
pub(crate) struct Clock {
    origin: Instant,
    elapsed: Rc<Cell<Duration>>,
}

impl Clock {
    pub(crate) fn new() -> Self {
        Self {
            origin: Instant::now(),
            elapsed: Rc::default(),
        }
    }

    pub(crate) fn now(&self) -> Instant {
        self.origin + self.elapsed.get()
    }

    pub(crate) fn advance(&self, by: Duration) {
        self.elapsed.set(self.elapsed.get() + by);
    }
}

/// What a card saw: whether it was connected, every command sent (VERIFY's
/// PIN data included, for the test to check), and which transaction each was
/// inside.
#[derive(Debug, Default)]
pub(crate) struct Sent {
    /// [`ReplayCards::connect`] handed this card out.
    pub(crate) connected: bool,
    /// Each command, with the 1-based number of the transaction it was
    /// sent inside (`None`: outside any).
    pub(crate) commands: Vec<(Vec<u8>, Option<usize>)>,
    pub(crate) transactions: usize,
    /// [`Card::reconnect`] calls.
    pub(crate) reconnects: usize,
}

impl Sent {
    pub(crate) fn instructions(&self) -> Vec<u8> {
        self.commands.iter().map(|(c, _)| c[1]).collect()
    }
}

/// A replayed card: each command must match the next step.
pub(crate) struct ReplayCard {
    steps: VecDeque<Step>,
    clock: Clock,
    sent: Rc<RefCell<Sent>>,
    in_transaction: Option<usize>,
    /// When set, every transaction fails to begin with this error.
    transaction_error: Option<CardError>,
    /// When set, the NEXT transaction alone fails to begin with it.
    next_transaction_error: Option<CardError>,
}

impl ReplayCard {
    pub(crate) fn new(steps: Vec<Step>, clock: &Clock) -> (Self, Rc<RefCell<Sent>>) {
        let sent = Rc::new(RefCell::new(Sent::default()));
        let card = Self {
            steps: steps.into(),
            clock: clock.clone(),
            sent: Rc::clone(&sent),
            in_transaction: None,
            transaction_error: None,
            next_transaction_error: None,
        };
        (card, sent)
    }

    /// Make every transaction fail to begin (another client holding one).
    pub(crate) fn fail_transactions(&mut self, error: CardError) {
        self.transaction_error = Some(error);
    }

    /// Make the next transaction alone fail to begin (another client's
    /// reset while the PIN was asked for).
    pub(crate) fn fail_next_transaction(&mut self, error: CardError) {
        self.next_transaction_error = Some(error);
    }

    /// Every scripted step was consumed.
    pub(crate) fn assert_done(&self) {
        assert!(self.steps.is_empty(), "unsent steps: {:?}", self.steps);
    }
}

impl Transmit for ReplayCard {
    fn transmit(&mut self, apdu: &[u8]) -> Result<Vec<u8>, CardError> {
        self.sent
            .borrow_mut()
            .commands
            .push((apdu.to_vec(), self.in_transaction));
        let step = self
            .steps
            .pop_front()
            .unwrap_or_else(|| panic!("unscripted command {}", hex(apdu)));
        let matches = if step.cmd.len() == 5 && step.cmd[1] == 0x20 {
            apdu.starts_with(&step.cmd)
        } else {
            apdu == step.cmd.as_slice()
        };
        assert!(matches, "sent {}, scripted {}", hex(apdu), hex(&step.cmd));
        self.clock.advance(step.took);
        step.resp
    }
}

impl Card for ReplayCard {
    fn transaction<R>(&mut self, f: impl FnOnce(&mut dyn Transmit) -> R) -> Result<R, CardError> {
        if let Some(error) = self
            .transaction_error
            .or(self.next_transaction_error.take())
        {
            return Err(error);
        }
        let number = {
            let mut sent = self.sent.borrow_mut();
            sent.transactions += 1;
            sent.transactions
        };
        self.in_transaction = Some(number);
        let result = f(self);
        self.in_transaction = None;
        Ok(result)
    }

    fn reconnect(&mut self) -> Result<(), CardError> {
        self.sent.borrow_mut().reconnects += 1;
        Ok(())
    }
}

impl Drop for ReplayCard {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.assert_done();
        }
    }
}

/// One reader: its name, and its scripted card or connect error.
pub(crate) type Reader = (CString, Result<ReplayCard, CardError>);

/// The smart-card service: its readers, or the listing's error.
pub(crate) struct ReplayCards {
    pub(crate) readers: Result<Vec<Reader>, CardError>,
}

impl ReplayCards {
    pub(crate) fn one(card: ReplayCard) -> Self {
        Self {
            readers: Ok(vec![(c"Yubico YubiKey FIDO+CCID".to_owned(), Ok(card))]),
        }
    }
}

impl Cards for ReplayCards {
    type Card = ReplayCard;

    fn readers(&mut self) -> Result<Vec<CString>, CardError> {
        match &self.readers {
            Ok(readers) => Ok(readers.iter().map(|(name, _)| name.clone()).collect()),
            Err(e) => Err(*e),
        }
    }

    fn connect(&mut self, reader: &CStr) -> Result<ReplayCard, CardError> {
        let readers = self.readers.as_mut().expect("listed");
        let i = readers
            .iter()
            .position(|(name, _)| name.as_c_str() == reader)
            .expect("a listed reader");
        let card = readers.remove(i).1;
        if let Ok(card) = &card {
            card.sent.borrow_mut().connected = true;
        }
        card
    }
}

/// The fake desktop: a scripted readiness answer and PIN entry, and what it
/// was asked.
pub(crate) struct FakeDesktop {
    pub(crate) in_reach: Result<(), Failure>,
    pub(crate) entry: Option<PinEntry>,
    pub(crate) asked: Option<String>,
}

impl FakeDesktop {
    pub(crate) fn entering(pin: &[u8]) -> Self {
        Self {
            in_reach: Ok(()),
            entry: Some(PinEntry::Entered(Zeroizing::new(pin.to_vec()))),
            asked: None,
        }
    }
}

impl Desktop for FakeDesktop {
    fn prompt_in_reach(&mut self) -> Result<(), Failure> {
        self.in_reach
    }

    fn ask_pin(&mut self, sheet: &str) -> PinEntry {
        self.asked = Some(sheet.to_owned());
        self.entry.take().expect("asked once")
    }
}

/// A fake program for the prompt and session tests: a `#!/bin/sh` script at
/// `dir/name`, executable.
#[cfg(unix)]
pub(crate) fn script(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}
