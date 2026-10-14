// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-factor`: the Linux YubiKey PIV approval helper (gortyn/phase-7,
//! decision 3). proxd will run `proxenos-factor sign <factor_file>` from
//! beside its own executable and speak `proxenos-approval/1` with it on
//! stdin/stdout ([`protocol`]) once gortyn/7.2a's second sub-PR maps the
//! `yubikey_piv` kind to it (`approval/runner.rs::helper_file_name_on`, which
//! maps it on no platform until then).
//!
//! Linux only: elsewhere the binary refuses in one line. The logic below the
//! transport compiles and is tested on every target.

// Off Linux only the tests reach the modules.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

mod apdu;
mod card;
#[cfg(unix)]
mod desktop;
#[cfg(unix)]
mod enroll;
mod factor_file;
#[cfg(unix)]
mod prompt;
mod protocol;
#[cfg(test)]
mod rig;
#[cfg(unix)]
mod session;
mod sign;

use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use std::path::PathBuf;
    use std::time::Instant;

    const USAGE: &str =
        "usage: proxenos-factor sign <factor_file> | enroll <dir> --serial <n> [--replace]";
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<&str> = match args.iter().map(|a| a.to_str()).collect() {
        Some(args) => args,
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match args.as_slice() {
        ["sign", factor_file] => {
            sign::run(
                &PathBuf::from(factor_file),
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop::system(),
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                Instant::now,
            );
            ExitCode::SUCCESS
        }
        ["enroll", dir, rest @ ..] => {
            let (serial, replace) = match rest {
                ["--serial", n] => (n.parse::<u32>().ok(), false),
                ["--serial", n, "--replace"] | ["--replace", "--serial", n] => {
                    (n.parse::<u32>().ok(), true)
                }
                _ => (None, false),
            };
            let Some(serial) = serial else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            let request = enroll::Request {
                dir: std::path::Path::new(dir),
                serial,
                replace,
            };
            match enroll::run(
                &request,
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop::system(),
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
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("proxenos-factor: the YubiKey PIV helper runs on Linux only");
    ExitCode::from(2)
}
