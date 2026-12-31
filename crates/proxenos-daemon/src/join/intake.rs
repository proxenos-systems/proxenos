// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What `proxd join` takes from the phone: the root public key and the signed
//! snapshot, as files or as one block of text (rr-join-j2-block-1), plus an
//! optional coordinator hint the block may carry. Nothing here is trusted:
//! the snapshot is verified against the given root afterwards, the root is
//! confirmed by the person, and the coordinator hint is UNSIGNED (printed
//! only where the verified snapshot confirms it).
//!
//! **The block** (a definition the phone must produce exactly), one item per
//! line, blank lines and surrounding whitespace ignored, `\r\n` accepted:
//!
//! ```text
//! proxenos-join v1
//! root-pub <the 65-byte SEC1 root key, standard base64>
//! snapshot <the signed snapshot file's bytes, standard base64>
//! coordinator <64 hex endpoint id> <relay url>      (optional)
//! ```
//!
//! The first line is exactly the header; `root-pub` and `snapshot` appear
//! once each; any other line, a repeated item or a missing one refuses.
//!
//! **Files** are taken by content: a 65-byte file starting `0x04` is the root
//! key; a file whose text starts with the block header is a block; any other
//! file is the snapshot. Exactly one root and one snapshot in all.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;

use super::terminal::read_error;

/// The block's first line.
pub const BLOCK_HEADER: &str = "proxenos-join v1";

/// The most bytes read from any one input. An unmeasured bound, far above a
/// 5-member snapshot (about 1.6 kB, the PRD's measured sizes) and the 2.2 kB
/// block that carries it: only a bound on memory for a mistaken input.
pub const MAX_INPUT_BYTES: u64 = 1 << 20;

/// What the person gave `proxd join`, not yet verified.
#[derive(Debug, PartialEq)]
pub struct Received {
    pub root_pub: Vec<u8>,
    pub snapshot: Vec<u8>,
    /// The block's optional `coordinator` line: an UNSIGNED hint.
    pub coordinator: Option<CoordinatorHint>,
}

/// The block's `coordinator <id> <relay url>` line, unverified.
#[derive(Debug, PartialEq, Clone)]
pub struct CoordinatorHint {
    pub endpoint_id: String,
    pub relay_url: String,
}

/// One input's content: what the person named on the command line.
pub enum Input<'a> {
    /// `-`: one block on standard input.
    Stdin,
    File(&'a Path),
}

/// Read every input and sort it into a [`Received`], refusing anything that
/// does not add up to exactly one root and one snapshot.
pub fn receive(inputs: &[Input<'_>], stdin: &mut dyn Read) -> Result<Received> {
    if inputs.is_empty() {
        bail!(
            "give the files from the phone (the root key and the snapshot), or `-` to paste \
             the join block"
        );
    }
    if inputs.iter().filter(|i| matches!(i, Input::Stdin)).count() > 1 {
        bail!("`-` (the pasted block) can be given only once");
    }
    let mut root_pub = None;
    let mut snapshot = None;
    let mut coordinator = None;
    let mut files = 0;
    for input in inputs {
        let (bytes, name) = match input {
            Input::Stdin => (
                read_bounded(&mut *stdin, "standard input")?,
                "standard input".to_string(),
            ),
            Input::File(path) => {
                // Named by its place among the files, never by its path: a
                // file from the phone or a courier keeps the name it arrived
                // with, which a stranger chose and could make the root's
                // fingerprint, and these refusals come before the confirmation.
                files += 1;
                let name = nth_file(files);
                let file = std::fs::File::open(path).with_context(|| format!("open {name}"))?;
                (read_bounded(file, &name)?, name)
            }
        };
        if let Some(block) = block_text(&bytes) {
            let parsed = parse_block(block).with_context(|| format!("the join block in {name}"))?;
            put(&mut root_pub, parsed.root_pub, "root key", &name)?;
            put(&mut snapshot, parsed.snapshot, "snapshot", &name)?;
            if let Some(hint) = parsed.coordinator {
                put(&mut coordinator, hint, "coordinator line", &name)?;
            }
        } else if matches!(input, Input::Stdin) {
            bail!("standard input is not a join block: its first line must be `{BLOCK_HEADER}`");
        } else if is_root_key(&bytes) {
            put(&mut root_pub, bytes, "root key", &name)?;
        } else {
            put(&mut snapshot, bytes, "snapshot", &name)?;
        }
    }
    Ok(Received {
        root_pub: root_pub.context("no root key was given (the 65-byte root-pub file)")?,
        snapshot: snapshot.context("no snapshot was given")?,
        coordinator,
    })
}

fn put<T>(slot: &mut Option<T>, value: T, what: &str, name: &str) -> Result<()> {
    if slot.is_some() {
        bail!("more than one {what} was given ({name} has another)");
    }
    *slot = Some(value);
    Ok(())
}

fn read_bounded(reader: impl Read, name: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| read_error(e, format!("read {name}")))?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        bail!("{name} is larger than any join input ({MAX_INPUT_BYTES} bytes)");
    }
    Ok(bytes)
}

