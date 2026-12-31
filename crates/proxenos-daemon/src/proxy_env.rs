// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What proxd says at its start about a proxy in its environment.

use std::ffi::OsString;

/// The line for the log, if a variable names a proxy. Each has two spellings, and
/// the HTTP library reads the second only where the first is absent. The line names
/// the variables and never a value, which may hold a password.
pub(crate) fn notice(var: impl Fn(&str) -> Option<OsString>) -> Option<String> {
    let set: Vec<&str> = [
        ["HTTPS_PROXY", "https_proxy"],
        ["HTTP_PROXY", "http_proxy"],
        ["ALL_PROXY", "all_proxy"],
    ]
    .into_iter()
    .filter_map(|names| names.into_iter().find_map(|name| Some((name, var(name)?))))
    .filter(|(_, value)| !value.is_empty())
    .map(|(name, _)| name)
    .collect();
    let names = match set.as_slice() {
        [] => return None,
        [one] => format!("{one} is"),
        [first @ .., last] => format!("{} and {last} are", first.join(", ")),
    };
    Some(format!(
        "{names} set: requests to hosted model providers may go through a proxy (a SOCKS \
         proxy is not supported, and a request may then go out without it); local model \
         servers are always reached directly"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_names_the_variables_that_are_read_and_no_value() {
        const REST: &str = " set: requests to hosted model providers may go through a proxy \
             (a SOCKS proxy is not supported, and a request may then go out without it); \
             local model servers are always reached directly";
        // The environment, and how the line begins.
        type Case = (
            &'static [(&'static str, &'static str)],
            Option<&'static str>,
        );
        let cases: [Case; 7] = [
            (&[], None),
            (&[("HTTPS_PROXY", "")], None),
            // The empty upper-case one wins, so no proxy is read.
            (&[("HTTPS_PROXY", ""), ("https_proxy", "http://p")], None),
            (&[("NO_PROXY", "localhost")], None),
            (
                &[("https_proxy", "http://me:secret@p")],
                Some("https_proxy is"),
            ),
            (
                &[
                    ("ALL_PROXY", "socks5://p"),
                    ("HTTPS_PROXY", "http://p"),
                    ("https_proxy", "x"),
                ],
                Some("HTTPS_PROXY and ALL_PROXY are"),
            ),
            (
                &[
                    ("ALL_PROXY", "a"),
                    ("HTTP_PROXY", "b"),
                    ("HTTPS_PROXY", "c"),
                ],
                Some("HTTPS_PROXY, HTTP_PROXY and ALL_PROXY are"),
            ),
        ];
        for (set, expect) in cases {
            let line = notice(|name| {
                let (_, value) = set.iter().find(|(var, _)| *var == name)?;
                Some(OsString::from(value))
            });
            assert_eq!(
                line,
                expect.map(|names| format!("{names}{REST}")),
                "{set:?}"
            );
        }
    }
}
