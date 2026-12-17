// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table cases for `sandbox attach --raw`'s handshake: the marker found
//! however the output frames split it, input held until it arrives, no
//! 0x04 at stdin's end, and a guest without `sh` or `stty` refused by
//! name. The property twin is `attach_raw_proptest.rs`.

#[allow(dead_code)]
#[path = "../src/attach_raw.rs"]
mod attach_raw;

use attach_raw::{
    REPORT_PREFIX, RawError, RawRelay, SCAN_LIMIT, dropped_report, eof_bytes, wrap_argv,
};

const NONCE: &str = "PXR0123456789abcdef0123456789abcdef";

fn ready() -> Vec<u8> {
    format!("{NONCE}-READY").into_bytes()
}

/// Feeds `chunks` in order; returns (stdout, dropped, ready after the last).
fn run(chunks: &[&[u8]]) -> (Vec<u8>, Vec<u8>, bool) {
    let mut relay = RawRelay::new(NONCE);
    let (mut stdout, mut dropped) = (Vec::new(), Vec::new());
    for chunk in chunks {
        let step = relay.on_output(chunk);
        assert_eq!(step.error, None, "no error expected for {chunks:?}");
        stdout.extend(step.stdout);
        dropped.extend(step.dropped);
    }
    (stdout, dropped, relay.admits_stdin())
}

#[test]
fn marker_split_at_every_position_into_two_and_three_chunks() {
    let prefix = b"noise";
    let suffix = b"program output\x00\xff";
    let whole: Vec<u8> = [&prefix[..], &ready(), &suffix[..]].concat();
    let marker_span = prefix.len()..prefix.len() + ready().len();
    for a in 0..=whole.len() {
        let (stdout, dropped, is_ready) = run(&[&whole[..a], &whole[a..]]);
        assert!(is_ready, "split at {a}");
        assert_eq!(stdout, suffix, "split at {a}");
        assert_eq!(dropped, prefix, "split at {a}");
        // Three chunks, both cuts inside or around the marker.
        for b in a..=whole.len() {
            if !(marker_span.contains(&a) || marker_span.contains(&b)) {
                continue;
            }
            let (stdout, dropped, is_ready) = run(&[&whole[..a], &whole[a..b], &whole[b..]]);
            assert!(is_ready, "splits at {a},{b}");
            assert_eq!(stdout, suffix, "splits at {a},{b}");
            assert_eq!(dropped, prefix, "splits at {a},{b}");
        }
    }
}

#[test]
fn a_marker_one_byte_at_a_time_is_found() {
    let whole: Vec<u8> = [&ready()[..], b"x"].concat();
    let singles: Vec<&[u8]> = whole.chunks(1).collect();
    let (stdout, dropped, is_ready) = run(&singles);
    assert!(is_ready);
    assert_eq!(stdout, b"x");
    assert!(dropped.is_empty());
}

#[test]
fn a_false_start_of_the_marker_is_dropped_not_mistaken() {
    let marker = ready();
    for k in 1..marker.len() {
        let whole: Vec<u8> = [&marker[..k], &marker[..], b"after"].concat();
        for a in 0..=whole.len() {
            let (stdout, dropped, is_ready) = run(&[&whole[..a], &whole[a..]]);
            assert!(is_ready, "false start {k}, split at {a}");
            assert_eq!(stdout, b"after", "false start {k}, split at {a}");
            assert_eq!(dropped, &marker[..k], "false start {k}, split at {a}");
        }
    }
}

#[test]
fn after_ready_output_passes_unchanged_even_if_it_repeats_the_marker() {
    let mut relay = RawRelay::new(NONCE);
    relay.on_output(&ready());
    let again = relay.on_output(&ready());
    assert_eq!(
        again.stdout,
        ready(),
        "only the first marker is the handshake"
    );
}