/// A root key file: 65 bytes, uncompressed SEC1 (`0x04`). Its validity as a
/// P-256 point is the snapshot verifier's to judge.
fn is_root_key(bytes: &[u8]) -> bool {
    bytes.len() == 65 && bytes[0] == 0x04
}

/// "the 1st file given", "the 2nd file given", …: a file input's name in a
/// refusal.
fn nth_file(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("the {n}{suffix} file given")
}

/// The text of `bytes` if it is a block (its first non-blank line is the
/// header), else `None`.
fn block_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    let first = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    (first == BLOCK_HEADER).then_some(text)
}

/// Parse a block whose header [`block_text`] already found.
fn parse_block(text: &str) -> Result<Received> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.next(); // the header
    let mut root_pub = None;
    let mut snapshot = None;
    let mut coordinator = None;
    for line in lines {
        let mut words = line.split_ascii_whitespace();
        let item = words.next().unwrap_or_default();
        let values: Vec<&str> = words.collect();
        match (item, values.as_slice()) {
            ("root-pub", [b64]) => put(&mut root_pub, decode_b64(b64, item)?, item, "the block")?,
            ("snapshot", [b64]) => put(&mut snapshot, decode_b64(b64, item)?, item, "the block")?,
            ("coordinator", [id, url]) => put(
                &mut coordinator,
                CoordinatorHint {
                    endpoint_id: (*id).to_string(),
                    relay_url: (*url).to_string(),
                },
                item,
                "the block",
            )?,
            ("root-pub" | "snapshot" | "coordinator", _) => {
                bail!("the `{item}` line has the wrong number of values")
            }
            // Neither echoed nor numbered: the block is untrusted until the
            // confirmation, its text could be the root's fingerprint, and a
            // line number counts blank lines the sender chose.
            _ => bail!(
                "a line of the join block is not one this build reads: paste the block exactly \
                 as the phone shows it, or update Proxenos on this machine if the phone app is \
                 newer"
            ),
        }
    }
    let root_pub = root_pub.context("the block has no `root-pub` line")?;
    if !is_root_key(&root_pub) {
        bail!("the block's `root-pub` is not a 65-byte uncompressed root key");
    }
    Ok(Received {
        root_pub,
        snapshot: snapshot.context("the block has no `snapshot` line")?,
        coordinator,
    })
}

