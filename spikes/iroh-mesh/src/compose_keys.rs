// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Where a `compose-request --new` seat's keys come from (future/0056 item 1;
//! release-readiness grant-plane Part A).
//!
//! The composer used to read-or-generate: keys in `--artifacts` were preserved,
//! missing ones were minted. That is right for a throwaway seat and wrong for
//! the common case, a box that already booted proxd and so already HAS a
//! transport identity. The mint was silent and shaped like success: the
//! request composed, the phone signed it, and the seat never came up because
//! its cert bound a key it did not hold. It was also sticky: the minted files
//! stayed, and every later run printed "(existing — preserved)" for the wrong
//! key (the epoch-17 run).
//!
//! So the intent is STATED per petname, the composer's discipline everywhere
//! else ("the ceiling must be STATED"): every `--new <p>` names exactly one of
//! `--mint <p>` (no key for `<p>` may exist yet) or `--adopt <p>` (every key
//! must already be there). A mixed or contrary state refuses, naming the file.
//! A marker written beside minted keys was considered and rejected: keys minted
//! before it existed would carry none and pass as adopted, which is the
//! epoch-17 shape itself.
//!
//! Nothing here writes until [`write_minted`] (a `--mint` seat's keys) and
//! [`write_public`] (an `--adopt` seat's missing public files), and the
//! composer calls them only after every other fallible step has passed, so a
//! refused run leaves no new file behind. Both record every file they create,
//! and the composer removes exactly those (and its `--out`) when a later write fails,
//! so a failed run leaves none of them either. Only a process killed mid-write
//! can leave a partial seat (or an empty `--out`); that state is not detected,
//! and the operator removes it by hand.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use proxenos_mesh_cert::CapabilityKey;
use rand_core::{OsRng, RngCore};

use crate::snapshot::{ArtifactsDir, hex_decode32, hex_encode};

/// Where one `--new` seat's keys come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyIntent {
    /// Generate both keypairs here (a throwaway seat). No key file may exist.
    Mint,
    /// Use the keys already in the artifacts dir. Every key file must exist.
    Adopt,
}

/// Pair every `--new` petname with its stated intent, in `--new` order.
///
/// Refuses: a `--new` with neither or both of `--mint`/`--adopt`; a
/// `--mint`/`--adopt` naming no `--new`; any petname given twice to one flag.
pub fn plan_new_seats(
    new: &[String],
    mint: &[String],
    adopt: &[String],
) -> Result<Vec<(String, KeyIntent)>, String> {
    let mut stated: BTreeMap<&str, KeyIntent> = BTreeMap::new();
    for (names, intent, flag) in [
        (mint, KeyIntent::Mint, "--mint"),
        (adopt, KeyIntent::Adopt, "--adopt"),
    ] {
        for name in names {
            if !new.contains(name) {
                return Err(format!("{flag} {name:?} names no --new seat"));
            }
            if let Some(previous) = stated.insert(name, intent) {
                return Err(if previous == intent {
                    format!("{flag} {name:?} is given twice")
                } else {
                    format!("--new {name:?} is given both --mint and --adopt; state one")
                });
            }
        }
    }
    let mut plan = Vec::with_capacity(new.len());
    for name in new {
        if plan
            .iter()
            .any(|(seen, _): &(String, KeyIntent)| seen == name)
        {
            return Err(format!("--new {name:?} is given twice"));
        }
        let Some(intent) = stated.get(name.as_str()) else {
            return Err(format!(
                "--new {name:?} states no key source: pass --adopt {name} to use the keys \
                 already in --artifacts (a seat that already booted proxd: copy its \
                 transport secret and capability key there first), or --mint {name} to \
                 generate fresh ones for a throwaway seat"
            ));
        };
        plan.push((name.clone(), *intent));
    }
    Ok(plan)
}

/// One seat's two secret files, and whether each exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFiles {
    /// `<p>.secret`, the transport secret seed.
    pub transport: (PathBuf, bool),
    /// `<p>.capability.key`, the capability secret seed.
    pub capability: (PathBuf, bool),
}