#[test]
fn stdin_is_held_until_the_whole_marker_has_arrived() {
    let mut relay = RawRelay::new(NONCE);
    assert!(
        !relay.admits_stdin(),
        "nothing goes in before the guest speaks"
    );
    let marker = ready();
    let (first, second) = marker.split_at(marker.len() - 1);
    relay.on_output(first);
    assert!(
        !relay.admits_stdin(),
        "a partial marker is not readiness: the terminal may still be cooked"
    );
    relay.on_output(second);
    assert!(relay.admits_stdin());
}

#[test]
fn a_marker_with_another_nonce_is_not_readiness() {
    let mut relay = RawRelay::new(NONCE);
    let step = relay.on_output(b"PXRffffffffffffffffffffffffffffffff-READY");
    assert!(!relay.admits_stdin());
    assert!(step.stdout.is_empty());
}

#[test]
fn no_eof_byte_under_raw_and_the_cooked_rules_stand() {
    assert_eq!(
        eof_bytes(true, false),
        None,
        "--raw piped: 0x04 would be data"
    );
    assert_eq!(eof_bytes(true, true), None);
    assert_eq!(
        eof_bytes(false, false),
        Some(vec![0x04]),
        "cooked piped input still ends with ^D"
    );
    assert_eq!(eof_bytes(false, true), None, "a person ends it their way");
}

#[test]
fn a_guest_without_stty_is_refused_by_name() {
    let mut relay = RawRelay::new(NONCE);
    let step = relay.on_output(format!("{NONCE}-NOSTTY").as_bytes());
    assert_eq!(step.error, Some(RawError::NoStty));
    assert!(!relay.admits_stdin());
}

#[test]
fn a_failing_stty_is_refused_by_name() {
    let mut relay = RawRelay::new(NONCE);
    let step = relay.on_output(format!("{NONCE}-STTYFAIL").as_bytes());
    assert_eq!(step.error, Some(RawError::SttyFailed));
}

/// A refusal marker is the wrapper's: what is held for the report stops
/// before it, however the marker was split. The guest's text arrives on
/// its own or in the chunk with the marker's head, and a prefix longer
/// than the marker makes the search start past the held buffer's start.
#[test]
fn a_refusal_marker_is_not_held_as_guest_output() {
    let long = vec![b'x'; 100];
    for (suffix, error) in [
        ("NOSTTY", RawError::NoStty),
        ("STTYFAIL", RawError::SttyFailed),
    ] {
        let marker = format!("{NONCE}-{suffix}").into_bytes();
        for prefix in [&b""[..], b"sh: motd\n", &long] {
            for split in 0..=marker.len() {
                let (head, tail) = marker.split_at(split);
                for together in [false, true] {
                    let mut chunks: Vec<Vec<u8>> = if together {
                        vec![[prefix, head].concat()]
                    } else {
                        vec![prefix.to_vec(), head.to_vec()]
                    };
                    chunks.push(tail.to_vec());
                    chunks.retain(|c| !c.is_empty());
                    let mut relay = RawRelay::new(NONCE);
                    let last = chunks.len() - 1;
                    for (i, chunk) in chunks.iter().enumerate() {
                        let want = (i == last).then(|| error.clone());
                        assert_eq!(relay.on_output(chunk).error, want, "{suffix} {split}");
                    }
                    assert_eq!(
                        relay.held(),
                        prefix,
                        "{suffix}, prefix {}, split {split}, together {together}",
                        prefix.len()
                    );
                }
            }
        }
    }
}

#[test]
fn an_exit_before_the_marker_is_refused_with_the_guest_text() {
    let mut relay = RawRelay::new(NONCE);
    relay.on_output(b"spawn sh: No such file or directory\r\n");
    match relay.on_exit() {
        Some(RawError::EndedBeforeReady { output }) => {
            assert_eq!(output, b"spawn sh: No such file or directory\r\n");
        }
        other => panic!("expected EndedBeforeReady, got {other:?}"),
    }
}

