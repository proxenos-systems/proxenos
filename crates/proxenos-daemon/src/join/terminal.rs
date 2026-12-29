// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The terminal that `proxd join` reads: a block pasted on standard input, and the
//! person's answers to its prompts.
//!
//! **The block.** In its line mode a terminal keeps only so much of one line
//! (measured: 1023 bytes on macOS, where a longer line never arrives, and 4095 on
//! Linux, where the rest is cut), and a block has the whole member list on one line.
//! So on Unix the line mode is off while a block is read, and the end key and the
//! interrupt key, as this terminal has them set, are found among the bytes. The
//! terminal is put back on every way out except a kill.
//!
//! **An answer** is only what is typed after its prompt is shown. What comes after
//! the end key is dropped, and so is what waits before each prompt, until nothing
//! has come for half a second: a paste arrives in pieces.
//!
//! On Windows the line mode stays on while a block is read, and what still waits in
//! the console is dropped when a join that read a block ends, except by Ctrl-C.

use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result};

/// How long the terminal must be quiet before what waits in it counts as dropped,
/// in tenths of a second (the unit of Unix' `VTIME`).
const QUIET_TENTHS: u8 = 5;

/// The person ended the join at the terminal, before anything was changed.
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cancelled. Nothing was installed or removed.")
    }
}

impl std::error::Error for Cancelled {}

/// A failed read's error: [`Cancelled`] alone, or the cause under `what`.
pub fn read_error(e: std::io::Error, what: String) -> anyhow::Error {
    if e.get_ref().is_some_and(|cause| cause.is::<Cancelled>()) {
        Cancelled.into()
    } else {
        anyhow::Error::new(e).context(what)
    }
}

/// Standard input, for the block of `proxd join -`.
pub fn stdin() -> Box<dyn Read> {
    #[cfg(unix)]
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        return Box::new(keys::Block::new(std::io::stdin(), std::io::stderr()));
    }
    #[cfg(windows)]
    let stdin = keys::Block::default();
    #[cfg(not(windows))]
    let stdin = std::io::stdin();
    Box::new(stdin)
}

/// The confirmation's terminal on this platform: the controlling terminal,
/// never standard input (which may carry the pasted block). `Ok(None)` when
/// there is none.
pub fn terminal_prompt(prompt: &str) -> Result<Option<String>> {
    #[cfg(unix)]
    let (input, output) = (Path::new("/dev/tty"), Path::new("/dev/tty"));
    #[cfg(windows)]
    let (input, output) = (Path::new("CONIN$"), Path::new("CONOUT$"));
    prompt_on(input, output, prompt)
}

pub(super) fn prompt_on(input: &Path, output: &Path, prompt: &str) -> Result<Option<String>> {
    use std::io::BufRead as _;
    let Ok(read) = std::fs::File::open(input) else {
        return Ok(None);
    };
    let Ok(mut write) = std::fs::OpenOptions::new().write(true).open(output) else {
        return Ok(None);
    };
    keys::drop_waiting(&read).map_err(|e| read_error(e, "read the terminal".into()))?;
    write.write_all(prompt.as_bytes())?;
    write.flush()?;
    let mut line = String::new();
    std::io::BufReader::new(read)
        .read_line(&mut line)
        .context("read the terminal")?;
    Ok(Some(line))
}

#[cfg(windows)]
mod keys {
    use std::io::{Read, Result};
    use std::os::windows::io::AsHandle;
    use std::time::Duration;

    use super::QUIET_TENTHS;

    /// Standard input as the block's input. If it was read, what still waits in the
    /// console is dropped with it, when the join ends. An error there is ignored (it
    /// comes at once if this is no console): the join has ended as it did.
    #[derive(Default)]
    pub struct Block {
        was_read: bool,
    }

    impl Read for Block {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
            self.was_read = true;
            std::io::stdin().read(buf)
        }
    }

    impl Drop for Block {
        fn drop(&mut self) {
            if self.was_read {
                let _ = drop_waiting(std::io::stdin());
            }
        }
    }

    /// Drop what was typed or pasted before a prompt.
    pub fn drop_waiting(console: impl AsHandle) -> Result<()> {
        let quiet = Duration::from_millis(100 * u64::from(QUIET_TENTHS));
        proxenos_ipc::drop_waiting_console_input(console, quiet)
    }
}

#[cfg(unix)]
pub(super) mod keys {
    use std::io::{Error, Read, Result, Write};
    use std::os::fd::{AsFd, BorrowedFd};

    use rustix::termios::{
        LocalModes, OptionalActions, QueueSelector, SpecialCodeIndex, Termios, tcflush, tcgetattr,
        tcsetattr,
    };

    use super::{Cancelled, QUIET_TENTHS};
    use crate::join::intake::MAX_INPUT_BYTES;

