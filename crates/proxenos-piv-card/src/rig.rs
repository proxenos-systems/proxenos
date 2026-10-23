// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The replay rig (feature `rig`): the second implementer of each transport
//! seam. It replays the PC/SC exchanges the 7.0 spike recorded
//! (`tests/vectors/recorded-7.0.json`), checks every command a helper sends
//! against the script, and advances a fake clock by each exchange's recorded
//! time, so the sign loop's touch-window floor is judged on measured
//! durations. `proxenos-factor`'s tests use it through their own rig, beside
//! its fake desktop.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::card::{Card, CardError, Cards, Transmit};

/// The SHA-256 of 7.0's G1 request (`M7.0-g1-vector.txt`).
pub const G1_DIGEST: &str = "d82c409b99d0bc6ae4410ec33e7a384a7092cdd0cba687e1bfacbe2afe8013b1";

/// One scripted exchange: the command expected (VERIFY: its 5-byte header
/// only — the PIN data is captured, never scripted), the raw response, and
/// how long the card took.
#[derive(Debug, Clone)]
pub struct Step {
    pub cmd: Vec<u8>,
    pub resp: Result<Vec<u8>, CardError>,
    pub took: Duration,
}

impl Step {
    pub fn sw(cmd: &[u8], resp_hex: &str, took: Duration) -> Self {
        Self {
            cmd: cmd.to_vec(),
            resp: Ok(unhex(resp_hex).expect("hex")),
            took,
        }
    }

    pub fn error(cmd: &[u8], error: CardError) -> Self {
        Self {
            cmd: cmd.to_vec(),
            resp: Err(error),
            took: Duration::ZERO,
        }
    }
}

/// The recorded exchanges of one named command, as steps.
pub fn recorded(name: &str) -> Vec<Step> {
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
pub fn recorded_one(name: &str) -> Step {
    let mut steps = recorded(name);
    assert_eq!(steps.len(), 1, "{name} chained");
    steps.remove(0)
}

/// A fake clock: `now()` is a fixed origin plus what the card has taken.
#[derive(Clone)]
pub struct Clock {
    origin: Instant,
    elapsed: Rc<Cell<Duration>>,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
            elapsed: Rc::default(),
        }
    }

    pub fn now(&self) -> Instant {
        self.origin + self.elapsed.get()
    }

    pub fn advance(&self, by: Duration) {
        self.elapsed.set(self.elapsed.get() + by);
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

/// What a card saw: whether it was connected, every command sent (VERIFY's
/// PIN data included, for the test to check), and which transaction each was
/// inside.
#[derive(Debug, Default)]
pub struct Sent {
    /// [`ReplayCards::connect`] handed this card out.
    pub connected: bool,
    /// Each command, with the 1-based number of the transaction it was
    /// sent inside (`None`: outside any).
    pub commands: Vec<(Vec<u8>, Option<usize>)>,
    pub transactions: usize,
    /// [`Card::reconnect`] calls.
    pub reconnects: usize,
}

impl Sent {
    pub fn instructions(&self) -> Vec<u8> {
        self.commands.iter().map(|(c, _)| c[1]).collect()
    }
}

/// A replayed card: each command must match the next step.
pub struct ReplayCard {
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
    pub fn new(steps: Vec<Step>, clock: &Clock) -> (Self, Rc<RefCell<Sent>>) {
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
    pub fn fail_transactions(&mut self, error: CardError) {
        self.transaction_error = Some(error);
    }

    /// Make the next transaction alone fail to begin (another client's
    /// reset while the PIN was asked for).
    pub fn fail_next_transaction(&mut self, error: CardError) {
        self.next_transaction_error = Some(error);
    }

    /// Every scripted step was consumed.
    pub fn assert_done(&self) {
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
pub type Reader = (CString, Result<ReplayCard, CardError>);

/// The smart-card service: its readers, or the listing's error.
pub struct ReplayCards {
    pub readers: Result<Vec<Reader>, CardError>,
}

impl ReplayCards {
    pub fn one(card: ReplayCard) -> Self {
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

/// Lowercase hex, for the scripts' failure messages.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The scripts' lowercase hex, as `proxenos-approval/1` spells it; `None`
/// for an odd length or any other character.
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    let (pairs, []) = s.as_bytes().as_chunks::<2>() else {
        return None;
    };
    pairs
        .iter()
        .map(|[hi, lo]| Some(digit(*hi)? << 4 | digit(*lo)?))
        .collect()
}