#[test]
fn an_exit_refusal_counts_all_the_guest_printed_and_quotes_a_bounded_prefix() {
    let mut relay = RawRelay::new(NONCE);
    relay.on_output(b"sh: not found");
    let short = relay.on_exit().expect("refused").to_string();
    assert!(
        short.contains("printed 13 byte(s): \"sh: not found\""),
        "{short}"
    );
    let mut relay = RawRelay::new(NONCE);
    relay.on_output(&vec![b'x'; SCAN_LIMIT]);
    let flood = relay.on_exit().expect("refused").to_string();
    let head = format!("printed {SCAN_LIMIT} byte(s) (the first {REPORT_PREFIX})");
    assert!(
        flood.contains(&head),
        "the count is the whole, not the quote"
    );
    assert!(
        flood.len() < REPORT_PREFIX + 300,
        "the quote is bounded, not the whole flood: {} bytes",
        flood.len()
    );
}

#[test]
fn an_exit_after_ready_is_an_ordinary_exit() {
    let mut relay = RawRelay::new(NONCE);
    relay.on_output(&ready());
    assert_eq!(relay.on_exit(), None);
}

#[test]
fn a_flood_without_the_marker_is_refused() {
    let mut relay = RawRelay::new(NONCE);
    let step = relay.on_output(&vec![b'a'; SCAN_LIMIT + 1]);
    assert_eq!(step.error, Some(RawError::NoMarker));
}

#[test]
fn the_deadline_refuses_only_while_the_marker_is_awaited() {
    let mut relay = RawRelay::new(NONCE);
    relay.on_output(b"partial");
    assert_eq!(relay.on_deadline(), Some(RawError::NoMarkerInTime));
    assert!(!relay.admits_stdin(), "the deadline sends no input");
    relay.on_output(&ready());
    assert_eq!(
        relay.on_deadline(),
        None,
        "after the marker the deadline is moot"
    );
}

#[test]
fn what_the_guest_printed_before_the_marker_is_held_for_the_report() {
    let mut relay = RawRelay::new(NONCE);
    assert!(relay.held().is_empty());
    relay.on_output(b"motd ");
    relay.on_output(b"text");
    assert_eq!(relay.held(), b"motd text");
    relay.on_output(&ready());
    assert!(relay.held().is_empty(), "nothing is held once ready");
}

#[test]
fn a_dropped_bytes_report_counts_all_and_quotes_a_bounded_prefix() {
    let short = dropped_report(b"motd");
    assert!(short.contains("dropped 4 byte(s)") && short.contains("\"motd\""));
    let flood = vec![b'x'; SCAN_LIMIT];
    let report = dropped_report(&flood);
    assert!(report.contains(&format!("dropped {SCAN_LIMIT} byte(s)")));
    assert!(
        report.len() < REPORT_PREFIX + 200,
        "the quote is bounded, not the whole flood: {} bytes",
        report.len()
    );
}

#[test]
fn the_wrapped_argv_runs_the_program_behind_the_handshake() {
    // Arguments a shell would split, expand or end a command at.
    let argv: Vec<String> = [
        "my-program",
        "it's \"quoted\"",
        "two words",
        "$HOME $(id) `id`",
        "a;b && c | d",
        "-n",
        "line\nbreak",
    ]
    .map(String::from)
    .to_vec();
    let wrapped = wrap_argv(NONCE, &argv);
    assert_eq!(&wrapped[..2], ["sh", "-c"]);
    assert_eq!(wrapped[3], NONCE, "$0 carries the nonce");
    assert_eq!(
        &wrapped[4..],
        argv.as_slice(),
        "each argument rides as its own positional, unchanged"
    );
    let line = &wrapped[2];
    assert_eq!(
        line,
        &wrap_argv(NONCE, &["x".to_string()])[2],
        "no user byte is spliced into the script text"
    );
    assert!(
        !line.contains(NONCE),
        "the marker is never in the command text"
    );
    let stty = line.find("stty raw -echo").expect("sets raw");
    let ready = line.find("-READY").expect("prints the marker");
    let exec = line.find("exec \"$@\"").expect("runs the program");
    assert!(
        stty < ready && ready < exec,
        "raw, then the marker, then the program"
    );
}