impl KeyFiles {
    /// Look at `name`'s two secret files in `dir`. A path that cannot be
    /// examined counts as present, so a `--mint` refuses rather than
    /// overwriting something it could not see.
    pub fn probe(dir: &ArtifactsDir, name: &str) -> Self {
        let present = |p: &Path| p.try_exists().unwrap_or(true);
        let transport = dir.secret_path(name);
        let capability = dir.capability_secret_path(name);
        Self {
            transport: (transport.clone(), present(&transport)),
            capability: (capability.clone(), present(&capability)),
        }
    }
}

/// Whether `files` fit `intent` for seat `name`. The refusal names every file
/// that is in the way (`--mint`) or missing (`--adopt`).
pub fn judge_presence(name: &str, intent: KeyIntent, files: &KeyFiles) -> Result<(), String> {
    let pairs = [&files.transport, &files.capability];
    match intent {
        KeyIntent::Mint => {
            let present: Vec<String> = pairs
                .iter()
                .filter(|(_, exists)| *exists)
                .map(|(p, _)| p.display().to_string())
                .collect();
            if present.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "--mint {name:?}: key file(s) already exist: {}. If these are the seat's \
                     real keys, pass --adopt {name}; if they are left from an earlier mint \
                     you no longer want, move them away first",
                    present.join(", ")
                ))
            }
        }
        KeyIntent::Adopt => {
            let missing: Vec<String> = pairs
                .iter()
                .filter(|(_, exists)| !*exists)
                .map(|(p, _)| p.display().to_string())
                .collect();
            if missing.is_empty() {
                Ok(())
            } else {
                Err(format!(
                    "--adopt {name:?}: key file(s) missing: {}. Copy the seat's own keys \
                     there, or pass --mint {name} for a throwaway seat whose keys are \
                     generated here",
                    missing.join(", ")
                ))
            }
        }
    }
}

/// Keys generated in memory for a `--mint` seat, not yet written.
pub struct PendingMint {
    name: String,
    transport_seed: [u8; 32],
    capability_seed: [u8; 32],
    endpoint_hex: String,
    capability_hex: String,
}

/// One `--new` seat's public keys, and the mint to write if it was `--mint`.
pub struct NewSeatKeys {
    /// The transport `EndpointId`, hex.
    pub endpoint_hex: String,
    /// The capability public key, hex.
    pub capability_hex: String,
    /// `Some` iff the intent was `Mint`; written by [`write_minted`].
    pub mint: Option<PendingMint>,
    /// `Some` iff the intent was `Adopt` and a public convenience file is
    /// missing; written by [`write_public`] (the old read-or-generate path
    /// back-filled them, and `coord-publish --agora-id <file>` and the m-bins
    /// read them).
    pub backfill: Option<PendingPublic>,
}

/// An adopted seat's public files that were missing when it was judged, each
/// with the text derived from its secrets, not yet written.
pub struct PendingPublic(Vec<(PathBuf, String)>);

/// Write an adopted seat's missing public files, each with `create_new`, so
/// one that appeared since the seat was judged refuses rather than being
/// left beside the secrets unchecked. Each is recorded in `created` as soon as
/// it exists. Called at the composer's post-check write point, as mints are.
pub fn write_public(public: &PendingPublic, created: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    for (path, text) in &public.0 {
        write_new(path, text.as_bytes(), created)?;
    }
    Ok(())
}

