// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A join whose block and answers come from a real terminal: a pseudo terminal of
//! the test's own, never the one the test runs in.

use std::io::Read as _;
use std::os::unix::ffi::OsStringExt as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use rustix::termios::{LocalModes, SpecialCodeIndex, tcgetattr, tcsetattr};

use super::join_tests::{OWN, block, coordinator, fp};
use super::rig::{Member, Rig, relay, tree};
use super::terminal::keys::Block;
use super::*;

/// Longer than any wait of the code, so that only a join that hangs meets it.
const HANGS: Duration = Duration::from_secs(10);
/// Longer than the quiet that ends a drop.
const SETTLED: Duration = Duration::from_millis(1200);
/// Shorter than that quiet.
const LATER: Duration = Duration::from_millis(150);

/// Standard error's place: what is written, and whether the line mode was on then.
struct Ready(std::fs::File, Arc<Mutex<Vec<(String, bool)>>>);

impl std::io::Write for Ready {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        let modes = tcgetattr(&self.0)?.local_modes;
        let text_and_mode = (
            String::from_utf8_lossy(text).into_owned(),
            modes.contains(LocalModes::ICANON),
        );
        self.1.lock().unwrap().push(text_and_mode);
        Ok(text.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Terminal {
    person: std::fs::File,
    tty: std::fs::File,
    path: PathBuf,
    shown: Arc<Mutex<Vec<u8>>>,
    ready: Arc<Mutex<Vec<(String, bool)>>>,
}

impl Terminal {
    fn new() -> Terminal {
        use rustix::{fs, pty};
        let person = pty::openpt(pty::OpenptFlags::RDWR | pty::OpenptFlags::NOCTTY).unwrap();
        pty::grantpt(&person).unwrap();
        pty::unlockpt(&person).unwrap();
        let name = pty::ptsname(&person, Vec::new()).unwrap();
        let path = PathBuf::from(std::ffi::OsString::from_vec(name.into_bytes()));
        let flags = fs::OFlags::RDWR | fs::OFlags::NOCTTY;
        let tty = fs::open(&path, flags, fs::Mode::empty()).unwrap();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let (mut screen, all) = (
            std::fs::File::from(person.try_clone().unwrap()),
            shown.clone(),
        );
        std::thread::spawn(move || {
            let mut piece = [0; 4096];
            while let Ok(came @ 1..) = screen.read(&mut piece) {
                all.lock().unwrap().extend_from_slice(&piece[..came]);
            }
        });
        Terminal {
            person: person.into(),
            tty: tty.into(),
            path,
            shown,
            ready: Arc::default(),
        }
    }

    /// Written as a terminal program writes a paste, on its own thread; the parts
    /// come [`LATER`] after each other.
    fn paste(&self, parts: &[&[u8]]) -> std::thread::JoinHandle<()> {
        let mut person = self.person.try_clone().unwrap();
        let parts: Vec<_> = parts.iter().map(|part| part.to_vec()).collect();
        std::thread::spawn(move || {
            for (n, part) in parts.iter().enumerate() {
                if n > 0 {
                    std::thread::sleep(LATER);
                }
                for piece in part.chunks(256) {
                    person.write_all(piece).unwrap();
                }
            }
        })
    }

    fn until(&self, what: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !what() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        what()
    }

    fn line_mode(&self) -> bool {
        let modes = tcgetattr(&self.tty).unwrap().local_modes;
        modes.contains(LocalModes::ICANON)
    }

    fn shows(&self, words: &str) -> bool {
        String::from_utf8_lossy(&self.shown.lock().unwrap()).contains(words)
    }

    fn set_key(&self, key: SpecialCodeIndex, byte: u8) {
        let mut set = tcgetattr(&self.tty).unwrap();
        set.special_codes[key] = byte;
        tcsetattr(&self.tty, rustix::termios::OptionalActions::Now, &set).unwrap();
    }

    /// The settings that the join changes for a while.
    fn settings(&self) -> (LocalModes, Vec<u8>) {
        let set = tcgetattr(&self.tty).unwrap();
        let modes = LocalModes::ICANON | LocalModes::ISIG | LocalModes::ECHO;
        let keys = [
            SpecialCodeIndex::VEOF,
            SpecialCodeIndex::VINTR,
            SpecialCodeIndex::VMIN,
            SpecialCodeIndex::VTIME,
        ];
        let keys = keys.map(|key| set.special_codes[key]);
        (set.local_modes & modes, keys.to_vec())
    }

    /// `proxd join -` at this terminal, on its own thread: its end, when it comes.
    fn join(&self, rig: &Rig, pair: bool, fingerprint: Option<String>) -> mpsc::Receiver<End> {
        let (state_dir, tty) = (rig.state_dir.clone(), self.tty.try_clone().unwrap());
        let path = self.path.clone();
        let ready = Ready(self.tty.try_clone().unwrap(), self.ready.clone());
        let (end, ends) = mpsc::channel();
        std::thread::spawn(move || {
            let given = Given {
                root_fingerprint: fingerprint.as_deref(),
                entitlement_url: pair.then_some("https://entitlement.example.org"),
                managed_suffix: pair.then_some("relay.example.org"),
                confirm_entitlement_host: None,
            };
            let result = join(
                &state_dir,
                &[Input::Stdin],
                &given,
                &mut Block::new(tty, ready),
                &mut |prompt| terminal::prompt_on(&path, &path, prompt),
                &mut Vec::new(),
            );
            let _ = end.send(result.map_err(|e| format!("{e:#}")));
        });
        ends
    }
}

type End = std::result::Result<(), String>;

/// A block whose member list is one line longer than any line mode keeps goes in
/// whole, ended by the terminal's own end key. The person is told to paste once the
/// line mode is off, and by that key. The terminal is put back, and nothing that
/// came after the end key is left in it.
#[test]
fn a_long_block_is_read_whole_from_the_terminal() {
    for (end_key, name) in [(0x04, "Ctrl-D"), (0x05, "Ctrl-E"), (0x1c, "the end key")] {
        let (rig, terminal) = (Rig::new(), Terminal::new());
        terminal.set_key(SpecialCodeIndex::VEOF, end_key);
        let before = terminal.settings();
        let members: Vec<_> = std::iter::once(rig.me.clone())
            .chain((1..20).map(Member::other))
            .collect();
        let list = rig.snapshot(&members, &[]);
        let text = block(&rig.root_pub(), &list, "");
        assert!(text.lines().any(|line| line.len() > 4096));

        let ends = terminal.join(&rig, false, Some(fp(&rig.root_pub())));
        terminal.until(|| !terminal.line_mode());
        let paste = terminal.paste(&[&[text.as_bytes(), &[end_key]].concat(), b"more\r"]);
        ends.recv_timeout(HANGS)
            .expect("the join ends")
            .expect("the join works");
        let line = format!("Paste the join block, then press {name}.\n");
        assert_eq!(*terminal.ready.lock().unwrap(), [(line, false)]);
        paste.join().unwrap();
        std::thread::sleep(LATER);
        assert_eq!(rustix::io::ioctl_fionread(&terminal.tty).unwrap(), 0);
        assert_eq!(std::fs::read(rig.path("snapshot.bin")).unwrap(), list);
        assert_eq!(terminal.settings(), before);
    }
}

/// The terminal's own interrupt key ends the join while it reads the block, also
/// just after the end key, and a refused block ends it too: nothing is changed, and
/// the terminal is put back.
#[test]
fn a_join_that_ends_at_the_block_changes_nothing() {
    let (rig, terminal) = (Rig::new(), Terminal::new());
    terminal.set_key(SpecialCodeIndex::VINTR, 0x18);
    let (files, before) = (tree(&rig.state_dir), terminal.settings());
    let text = block(&rig.root_pub(), &rig.plain_snapshot(), "");
    let half = &text.as_bytes()[..text.len() / 2];
    let cancelled = "Cancelled. Nothing was installed or removed.";
    for (typed, says) in [
        (vec![half, b"\x18"], cancelled),
        (vec![text.as_bytes(), b"\x04", b"\x18"], cancelled),
        (vec![text.as_bytes(), b"\x04\x18"], cancelled),
        (
            vec![&b"not a block\n\x04"[..]],
            "standard input is not a join block",
        ),
    ] {
        let ends = terminal.join(&rig, false, Some(fp(&rig.root_pub())));
        terminal.until(|| !terminal.line_mode());
        terminal.paste(&typed);
        let err = ends
            .recv_timeout(HANGS)
            .expect("the join ends")
            .expect_err(says);
        assert!(err.starts_with(says), "{err}");
        assert_eq!(tree(&rig.state_dir), files, "{says}");
        assert_eq!(terminal.settings(), before, "{says}");
    }
}

/// An answer is only what is typed after its prompt is shown, at both prompts.
#[test]
fn an_answer_is_only_what_is_typed_after_its_prompt() {
    const HOST_PROMPT: &str = "Type the address's host name to go on";
    let (rig, terminal) = (Rig::new(), Terminal::new());
    let files = tree(&rig.state_dir);
    let list = rig.snapshot(&[rig.me.clone(), Member::other(1)], &[relay("own", OWN)]);
    // No line of it is longer than a line mode keeps.
    let text = block(&rig.root_pub(), &list, &coordinator(1, OWN));
    assert!(text.lines().all(|line| line.len() < 1024));
    let right = fp(&rig.root_pub());

    let ends = terminal.join(&rig, true, None);
    terminal.until(|| !terminal.line_mode());
    terminal.paste(&[format!("{text}\x04{right}").as_bytes(), b"\r"]);
    assert!(terminal.until(|| terminal.shows(confirm::PROMPT)));
    std::thread::sleep(SETTLED);
    assert!(!terminal.shows(HOST_PROMPT), "the first prompt still waits");

    terminal.paste(&[format!("{right}\rentitlement.example.org\r").as_bytes()]);
    assert!(terminal.until(|| terminal.shows(HOST_PROMPT)));
    std::thread::sleep(SETTLED);
    assert!(ends.try_recv().is_err(), "the second prompt still waits");

    terminal.paste(&[b"elsewhere.example.org\r"]);
    let err = ends
        .recv_timeout(HANGS)
        .expect("the join ends")
        .expect_err("another host");
    assert!(err.contains("not the host"), "{err}");
    assert_eq!(tree(&rig.state_dir), files);
}
