// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key of the local model port (`future/0179`) in proxd: who may use the
//! port, decided once at the start, and the command `proxd http-key`.

use std::io::Write;
use std::path::Path;

use anyhow::Context;
use proxenos_endpoint::HostAccess;
use proxenos_ipc::{
    read_http_listen_key, read_or_make_http_listen_key, renew_http_listen_key, shows_a_key,
};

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

/// What stands in the place of a message that would show a key of this port.
pub const LEFT_OUT: &str = "the message is left out, it would show a key: take the key out of \
                            config.toml, the environment or the command line";

/// `error` with each message that would show a key of this port left out; one
/// without a key is returned as it is. Many settings repeat their value in the
/// error that ends the start, and a key can be pasted into any of them.
pub fn without_keys(error: anyhow::Error) -> anyhow::Error {
    let mut messages: Vec<String> = error.chain().map(ToString::to_string).collect();
    if !messages.iter().any(|message| shows_a_key(message)) {
        return error;
    }
    for message in &mut messages {
        if shows_a_key(message) {
            *message = LEFT_OUT.to_string();
        }
    }
    messages.dedup();
    let mut inside_out = messages.into_iter().rev();
    let cause = anyhow::Error::msg(inside_out.next().unwrap_or_default());
    inside_out.fold(cause, |error, message| error.context(message))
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

#[cfg(test)]
mod tests {
    use super::without_keys;
    use anyhow::anyhow;

    /// Only the messages with a key go; an error without one keeps its type.
    #[test]
    fn an_error_that_ends_proxd_shows_no_key() {
        let error = without_keys(
            anyhow!("unknown policy `pxk_0a0a`")
                .context("invalid route_policy: \"pxk_0a0a\"")
                .context("start the router"),
        );
        let said: Vec<String> = error.chain().map(ToString::to_string).collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert_eq!(said[0], "start the router");
        for place in ["config.toml", "the environment", "the command line"] {
            assert!(said[1].contains(place), "{said:?}");
        }
        assert!(
            !format!("{error:?} {error:#}").contains("pxk_"),
            "{error:?}"
        );

        let error = anyhow::Error::from(std::io::Error::other("cause")).context("open the store");
        let same = without_keys(error);
        assert_eq!(format!("{same:#}"), "open the store: cause");
        assert!(same.downcast_ref::<std::io::Error>().is_some());
    }
}
