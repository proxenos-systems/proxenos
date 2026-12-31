// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What waits in a Windows console's input, dropped before a person is asked a
//! question, and when `proxd join` ends: an answer is then what is typed after the
//! question is shown. Its Unix twin is in the daemon (`join/terminal.rs`).

use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Console::{
    GetNumberOfConsoleInputEvents, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW,
};

/// The pause between two looks at an empty input.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// Read and drop the console's waiting input until no key has been pressed for
/// `quiet`. The mouse and the window's focus write there too; they do not count.
/// The last look finds nothing, however long the pause before it was. `console` is
/// open for reading.
pub fn drop_waiting_console_input(console: impl AsHandle, quiet: Duration) -> io::Result<()> {
    let handle: HANDLE = console.as_handle().as_raw_handle();
    let mut last_key = Instant::now();
    loop {
        let mut waiting = 0;
        // SAFETY: `handle` is open as long as `console` is here, and `waiting` is
        // writable for the call. A handle that is no console's fails the call.
        if unsafe { GetNumberOfConsoleInputEvents(handle, &mut waiting) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if waiting == 0 {
            if last_key.elapsed() >= quiet {
                return Ok(());
            }
            std::thread::sleep(LOOK_AGAIN);
            continue;
        }
        // SAFETY: a record is plain integers, for which zero is a value.
        let mut records: [INPUT_RECORD; 128] = unsafe { std::mem::zeroed() };
        let mut came = 0;
        // SAFETY: `records` has room for the count given, and both pointers are
        // writable for the call, which does not wait: a record is there.
        let read = unsafe {
            ReadConsoleInputW(
                handle,
                records.as_mut_ptr(),
                records.len() as u32,
                &mut came,
            )
        };
        if read == 0 {
            return Err(io::Error::last_os_error());
        }
        if records[..came as usize].iter().any(is_a_key_press) {
            last_key = Instant::now();
        }
    }
}

fn is_a_key_press(record: &INPUT_RECORD) -> bool {
    // SAFETY: `KEY_EVENT` names the member that the console filled in.
    u32::from(record.EventType) == KEY_EVENT && unsafe { record.Event.KeyEvent }.bKeyDown != 0
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows_sys::Win32::System::Console::{
        AllocConsole, FOCUS_EVENT, FOCUS_EVENT_RECORD, FreeConsole, GetStdHandle, INPUT_RECORD_0,
        KEY_EVENT_RECORD, KEY_EVENT_RECORD_0, PeekConsoleInputW, STD_ERROR_HANDLE,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle, WriteConsoleInputW,
    };

    use super::*;

    const QUIET: Duration = Duration::from_millis(500);

    /// A console of this process's own, with the test's output left where it was.
    fn own_console() -> File {
        let kept = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            // SAFETY: plain calls; the handles are only put back.
            .map(|which| (which, unsafe { GetStdHandle(which) }));
        // SAFETY: plain calls with no pointer.
        let made = unsafe {
            FreeConsole();
            AllocConsole()
        };
        for (which, handle) in kept {
            // SAFETY: the handle that this process had there.
            unsafe { SetStdHandle(which, handle) };
        }
        assert_ne!(made, 0, "INSTRUMENT: {}", io::Error::last_os_error());
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("CONIN$")
            .expect("INSTRUMENT: the console's input")
    }

    fn write(console: &File, record: INPUT_RECORD) {
        let mut done = 0;
        // SAFETY: one record, and `done` is writable for the call.
        let wrote = unsafe { WriteConsoleInputW(console.as_raw_handle(), &record, 1, &mut done) };
        assert!(wrote != 0 && done == 1, "INSTRUMENT: a record is written");
    }

    fn press(console: &File, text: &str) {
        for unit in text.encode_utf16() {
            for down in [1, 0] {
                let key = KEY_EVENT_RECORD {
                    bKeyDown: down,
                    wRepeatCount: 1,
                    wVirtualKeyCode: 0,
                    wVirtualScanCode: 0,
                    uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                    dwControlKeyState: 0,
                };
                write(
                    console,
                    INPUT_RECORD {
                        EventType: KEY_EVENT as u16,
                        Event: INPUT_RECORD_0 { KeyEvent: key },
                    },
                );
            }
        }
    }

    fn a_key_waits(console: &File) -> bool {
        // SAFETY: as in `drop_waiting_console_input`; a peek never waits.
        let (records, came) = unsafe {
            let mut records: [INPUT_RECORD; 128] = std::mem::zeroed();
            let mut came = 0;
            let peeked = PeekConsoleInputW(
                console.as_raw_handle(),
                records.as_mut_ptr(),
                records.len() as u32,
                &mut came,
            );
            assert_ne!(peeked, 0, "INSTRUMENT: a look at the input");
            (records, came)
        };
        records[..came as usize].iter().any(is_a_key_press)
    }

    /// Keys that wait, and keys that come while it is not quiet yet, are dropped, also
    /// when the quiet time is over at the first look; other records do not hold it up;
    /// and a file that is no console is an error. One test, because a process has one
    /// console.
    #[test]
    fn waiting_keys_are_dropped_until_the_console_is_quiet() {
        let console = own_console();
        press(&console, "one\r");
        assert!(a_key_waits(&console), "INSTRUMENT: keys wait");
        std::thread::scope(|scope| {
            let late = scope.spawn(|| {
                for _ in 0..4 {
                    std::thread::sleep(Duration::from_millis(200));
                    press(&console, "more\r");
                }
            });
            drop_waiting_console_input(&console, QUIET).unwrap();
            assert!(late.is_finished(), "it was not quiet yet");
        });
        assert!(!a_key_waits(&console), "a key is left");
        press(&console, "last\r");
        drop_waiting_console_input(&console, Duration::ZERO).unwrap();
        assert!(!a_key_waits(&console), "it ended without a look");

        let done = AtomicBool::new(false);
        let began = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(10) {
                    let focus = FOCUS_EVENT_RECORD { bSetFocus: 1 };
                    write(
                        &console,
                        INPUT_RECORD {
                            EventType: FOCUS_EVENT as u16,
                            Event: INPUT_RECORD_0 { FocusEvent: focus },
                        },
                    );
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            drop_waiting_console_input(&console, QUIET).unwrap();
            done.store(true, Ordering::Relaxed);
        });
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "only keys count, not the window's focus"
        );

        let file = tempfile::tempfile().unwrap();
        drop_waiting_console_input(&file, QUIET).expect_err("no console");
    }
}