    /// A terminal as the block's input: read whole at the first read. `ready` is
    /// told when to paste.
    pub struct Block<F, W> {
        tty: F,
        ready: W,
        read: Option<std::io::Cursor<Vec<u8>>>,
    }

    impl<F: AsFd, W: Write> Block<F, W> {
        pub fn new(tty: F, ready: W) -> Self {
            Block {
                tty,
                ready,
                read: None,
            }
        }
    }

    impl<F: AsFd, W: Write> Read for Block<F, W> {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
            let block = match self.read.take() {
                Some(block) => block,
                None => std::io::Cursor::new(read_block(self.tty.as_fd(), &mut self.ready)?),
            };
            self.read.insert(block).read(buf)
        }
    }

    fn ready_line(end_key: u8) -> String {
        let key = match end_key {
            1..=26 => format!("Ctrl-{}", char::from(end_key + b'@')),
            _ => "the end key".to_string(),
        };
        format!("Paste the join block, then press {key}.\n")
    }

    fn read_block(tty: BorrowedFd<'_>, ready: &mut impl Write) -> Result<Vec<u8>> {
        let mode = KeyMode::enter(tty)?;
        let end = mode.saved.special_codes[SpecialCodeIndex::VEOF];
        let _ = ready.write_all(ready_line(end).as_bytes());
        let mut block = Vec::new();
        let mut piece = [0; 4096];
        // Past the bound the intake refuses the block.
        while block.len() as u64 <= MAX_INPUT_BYTES {
            let came = mode.read(&mut piece)?;
            if came == 0 {
                return Ok(block); // the terminal was closed
            }
            let came = &piece[..came];
            let key = came
                .iter()
                .position(|b| mode.is(SpecialCodeIndex::VEOF, *b) || mode.interrupts(*b));
            block.extend_from_slice(&came[..key.unwrap_or(came.len())]);
            if let Some(key) = key {
                mode.drop_until_quiet(came[key..].iter().any(|b| mode.interrupts(*b)))?;
                return Ok(block);
            }
        }
        mode.drop_until_quiet(false)?;
        Ok(block)
    }

    /// Drop what was typed or pasted before a prompt.
    pub fn drop_waiting(tty: impl AsFd) -> Result<()> {
        KeyMode::enter(tty.as_fd())?.drop_until_quiet(false)
    }

    /// The terminal with its line mode and its signal keys off, put back when
    /// this drops.
    struct KeyMode<'a> {
        tty: BorrowedFd<'a>,
        saved: Termios,
    }

    impl<'a> KeyMode<'a> {
        fn enter(tty: BorrowedFd<'a>) -> Result<Self> {
            let mode = KeyMode {
                tty,
                saved: tcgetattr(tty)?,
            };
            mode.wait_for(1, 0)?;
            Ok(mode)
        }

        /// A read waits for `least` bytes, or for `tenths` of a second.
        fn wait_for(&self, least: u8, tenths: u8) -> Result<()> {
            let mut keys = self.saved.clone();
            keys.local_modes
                .remove(LocalModes::ICANON | LocalModes::ISIG);
            keys.special_codes[SpecialCodeIndex::VMIN] = least;
            keys.special_codes[SpecialCodeIndex::VTIME] = tenths;
            Ok(tcsetattr(self.tty, OptionalActions::Now, &keys)?)
        }

        fn read(&self, buf: &mut [u8]) -> Result<usize> {
            Ok(rustix::io::retry_on_intr(|| {
                rustix::io::read(self.tty, &mut *buf)
            })?)
        }

        /// Whether `byte` is this key as the terminal has it set; a key that is
        /// switched off reads as 0 on Linux and 0xff on macOS.
        fn is(&self, key: SpecialCodeIndex, byte: u8) -> bool {
            let set = self.saved.special_codes[key];
            byte == set && !matches!(set, 0 | 0xff)
        }

        fn interrupts(&self, byte: u8) -> bool {
            self.is(SpecialCodeIndex::VINTR, byte)
        }

        /// Everything is dropped first, also after the interrupt key: what is
        /// left in the terminal would go to the person's shell.
        fn drop_until_quiet(&self, mut cancelled: bool) -> Result<()> {
            self.wait_for(0, QUIET_TENTHS)?;
            let mut piece = [0; 4096];
            loop {
                let came = self.read(&mut piece)?;
                if came == 0 {
                    break;
                }
                cancelled |= piece[..came].iter().any(|b| self.interrupts(*b));
            }
            if cancelled {
                return Err(Error::other(Cancelled));
            }
            Ok(())
        }
    }

    impl Drop for KeyMode<'_> {
        fn drop(&mut self) {
            let _ = tcflush(self.tty, QueueSelector::IFlush);
            let _ = tcsetattr(self.tty, OptionalActions::Now, &self.saved);
        }
    }
}