/// The decoder's own error is dropped: it names the offending byte and its
/// offset, which come from the sender.
fn decode_b64(text: &str, item: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|_| anyhow::anyhow!("the `{item}` line is not standard base64"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: [u8; 65] = {
        let mut k = [7u8; 65];
        k[0] = 0x04;
        k
    };

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    fn block(extra: &str) -> String {
        format!(
            "\r\n  {BLOCK_HEADER}\r\nroot-pub {}\r\n\r\nsnapshot {}\r\n{extra}",
            b64(&ROOT),
            b64(b"SNAP")
        )
    }

    fn from_stdin(text: &str) -> Result<Received> {
        receive(&[Input::Stdin], &mut text.as_bytes())
    }

    #[test]
    fn a_block_on_stdin_with_crlf_blank_lines_and_a_coordinator() {
        let got = from_stdin(&block("coordinator abcd https://r.example\n")).unwrap();
        assert_eq!(got.root_pub, ROOT);
        assert_eq!(got.snapshot, b"SNAP");
        assert_eq!(
            got.coordinator,
            Some(CoordinatorHint {
                endpoint_id: "abcd".into(),
                relay_url: "https://r.example".into()
            })
        );
        assert_eq!(from_stdin(&block("")).unwrap().coordinator, None);
    }

    /// The block that the phone writes, which LLM Root's tests hold to the same
    /// committed text, and the same block with a coordinator.
    #[test]
    fn the_phones_block_is_taken_whole() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/vectors/join-phone-v1.json")).unwrap();
        for (name, with_coordinator) in [("block", false), ("block_with_coordinator", true)] {
            let block = &file[name];
            let value = |key: &str| block[key].as_str().unwrap().to_owned();
            let got = from_stdin(&value("text")).unwrap();
            assert_eq!(proxenos_types::hex(&got.root_pub), value("root_pub_hex"));
            assert_eq!(proxenos_types::hex(&got.snapshot), value("snapshot_hex"));
            let hint = with_coordinator.then(|| CoordinatorHint {
                endpoint_id: value("coordinator_id_hex"),
                relay_url: value("coordinator_relay_url"),
            });
            assert_eq!(got.coordinator, hint, "{name}");
        }
    }

    /// Every malformed block refuses, each for its own reason.
    #[test]
    fn a_malformed_block_refuses() {
        let cases = [
            (block("snapshot AAAA\n"), "more than one snapshot"),
            (
                block("frobnicate 1\n"),
                "a line of the join block is not one this build reads",
            ),
            (block("coordinator onlyone\n"), "wrong number of values"),
            (
                block("").replace("root-pub ", "root-pub !!"),
                "not standard base64",
            ),
            (
                format!("{BLOCK_HEADER}\nsnapshot {}\n", b64(b"S")),
                "no `root-pub` line",
            ),
            (
                format!("{BLOCK_HEADER}\nroot-pub {}\n", b64(&ROOT)),
                "no `snapshot` line",
            ),
            (
                format!(
                    "{BLOCK_HEADER}\nroot-pub {}\nsnapshot {}\n",
                    b64(&ROOT[..64]),
                    b64(b"S")
                ),
                "not a 65-byte",
            ),
            ("proxenos-join v2\n".to_string(), "not a join block"),
        ];
        for (text, want) in cases {
            let err = format!("{:#}", from_stdin(&text).expect_err(want));
            assert!(err.contains(want), "want {want:?}, got {err}");
            assert!(
                !err.contains("frobnicate"),
                "a block line was echoed: {err}"
            );
        }
    }

    /// Files are sorted by content, in any order; a block file counts too.
    #[test]
    fn files_are_taken_by_content() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("whatever-name");
        let snap = tmp.path().join("root-pub.sec1"); // a misleading name
        std::fs::write(&root, ROOT).unwrap();
        std::fs::write(&snap, b"SNAPSHOT BYTES").unwrap();
        let got = receive(
            &[Input::File(&snap), Input::File(&root)],
            &mut std::io::empty(),
        )
        .unwrap();
        assert_eq!(got.root_pub, ROOT);
        assert_eq!(got.snapshot, b"SNAPSHOT BYTES");

        let block_file = tmp.path().join("join.txt");
        std::fs::write(&block_file, block("")).unwrap();
        let got = receive(&[Input::File(&block_file)], &mut std::io::empty()).unwrap();
        assert_eq!(got.snapshot, b"SNAP");
    }

    /// A file is named by its place, never by its path: the name came with
    /// the file and could be the root's fingerprint. A block file named with
    /// 16 such characters, its `root-pub` invalid, and a repeated root: no
    /// refusal shows the name or the path.
    #[test]
    fn a_file_is_named_by_its_place_never_its_path() {
        let tmp = tempfile::TempDir::new().unwrap();
        let named = tmp.path().join("ABCD1234EFGH5678");
        std::fs::write(&named, block("").replace("root-pub ", "root-pub !!")).unwrap();
        let err = format!(
            "{:#}",
            receive(&[Input::File(&named)], &mut std::io::empty()).unwrap_err()
        );
        assert!(!err.contains("ABCD1234EFGH5678"), "{err}");
        assert!(!err.contains(&tmp.path().display().to_string()), "{err}");
        assert!(
            err.contains("the join block in the 1st file given"),
            "{err}"
        );

        let root = tmp.path().join("ABCD1234EFGH5678.root");
        std::fs::write(&root, ROOT).unwrap();
        let err = format!(
            "{:#}",
            receive(
                &[Input::File(&root), Input::File(&root)],
                &mut std::io::empty()
            )
            .unwrap_err()
        );
        assert!(err.contains("the 2nd file given has another"), "{err}");
        assert!(!err.contains("ABCD1234EFGH5678"), "{err}");
    }

    #[test]
    fn inputs_that_do_not_make_one_root_and_one_snapshot_refuse() {
        let tmp = tempfile::TempDir::new().unwrap();
        let root = tmp.path().join("r");
        let snap = tmp.path().join("s");
        std::fs::write(&root, ROOT).unwrap();
        std::fs::write(&snap, b"S").unwrap();
        let none = &mut std::io::empty();
        let cases: Vec<(Vec<Input<'_>>, &str)> = vec![
            (vec![], "give the files"),
            (vec![Input::File(&root)], "no snapshot"),
            (vec![Input::File(&snap)], "no root key"),
            (
                vec![Input::File(&root), Input::File(&root), Input::File(&snap)],
                "more than one root key",
            ),
            (vec![Input::Stdin, Input::Stdin], "only once"),
        ];
        for (inputs, want) in cases {
            let err = format!("{:#}", receive(&inputs, none).expect_err(want));
            assert!(err.contains(want), "want {want:?}, got {err}");
        }
    }

    #[test]
    fn an_oversized_input_refuses() {
        let big = vec![b'x'; MAX_INPUT_BYTES as usize + 1];
        let err = format!(
            "{:#}",
            receive(&[Input::Stdin], &mut big.as_slice()).unwrap_err()
        );
        assert!(err.contains("larger than any join input"), "{err}");
    }
}
