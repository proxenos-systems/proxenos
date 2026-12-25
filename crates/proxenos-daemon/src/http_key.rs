// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key of the local model port (`future/0179`) in proxd: who may use the
//! port, decided once at the start, and the command `proxd http-key`.

use std::io::Write;
use std::path::Path;

use anyhow::Context;
use proxenos_endpoint::HostAccess;
use proxenos_ipc::{read_http_listen_key, read_or_make_http_listen_key, renew_http_listen_key};

use crate::cli::{HttpKey, HttpKeyAction};

/// Who may use the port, or `None` when it stays shut: the key is asked for,
/// and its file gives none. proxd goes on then; nothing replaces the file but a
/// person's renewal.
pub fn access_at_start(state_dir: &Path, require_key: bool) -> Option<HostAccess> {
    if !require_key {
        tracing::warn!(
            "the local model port asks for no key (http_listen_require_key is false): every \
             account on this machine can use it"
        );
        return Some(HostAccess::without_key());
    }
    match read_or_make_http_listen_key(state_dir) {
        Ok((key, made)) => {
            if made {
                tracing::info!(
                    "made the key of the local model port: `proxd http-key` shows it, and every \
                     client needs it"
                );
            }
            Some(HostAccess::with_key(key.expose()))
        }
        Err(error) => {
            tracing::warn!(
                %error,
                "the local model port stays shut: its key cannot be used. Repair the file, or \
                 make a new key with `proxd http-key renew`; then restart proxd"
            );
            None
        }
    }
}

/// `proxd http-key`. It takes no lock: it reads, or puts one whole file in the
/// place of another, and a running daemon has read its key already.
pub fn run(command: &HttpKey, state_dir: &Path, out: &mut impl Write) -> anyhow::Result<()> {
    if let Some(HttpKeyAction::Renew) = command.action {
        renew_http_listen_key(state_dir).context("make a new key for the local model port")?;
        writeln!(
            out,
            "The local model port has a new key. It applies when proxd starts again; until then \
             the port stays as it is. `proxd http-key` shows it."
        )?;
        return Ok(());
    }
    let key = read_http_listen_key(state_dir)
        .context(
            "read the key of the local model port (`proxd http-key renew` makes a new one in its \
             place)",
        )?
        .with_context(|| {
            format!(
                "there is no key in {} yet: proxd makes it when it starts with http_listen set",
                state_dir.display()
            )
        })?;
    let before = if command.header {
        "Authorization: Bearer "
    } else {
        ""
    };
    writeln!(out, "{before}{}", key.expose())?;
    Ok(())
}
