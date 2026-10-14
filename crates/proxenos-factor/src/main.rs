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
mod desktop;
mod factor_file;
mod protocol;
#[cfg(test)]
mod rig;
mod sign;

use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    use std::path::PathBuf;
    use std::time::Instant;

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, factor_file] if command == "sign" => {
            sign::run(
                &PathBuf::from(factor_file),
                card::pcsc_cards::PcscCards::establish,
                &mut desktop::LinuxDesktop,
                &mut std::io::stdin().lock(),
                &mut std::io::stdout().lock(),
                Instant::now,
            );
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: proxenos-factor sign <factor_file>");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("proxenos-factor: the YubiKey PIV helper runs on Linux only");
    ExitCode::from(2)
}