/// Resolve one `--new` seat's keys WITHOUT writing anything: judge the files
/// against the intent, then read them (`Adopt`) or generate them in memory
/// (`Mint`).
pub fn prepare_new_seat(
    dir: &ArtifactsDir,
    name: &str,
    intent: KeyIntent,
) -> anyhow::Result<NewSeatKeys> {
    judge_presence(name, intent, &KeyFiles::probe(dir, name)).map_err(anyhow::Error::msg)?;
    let public_files = [dir.endpoint_id_path(name), dir.capability_pub_path(name)];
    match intent {
        KeyIntent::Adopt => {
            let endpoint_hex = hex_encode(dir.secret(name)?.public().as_bytes());
            let path = dir.capability_secret_path(name);
            let seed = std::fs::read_to_string(&path)
                .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
            let seed = hex_decode32(seed.trim())
                .ok_or_else(|| anyhow::anyhow!("{}: not 32 hex-encoded bytes", path.display()))?;
            let capability_hex = hex_encode(&CapabilityKey::from_seed(&seed).public_bytes());
            // A public convenience file left by an earlier mint must not
            // contradict the secrets adopted here: later tools read it.
            for (path, want) in public_files.iter().zip([&endpoint_hex, &capability_hex]) {
                if let Ok(have) = std::fs::read_to_string(path)
                    && have.trim() != want.as_str()
                {
                    anyhow::bail!(
                        "--adopt {name:?}: {} does not match the adopted secret; move it away",
                        path.display()
                    );
                }
            }
            println!(
                "{name}: endpoint_id={endpoint_hex} capability_pubkey={capability_hex} (adopted)"
            );
            let missing: Vec<(PathBuf, String)> = public_files
                .iter()
                .zip([&endpoint_hex, &capability_hex])
                .filter(|(p, _)| !p.try_exists().unwrap_or(true))
                .map(|(p, text)| (p.clone(), text.clone()))
                .collect();
            let backfill = (!missing.is_empty()).then_some(PendingPublic(missing));
            Ok(NewSeatKeys {
                endpoint_hex,
                capability_hex,
                mint: None,
                backfill,
            })
        }
        KeyIntent::Mint => {
            // `write_minted` creates these too, with `create_new`: one already
            // there would fail it halfway, after the secrets landed.
            let in_way: Vec<String> = public_files
                .iter()
                .filter(|p| p.try_exists().unwrap_or(true))
                .map(|p| p.display().to_string())
                .collect();
            if !in_way.is_empty() {
                anyhow::bail!(
                    "--mint {name:?}: public key file(s) already exist: {}; move them away first",
                    in_way.join(", ")
                );
            }
            let mut transport_seed = [0u8; 32];
            OsRng.fill_bytes(&mut transport_seed);
            let mut capability_seed = [0u8; 32];
            OsRng.fill_bytes(&mut capability_seed);
            let endpoint_hex = hex_encode(
                iroh::SecretKey::from_bytes(&transport_seed)
                    .public()
                    .as_bytes(),
            );
            let capability_hex =
                hex_encode(&CapabilityKey::from_seed(&capability_seed).public_bytes());
            Ok(NewSeatKeys {
                endpoint_hex: endpoint_hex.clone(),
                capability_hex: capability_hex.clone(),
                backfill: None,
                mint: Some(PendingMint {
                    name: name.to_owned(),
                    transport_seed,
                    capability_seed,
                    endpoint_hex,
                    capability_hex,
                }),
            })
        }
    }
}

/// Write one minted seat's files: the two secrets (0600 on Unix; a Windows
/// composer gets the directory's inherited ACL), then the two public
/// convenience files. `create_new` refuses to overwrite anything.
///
/// Every file it creates is pushed onto `created` as soon as it exists (before
/// its bytes are written), so a caller can remove exactly what this run made
/// when a later step fails, a failed write included.
pub fn write_minted(
    dir: &ArtifactsDir,
    mint: &PendingMint,
    created: &mut Vec<PathBuf>,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(&dir.0)?;
    let name = &mint.name;
    let (endpoint_hex, capability_hex) = (&mint.endpoint_hex, &mint.capability_hex);
    let files: [(PathBuf, String, bool); 4] = [
        (
            dir.secret_path(name),
            hex_encode(&mint.transport_seed),
            true,
        ),
        (
            dir.capability_secret_path(name),
            hex_encode(&mint.capability_seed),
            true,
        ),
        (dir.endpoint_id_path(name), endpoint_hex.clone(), false),
        (dir.capability_pub_path(name), capability_hex.clone(), false),
    ];
    for (path, text, secret) in files {
        if secret {
            write_0600(&path, text.as_bytes(), created)?;
        } else {
            write_new(&path, text.as_bytes(), created)?;
        }
    }
    println!("{name}: endpoint_id={endpoint_hex} capability_pubkey={capability_hex} (minted)");
    Ok(())
}

/// Write with `create_new` + 0600: key material never lands readable or
/// silently overwrites an existing artifact.
///
/// The path is recorded in `created` as soon as `create_new` made the file, so
/// a write that fails after that (a full disk) is still cleaned up.
fn write_0600(path: &Path, bytes: &[u8], created: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts
        .open(path)
        .map_err(|e| anyhow::anyhow!("create {}: {e}", path.display()))?;
    created.push(path.to_path_buf());
    std::io::Write::write_all(&mut f, bytes)?;
    Ok(())
}

