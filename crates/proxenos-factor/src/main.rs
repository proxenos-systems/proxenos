// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-factor`: the Linux YubiKey PIV approval helper (gortyn/phase-7,
//! decision 3). proxd runs `proxenos-factor sign <factor_file>` from beside
//! its own executable (`approval/runner.rs::helper_file_name_on` maps the
//! `yubikey_piv` kind to it on Linux) and speaks `proxenos-approval/1` with it
//! on stdin/stdout ([`protocol`]).
//!
//! Linux only: elsewhere the binary refuses in one line. The logic below the
//! transport compiles and is tested on every target.

// P7-6: no `unsafe` in this crate (the FFI is `pcsc-sys`'s; CLAUDE.md's
// list of the crates allowed it does not name this one).
#![forbid(unsafe_code)]
// Off Linux only the tests reach the modules.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(unix)]
mod banner;
#[cfg(unix)]
mod desktop;
#[cfg(unix)]
mod enroll;
mod factor_file;
#[cfg(unix)]
mod parent_watch;
#[cfg(unix)]
mod prompt;
mod protocol;
#[cfg(test)]
mod rig;
#[cfg(unix)]
mod session;
mod sign;

use std::process::ExitCode;

// The PIV commands and the PC/SC transport live in `proxenos-piv-card` (7.2b:
// shared with the Mac helper's FFI); the rest of the crate names them here.
use proxenos_piv_card::{apdu, card};

/// What the command line asked: paths stay `OsString` — a factor file or a
/// directory need not be UTF-8 (#647's review, F3) — and only the words are
/// compared as text.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Sign(std::ffi::OsString),
    Enroll {
        dir: std::ffi::OsString,
        serial: u32,
        replace: bool,
    },
}

fn parse_args(args: Vec<std::ffi::OsString>) -> Option<Command> {
    let mut args = args.into_iter();
    let verb = args.next()?;
    match verb.to_str()? {
        "sign" => {
            let factor_file = args.next()?;
            args.next().is_none().then_some(Command::Sign(factor_file))
        }
        "enroll" => {
            let dir = args.next()?;
            let rest: Vec<String> = args.map(|a| a.into_string().ok()).collect::<Option<_>>()?;
            let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
            let (serial, replace) = match rest.as_slice() {
                ["--serial", n] => (n, false),
                ["--serial", n, "--replace"] | ["--replace", "--serial", n] => (n, true),
                _ => return None,
            };
            Some(Command::Enroll {
                dir,
                serial: serial.parse().ok()?,
                replace,
            })
        }
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use std::path::Path;
    use std::time::Instant;

    const USAGE: &str =
        "usage: proxenos-factor sign <factor_file> | enroll <dir> --serial <n> [--replace]";
    match parse_args(std::env::args_os().skip(1).collect()) {
        Some(Command::Sign(factor_file)) => {
            if !parent_watch::die_with_proxd() {
                return ExitCode::FAILURE;
            }
            sign::run(
                Path::new(&factor_file),
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop::system(),
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                Instant::now,
            );
            ExitCode::SUCCESS
        }
        Some(Command::Enroll {
            dir,
            serial,
            replace,
        }) => {
            let request = enroll::Request {
                dir: Path::new(&dir),
                serial,
                replace,
            };
            match enroll::run(
                &request,
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop::system(),
                &mut |line| eprintln!("proxenos-factor enroll: {line}"),
                Instant::now,
                time::OffsetDateTime::now_utc(),
            ) {
                Ok(path) => {
                    println!("enrolled {}", path.display());
                    ExitCode::SUCCESS
                }
                Err(refused) => {
                    eprintln!("proxenos-factor enroll: {refused}; nothing written");
                    ExitCode::FAILURE
                }
            }
        }
        // As the Mac helper answers it (`failed usage`, exit 64 —
        // EX_USAGE): one line on stdout for a caller speaking the protocol,
        // the usage on stderr for a person (#644's delta review).
        None => {
            println!("failed usage");
            eprintln!("{USAGE}");
            ExitCode::from(64)
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("proxenos-factor: the YubiKey PIV helper runs on Linux only");
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_command_line_parses_and_paths_need_not_be_utf8() {
        assert_eq!(
            parse_args(args(&["sign", "/s/approval/factors/f.json"])),
            Some(Command::Sign("/s/approval/factors/f.json".into()))
        );
        assert_eq!(
            parse_args(args(&["enroll", "/d", "--replace", "--serial", "39070350"])),
            Some(Command::Enroll {
                dir: "/d".into(),
                serial: 39_070_350,
                replace: true
            })
        );
        for bad in [
            &["sign"][..],
            &["sign", "a", "b"],
            &["enroll", "/d", "--serial", "x"],
            &["enroll", "/d"],
            &["verify", "a"],
        ] {
            assert_eq!(parse_args(args(bad)), None, "{bad:?}");
        }

        // A state dir that is not UTF-8 (#647's review, F3).
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            let path = OsString::from_vec(b"/s\xff/approval/factors/f.json".to_vec());
            assert_eq!(
                parse_args(vec!["sign".into(), path.clone()]),
                Some(Command::Sign(path.clone()))
            );
            let Some(Command::Enroll { dir, .. }) = parse_args(vec![
                "enroll".into(),
                path.clone(),
                "--serial".into(),
                "1".into(),
            ]) else {
                panic!("enroll with a non-UTF-8 dir");
            };
            assert_eq!(dir, path);
        }
    }
}