/// Write a public convenience file with `create_new`, recorded in `created`
/// as soon as it exists (as [`write_0600`]).
fn write_new(path: &Path, bytes: &[u8], created: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| anyhow::anyhow!("create {}: {e}", path.display()))?;
    created.push(path.to_path_buf());
    std::io::Write::write_all(&mut f, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch artifacts dir under the OS temp dir, removed on drop (the
    /// spike carries no `tempfile` dependency).
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "compose-keys-{}-{tag}-{}",
                std::process::id(),
                OsRng.next_u64()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The intent table: every `--new` states exactly one source.
    #[test]
    fn every_new_seat_states_exactly_one_key_source() {
        let new = names(&["a", "b"]);
        assert_eq!(
            plan_new_seats(&new, &names(&["a"]), &names(&["b"])),
            Ok(vec![
                ("a".to_owned(), KeyIntent::Mint),
                ("b".to_owned(), KeyIntent::Adopt)
            ])
        );
        let refused: &[(&[&str], &[&str], &[&str], &str)] = &[
            (&["a"], &[], &[], "states no key source"),
            (&["a"], &["a"], &["a"], "both --mint and --adopt"),
            (&["a"], &["a", "a"], &[], "given twice"),
            (&["a"], &["a", "z"], &[], "names no --new seat"),
            (&["a", "a"], &["a"], &[], "given twice"),
        ];
        for (new, mint, adopt, want) in refused {
            let got = plan_new_seats(&names(new), &names(mint), &names(adopt)).unwrap_err();
            assert!(got.contains(want), "{new:?}/{mint:?}/{adopt:?}: {got}");
        }
    }

    fn files(transport: bool, capability: bool) -> KeyFiles {
        KeyFiles {
            transport: (PathBuf::from("p.secret"), transport),
            capability: (PathBuf::from("p.capability.key"), capability),
        }
    }

    /// The presence table: `--mint` needs both absent, `--adopt` both present;
    /// every other state refuses and names the files in the way.
    #[test]
    fn mint_needs_no_keys_and_adopt_needs_both() {
        for (t, c, mint_ok, adopt_ok) in [
            (false, false, true, false),
            (true, true, false, true),
            (true, false, false, false),
            (false, true, false, false),
        ] {
            let f = files(t, c);
            assert_eq!(
                judge_presence("p", KeyIntent::Mint, &f).is_ok(),
                mint_ok,
                "{t}/{c}"
            );
            assert_eq!(
                judge_presence("p", KeyIntent::Adopt, &f).is_ok(),
                adopt_ok,
                "{t}/{c}"
            );
        }
        let err = judge_presence("p", KeyIntent::Mint, &files(true, false)).unwrap_err();
        assert!(
            err.contains("p.secret") && !err.contains("p.capability.key"),
            "{err}"
        );
        let err = judge_presence("p", KeyIntent::Adopt, &files(true, false)).unwrap_err();
        assert!(
            err.contains("p.capability.key") && !err.contains("p.secret,"),
            "{err}"
        );
    }

    /// The epoch-17 shape: keys minted by an earlier run are in the dir. A
    /// `--mint` refuses them by name, and nothing in the dir changes; the
    /// operator must say `--adopt` to use them.
    #[test]
    fn keys_left_by_an_earlier_mint_refuse_a_second_mint_and_nothing_is_written() {
        let tmp = Scratch::new("t");
        let dir = ArtifactsDir(tmp.0.clone());
        let first = prepare_new_seat(&dir, "frigg", KeyIntent::Mint).unwrap();
        write_minted(&dir, first.mint.as_ref().unwrap(), &mut Vec::new()).unwrap();
        let before = listing(&tmp.0);

        let again = prepare_new_seat(&dir, "frigg", KeyIntent::Mint)
            .err()
            .expect("a second --mint must refuse");
        assert!(again.to_string().contains("frigg.secret"), "{again}");
        assert_eq!(listing(&tmp.0), before, "a refusal writes nothing");

        let adopted = prepare_new_seat(&dir, "frigg", KeyIntent::Adopt).unwrap();
        assert_eq!(adopted.endpoint_hex, first.endpoint_hex);
        assert_eq!(adopted.capability_hex, first.capability_hex);
        assert!(adopted.mint.is_none());
        assert_eq!(listing(&tmp.0), before, "adopting writes nothing");
    }

    /// A box that booted proxd has no keys in the composer's dir: `--adopt`
    /// refuses by name instead of minting a key the seat does not hold.
    #[test]
    fn adopting_a_seat_with_no_keys_here_refuses_instead_of_minting() {
        let tmp = Scratch::new("t");
        let dir = ArtifactsDir(tmp.0.clone());
        let err = prepare_new_seat(&dir, "odin", KeyIntent::Adopt)
            .err()
            .expect("--adopt with no keys must refuse");
        assert!(err.to_string().contains("odin.secret"), "{err}");
        assert!(listing(&tmp.0).is_empty(), "nothing was minted");
    }

    /// A public convenience file left by an earlier mint that contradicts the
    /// secrets now adopted refuses `--adopt`: later tools read that file.
    #[test]
    fn adopting_over_a_contradicting_public_file_refuses() {
        let tmp = Scratch::new("stale-pub");
        let dir = ArtifactsDir(tmp.0.clone());
        let first = prepare_new_seat(&dir, "odin", KeyIntent::Mint).unwrap();
        write_minted(&dir, first.mint.as_ref().unwrap(), &mut Vec::new()).unwrap();
        std::fs::write(dir.endpoint_id_path("odin"), "00".repeat(32)).unwrap();
        let err = prepare_new_seat(&dir, "odin", KeyIntent::Adopt)
            .err()
            .expect("a contradicting endpoint-id must refuse --adopt");
        assert!(err.to_string().contains("odin.endpoint-id"), "{err}");
    }

    /// A write that fails partway reports exactly the files it had created, so
    /// the composer can remove them (and only them). Here the endpoint-id file
    /// appears between preparing and writing, so the third write fails.
    #[test]
    fn a_partial_mint_reports_exactly_the_files_it_created() {
        let tmp = Scratch::new("partial");
        let dir = ArtifactsDir(tmp.0.clone());
        let pending = prepare_new_seat(&dir, "lab", KeyIntent::Mint).unwrap();
        std::fs::write(dir.endpoint_id_path("lab"), "operator's").unwrap();
        let mut created = Vec::new();
        assert!(write_minted(&dir, pending.mint.as_ref().unwrap(), &mut created).is_err());
        assert_eq!(
            created,
            vec![dir.secret_path("lab"), dir.capability_secret_path("lab")],
            "the two secrets it made, never the file it found"
        );
    }

    /// A public file that appears AFTER an `--adopt` seat was judged makes
    /// `write_public` refuse, untouched and unrecorded, instead of being left
    /// beside the secrets unchecked. The test orders the steps itself, so the
    /// window the composer cannot close is driven here without a race (batch-5
    /// verifier, E2).
    #[test]
    fn a_public_file_that_appeared_after_judging_refuses_the_back_fill() {
        let tmp = Scratch::new("late-pub");
        let dir = ArtifactsDir(tmp.0.clone());
        let minted = prepare_new_seat(&dir, "lab", KeyIntent::Mint).unwrap();
        write_minted(&dir, minted.mint.as_ref().unwrap(), &mut Vec::new()).unwrap();
        std::fs::remove_file(dir.endpoint_id_path("lab")).unwrap();

        let adopted = prepare_new_seat(&dir, "lab", KeyIntent::Adopt).unwrap();
        let backfill = adopted
            .backfill
            .expect("the missing endpoint-id is back-filled");
        std::fs::write(dir.endpoint_id_path("lab"), "someone else's").unwrap();

        let mut created = Vec::new();
        assert!(write_public(&backfill, &mut created).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.endpoint_id_path("lab")).unwrap(),
            "someone else's",
            "the late file is left as found"
        );
        assert!(created.is_empty(), "and is never recorded for cleanup");
    }

    /// `prepare_new_seat` with `Mint` generates in memory only.
    #[test]
    fn preparing_a_mint_writes_nothing_until_write_minted() {
        let tmp = Scratch::new("t");
        let dir = ArtifactsDir(tmp.0.clone());
        let pending = prepare_new_seat(&dir, "lab", KeyIntent::Mint).unwrap();
        assert!(listing(&tmp.0).is_empty());
        write_minted(&dir, pending.mint.as_ref().unwrap(), &mut Vec::new()).unwrap();
        assert_eq!(
            listing(&tmp.0),
            names(&[
                "lab.capability.key",
                "lab.capability.pub",
                "lab.endpoint-id",
                "lab.secret"
            ])
        );
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}
