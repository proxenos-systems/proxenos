// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! mesh-root — the phone-root stand-in (P-256 CA), byzantion/1.2 shape.
//!
//! `provision` emits a complete artifacts directory in ONE invocation —
//! device iroh secrets, the pinned root public key, and BOTH membership
//! snapshots as byzantion/1.2 `SignedSnapshot`s (stage 1 = **epoch 1**,
//! everyone provisioned; stage 2 = **epoch 2**, one device revoked) — so the
//! P-256 root private key never touches disk: it lives for exactly this
//! process, the same never-persisted property the H9 scenario had in-process.
//! The mid-run revocation event in an evidence run is a file swap (copy
//! `snapshot-2.bin` over the relay's live snapshot path; the consumer's
//! install-iff-greater epoch check accepts 2 over 1 and refuses the reverse).
//!
//! A `--stranger` device gets an iroh secret but NO cert — the valid-key,
//! non-member endpoint the "unauthorized refused at the relay" criterion
//! dials with.
//!
//! `compose-request` (byzantion/3.3; v5 as of gortyn/1.1 Chunk E — the
//! grant block on ADR 0030's v4 rail) composes the ceremony request the
//! REAL phone root signs, against the INSTALLED snapshot artifact
//! (`--installed`, structurally decoded, deliberately verification-free —
//! the composer is untrusted by design and the phone's baseline diff is
//! the gate). The REQUIRED `installed_epoch` anti-rollback floor comes
//! from that artifact. Members split structurally: `--existing <uuid>`
//! carries an installed member forward (canonical shape + installed
//! membership, and not on the snapshot's revocation list, checked
//! compose-side as a convenience; keys verbatim from the installed
//! cert), `--new <petname>` enrolls a fresh seat (the
//! phone allocates the UUID) whose key source is STATED, `--adopt` the
//! keys already in `--artifacts` or `--mint` them there for a throwaway
//! seat, never inferred from what the dir holds (future/0056 item 1,
//! `compose_keys`). `--transition` is the one-time flag-day
//! mode (decision 12 step c): EVERY installed member re-enrolls as `new`,
//! keys verbatim, its retiring name as the proposed petname. The relay
//! ceiling discipline is unchanged: `--relay 'name=url[|region]'` per
//! entry, or `--lan-only` for the deliberate empty set — composing with
//! NEITHER refuses, so a forgotten ceiling can't silently cut the fleet's
//! relay (the phone's diff screen is the second gate).
//!
//! The grant plane rides the same unstated-intent-refuses discipline,
//! twice: `--grants <grants.json>` XOR `--grants-none`, and — with a
//! manifest — `--installed-grants <grant-set.bin>` XOR
//! `--no-installed-grants` (the bootstrap ceremony, floor 0). The
//! manifest is the COMPLETE desired standing set (revocation is by
//! omission); every binding is validated through the production codecs,
//! every pinned endpoint host through `canonical_endpoint_host`
//! refuse-with-suggestion, and an in-place edit of an installed grant_id
//! must pass the production `mint_compare` narrow-only rule — a widening
//! is expressed as omit + new id, never an edit. `--transition` composes
//! only with `--grants-none`: grants name seats, and a transition
//! ceremony's seats are all `new`.
//!
//! `--new-root` (release-readiness R4) is the re-root genesis: the
//! `--transition` roster (every installed member as `new`, keys verbatim,
//! the retiring uuid as the proposed petname), less the members on the
//! snapshot's revocation list, with `installed_epoch: 0`, so
//! a FRESH phone can sign it as its epoch 1. It refuses `--grants` for the
//! same reason (a grant names an existing seat; the standing grants ride a
//! second ceremony at epoch 2), and it prints the root being LEFT so that
//! an import on the old phone (29 → 30, an identity reset) is caught by eye.
//!
//! `provision --from-request` is the re-root REHEARSAL's stand-in for that
//! fresh phone (`tools/reroot/rehearse-loopback.sh`): it signs a genesis
//! request's `new` rows under a fresh in-process root, with fresh
//! uuids and the keys the request gives (a row with no capability key is
//! minted with none, and the output names it). Dev-software custody, never a
//! ceremony tool.

use iroh_mesh_spike::allowance::{
    AllowanceCommand, manifest_json, new_allowance, parse_allowance_args, reissue,
};
use iroh_mesh_spike::ceremony::{
    ceremony_request_v5, genesis_report, installed_members, petname_error, resolve_existing,
    rig_sign_genesis, root_fingerprint, transition_new_entries,
};
use iroh_mesh_spike::compose_keys::{plan_new_seats, prepare_new_seat, write_minted, write_public};
use iroh_mesh_spike::grants::{
    GrantsBlock, GrantsManifest, check_seats_in_existing, enforce_narrow_only,
    installed_grant_records, parse_grants_manifest,
};
use iroh_mesh_spike::m24::uuid_v4;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_encode, save_signed_snapshot};
use proxenos_mesh_cert::{
    CapabilityKey, CertPayload, MEMBER_CERT_MAX_REMAINING_LIFE_SECS, MeshRoot,
};
use rand_core::{OsRng, RngCore};
use std::fs::OpenOptions;
use std::io::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_VALIDITY_SECS: u64 = 30 * 24 * 3600;

fn usage() -> ! {
    eprintln!(
        "usage: mesh-root provision --out <dir> --device <uuid>... \
         [--stranger <name>] [--revoke <uuid>] [--validity-secs <n>]\n\
       mesh-root provision --out <dir> --from-request <request.json> [--validity-secs <n>]\n\
       mesh-root compose-request --installed <snapshot.bin> --out <file>\n\
         (--relay 'name=url[|region]'... | --lan-only)\n\
         (--transition | --new-root\n\
          | [--existing <uuid>]... [--new <petname>]... [--artifacts <dir>])\n\
         [--mint <petname> | --adopt <petname>]...  (exactly one per --new)\n\
         (--grants <grants.json> (--installed-grants <grant-set.bin> | --no-installed-grants)\n\
          | --grants-none)\n\
       mesh-root allowance new --grants <grants.json> --out <file>\n\
         --id <id> --seat <uuid> --subject-user <uuid>\n\
         --not-before <unix> --expires-at <unix>\n\
         --key <SHA256:...>... --kind <userauth|sshsig>...\n\
         [--user <name>... | --any-user]\n\
         [--dest-hostkey <SHA256:...>... | --any-destination] [--allow-unbound-destination]\n\
         [--namespace <namespace>...] [--allow-self-requester] [--requester <uuid>...]\n\
         (--unlimited | --uses <n>)\n\
       mesh-root allowance reissue <old-id> --id <new-id> --grants <grants.json>\n\
         --installed-grants <grant-set.bin> --out <file>\n\
         [--not-before <unix> --expires-at <unix>] [--unlimited | --uses <n>]\n\
         \n\
         provision emits into <dir>: root-pub.sec1, <name>.secret + <name>.endpoint-id +\n\
         <name>.capability.key + <name>.capability.pub per device (strangers get\n\
         keys but no cert), snapshot-1.bin (epoch 1 — everyone provisioned; member\n\
         certs carry their capability pubkey in the tag-9 slot), and — with\n\
         --revoke — snapshot-2.bin (epoch 2 — that device revoked). The root\n\
         private key is never written anywhere. Since format v3 (ADR 0030)\n\
         --device values must be canonical device UUIDs — mint refuses anything\n\
         else at runtime.\n\
         provision --from-request is the re-root rehearsal's stand-in for a\n\
         FRESH phone: it signs a --new-root request's members as epoch 1 under a\n\
         new in-process root with fresh uuids and the keys the request gives\n\
         (a row with no capability key is minted with none, and the output\n\
         names it), writing\n\
         root-pub.sec1, snapshot-1.bin and uuid-map.tsv (endpoint, new uuid,\n\
         proposed petname). It refuses existing members, grants, an\n\
         installed_epoch of 1 or more (the phone's floor), and two rows that\n\
         hold one endpoint or one capability key. Rig use only.\n\
         \n\
         compose-request writes a VERSION-5 ceremony request (fresh ceremony_id;\n\
         installed_epoch read from --installed, the anti-rollback floor) against\n\
         the INSTALLED snapshot, structurally decoded — the phone is the gate.\n\
         --existing carries an installed member forward (uuid must be canonical,\n\
         installed, not revoked; its cert's keys verbatim). --new enrolls a fresh seat\n\
         under a proposed petname (the phone allocates the UUID), and each --new\n\
         states where its keys come from: --adopt <petname> uses the keys already\n\
         in --artifacts (all must be there), --mint <petname> generates them\n\
         there for a throwaway seat (none may exist; written 0600 on Unix, the\n\
         directory's inherited ACL on Windows). Nothing is minted unless every\n\
         other check passed. --transition is the one-time flag-day mode:\n\
         every installed member re-enrolls as new, keys verbatim, its retiring\n\
         name as the proposed petname (grants compose only with --grants-none\n\
         there — a transition's seats are all new). --new-root is the same\n\
         roster less any revoked member, at installed_epoch 0: the genesis a NEW\n\
         root's fresh phone signs as epoch 1 (--grants-none only; it prints the old\n\
         root's fingerprint — import it on the NEW phone only). The ceiling must be\n\
         explicit: repeat --relay per entry, or pass --lan-only for the\n\
         deliberate empty set — neither refuses. In --relay the first `|`\n\
         marks the region, so an address whose path holds `|` cannot be\n\
         given here. The grant plane must be\n\
         stated the same way: --grants <grants.json> (the COMPLETE desired\n\
         standing set — revocation is by omission) or --grants-none (the\n\
         plane untouched); with a manifest, state the floor: --installed-grants\n\
         <grant-set.bin> (seq + the narrow-only parents read structurally) or\n\
         --no-installed-grants (the bootstrap ceremony). An existing --out\n\
         file is preserved byte-identical (the on-device replay check\n\
         re-imports that exact artifact).\n\
         \n\
         allowance new adds one allowance to the manifest: an ssh-signing\n\
         record marked human_in_loop, so every use waits for a human approval\n\
         at the seat (today: Touch ID on a Mac). Its budget is stated, never\n\
         defaulted: --unlimited (no cap; every ask still waits for a touch) or\n\
         --uses <n> (each ask spends one use, answered or not). The other\n\
         flags are the ssh-signing binding's fields: --key and --kind always;\n\
         for userauth, --user or --any-user and a destination (--dest-hostkey,\n\
         --any-destination or --allow-unbound-destination); for sshsig,\n\
         --namespace; and who may request a signature, --allow-self-requester\n\
         (this seat) and/or --requester <uuid> (a peer seat).\n\
         allowance reissue copies an INSTALLED record (read from\n\
         --installed-grants) under the new id you name, omitting the old id;\n\
         only the window and the budget may change, and each is kept when not\n\
         stated. It refuses an old id that is not installed, a new id that is\n\
         installed or already in the manifest (a grant id is never reused),\n\
         and a manifest that edits the old record. The phone shows the pair as\n\
         one REISSUED card. Both write the edited manifest to --out, never\n\
         overwriting a file, and change nothing else: compose the ceremony\n\
         from it with compose-request --grants <out>, which checks it again."
    );
    std::process::exit(2);
}

struct Args {
    out: std::path::PathBuf,
    /// A genesis request to sign instead of `--device` keys (the rig's
    /// fresh-phone stand-in); exclusive with `--device`/`--stranger`/`--revoke`.
    from_request: Option<std::path::PathBuf>,
    devices: Vec<String>,
    strangers: Vec<String>,
    revoke: Option<String>,
    validity_secs: u64,
}

struct ComposeArgs {
    /// The installed `SignedSnapshot` artifact — REQUIRED: the source of the
    /// v4 `installed_epoch` floor and the member material.
    installed: std::path::PathBuf,
    /// Where `--new` seats' keys are read-or-generated (required iff `--new`).
    artifacts: Option<std::path::PathBuf>,
    existing: Vec<String>,
    new: Vec<String>,
    /// The one-time flag-day mode: every installed member re-enrolls as
    /// `new` (mutually exclusive with `--existing`/`--new`).
    transition: bool,
    /// The re-root genesis: the transition roster at `installed_epoch` 0
    /// (mutually exclusive with `--transition`/`--existing`/`--new`).
    new_root: bool,
    out: std::path::PathBuf,
    /// The stated relay ceiling: `(name, url, region)` per `--relay`.
    relays: Vec<(String, String, Option<String>)>,
    /// The deliberate empty ceiling. Exactly one of `--relay.../--lan-only`
    /// shapes is required — an unstated ceiling refuses at parse.
    lan_only: bool,
    /// The grants manifest (the complete desired standing set). Exactly one
    /// of `--grants`/`--grants-none` is required — the ceiling discipline,
    /// applied to the grant plane.
    grants: Option<std::path::PathBuf>,
    /// The deliberate grants-untouched ceremony (`{"op":"none"}`).
    grants_none: bool,
    /// The installed `grant-set.bin` — the `installed_seq` floor and the
    /// narrow-only parents. With `--grants`, exactly one of this and
    /// `--no-installed-grants` is required.
    installed_grants: Option<std::path::PathBuf>,
    /// The bootstrap ceremony: no set installed anywhere yet, floor 0.
    no_installed_grants: bool,
    /// `--new` seats whose keys are generated here (none may exist yet).
    mint: Vec<String>,
    /// `--new` seats whose keys are already in `--artifacts` (all must).
    adopt: Vec<String>,
}

/// One `--relay` value: `name=url[|region]`, the `position`th (1-based); a
/// malformed value is refused by its position, never by its text.
fn parse_relay(value: &str, position: usize) -> Result<(String, String, Option<String>), String> {
    let malformed = || {
        format!("--relay {position}: expected name=url or name=url|region, name and url non-empty")
    };
    let (name, rest) = value.split_once('=').ok_or_else(malformed)?;
    let (url, region) = match rest.split_once('|') {
        Some((url, region)) => (url, Some(region.to_string())),
        None => (rest, None),
    };
    if name.is_empty() || url.is_empty() {
        return Err(malformed());
    }
    Ok((name.to_string(), url.to_string(), region))
}

fn parse_compose_args(mut args: std::env::Args) -> ComposeArgs {
    let mut installed = None;
    let mut artifacts = None;
    let mut existing = Vec::new();
    let mut new = Vec::new();
    let mut transition = false;
    let mut new_root = false;
    let mut out = None;
    let mut relays = Vec::new();
    let mut lan_only = false;
    let mut grants = None;
    let mut grants_none = false;
    let mut installed_grants = None;
    let mut no_installed_grants = false;
    let mut mint = Vec::new();
    let mut adopt = Vec::new();
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--installed" => installed = Some(value().into()),
            "--artifacts" => artifacts = Some(value().into()),
            "--existing" => existing.push(value()),
            "--new" => new.push(value()),
            "--transition" => transition = true,
            "--new-root" => new_root = true,
            "--out" => out = Some(value().into()),
            "--relay" => {
                let relay = parse_relay(&value(), relays.len() + 1).unwrap_or_else(|e| {
                    eprintln!("{e}");
                    usage()
                });
                relays.push(relay);
            }
            "--lan-only" => lan_only = true,
            "--grants" => grants = Some(value().into()),
            "--grants-none" => grants_none = true,
            "--installed-grants" => installed_grants = Some(value().into()),
            "--no-installed-grants" => no_installed_grants = true,
            "--mint" => mint.push(value()),
            "--adopt" => adopt.push(value()),
            _ => usage(),
        }
    }
    let (Some(installed), Some(out)) = (installed, out) else {
        usage()
    };
    // Membership must be STATED one way: a whole-roster mode (transition or
    // new-root, each deriving it from the installed snapshot), or explicit
    // rows — never two, never none.
    let whole_roster = transition || new_root;
    if transition && new_root {
        usage();
    }
    if whole_roster && (!existing.is_empty() || !new.is_empty()) {
        usage();
    }
    if !whole_roster && existing.is_empty() && new.is_empty() {
        usage();
    }
    // A --new seat's keys live in --artifacts; nothing else needs the dir.
    if !new.is_empty() && artifacts.is_none() {
        usage();
    }
    // --mint/--adopt state a --new seat's key source; with no --new (or
    // under --transition) they would be silently ignored.
    if new.is_empty() && (!mint.is_empty() || !adopt.is_empty()) {
        usage();
    }
    // The ceiling must be STATED: relays given, or --lan-only, never both,
    // never neither (a forgotten flag must not compose an empty ceiling).
    if relays.is_empty() != lan_only {
        usage();
    }
    // The grant plane must be STATED the same way: a manifest or an explicit
    // none — a forgotten flag must not compose a plane-untouched ceremony.
    if grants.is_some() == grants_none {
        usage();
    }
    // With a manifest, the installed floor must be stated too: the artifact,
    // or the explicit bootstrap. Without one, neither belongs.
    if grants.is_some() {
        if installed_grants.is_some() == no_installed_grants {
            usage();
        }
    } else if installed_grants.is_some() || no_installed_grants {
        usage();
    }
    // A transition or genesis ceremony's seats are all `new`, and a grant on
    // a new member is inexpressible — so grants compose only with
    // --grants-none.
    if whole_roster && grants.is_some() {
        usage();
    }
    ComposeArgs {
        installed,
        artifacts,
        existing,
        new,
        transition,
        new_root,
        out,
        relays,
        lan_only,
        grants,
        grants_none,
        installed_grants,
        no_installed_grants,
        mint,
        adopt,
    }
}

/// The relay set rule, refused at compose before anything is read or
/// written: `proxenos_mesh_cert::relay_set_input_errors`, the one rule mint,
/// the phone's decode and the app's composer also apply, so a request this
/// composer writes is one the phone will decode and mint will sign. The
/// first refusal is named by position and shows no invisible or non-ASCII
/// character of a value (a look-alike or invisible character must not
/// reach the terminal that reports it).
fn check_relays(relays: &[(String, String, Option<String>)]) -> anyhow::Result<()> {
    let entries: Vec<proxenos_mesh_cert::RelayEntry> = relays
        .iter()
        .map(|(name, url, region)| proxenos_mesh_cert::RelayEntry {
            name: name.clone(),
            url: url.clone(),
            region: region.clone().unwrap_or_default(),
            roles: 0,
        })
        .collect();
    match proxenos_mesh_cert::relay_set_input_errors(&entries)
        .into_iter()
        .next()
    {
        Some((position, reason)) => anyhow::bail!("--relay {position}: {reason}"),
        None => Ok(()),
    }
}

fn compose_request(args: ComposeArgs) -> anyhow::Result<()> {
    check_relays(&args.relays)?;
    let snapshot_bytes = std::fs::read(&args.installed)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", args.installed.display()))?;
    let snapshot = installed_members(&snapshot_bytes)?;
    let (installed_epoch, installed) = (snapshot.epoch, &snapshot.members);
    println!(
        "{}: epoch {installed_epoch}, {} installed member(s) (structural decode — \
         the phone's baseline diff is the gate)",
        args.installed.display(),
        installed.len()
    );

    // The floor the request carries: the installed epoch, except for a
    // new-root genesis, whose fresh phone has signed nothing (epoch 1 must be
    // above it; `--transition`'s installed epoch would refuse there).
    let request_floor = if args.new_root {
        let old_root = &snapshot.authority_sec1;
        println!(
            "NEW ROOT ONLY: this genesis is for a FRESH phone's epoch 1. The root being LEFT is \
             fingerprint {} (sha256 {}); if the phone you are about to import on shows that \
             fingerprint, STOP: the old phone would sign epoch {} and remove every member.",
            root_fingerprint(old_root),
            hex_encode(&proxenos_mesh_cert::root_pub_hash(old_root)),
            installed_epoch + 1,
        );
        0
    } else {
        installed_epoch
    };

    let mut pending_mints = Vec::new();
    let mut pending_backfills = Vec::new();
    let (existing, new) = if args.transition || args.new_root {
        let mode = if args.new_root {
            "new-root"
        } else {
            "transition"
        };
        // A new root never re-enrolls a revoked device: its genesis leaves
        // the installed revocation list's members out by construction.
        // --transition keeps B4's recorded hand-strip disposition.
        let revoked: &[String] = if args.new_root {
            &snapshot.revoked
        } else {
            &[]
        };
        for uuid in revoked {
            println!(
                "{mode}: {uuid} is REVOKED in the installed snapshot — left out of the genesis"
            );
        }
        let new = transition_new_entries(installed, revoked)?;
        for (endpoint_hex, _, petname) in &new {
            println!(
                "{mode}: endpoint {}… re-enrolls as NEW (proposed petname \
                 {:?}, keys verbatim from the installed cert)",
                &endpoint_hex[..8],
                petname.as_deref().unwrap_or(""),
            );
        }
        (Vec::new(), new)
    } else {
        let existing = resolve_existing(installed, &snapshot.revoked, &args.existing)?;
        for (uuid, ..) in &existing {
            println!("existing: {uuid} (keys verbatim from the installed cert)");
        }
        let mut new = Vec::new();
        if !args.new.is_empty() {
            // Nothing is written here: a --mint seat's keys are generated in
            // memory and land only after every other fallible step has passed
            // (future/0056 item 1, `compose_keys`).
            let dir = ArtifactsDir(args.artifacts.clone().expect("checked at parse"));
            let plan =
                plan_new_seats(&args.new, &args.mint, &args.adopt).map_err(anyhow::Error::msg)?;
            for (petname, intent) in &plan {
                if let Some(reason) = petname_error(petname) {
                    anyhow::bail!("--new {petname:?}: {reason}");
                }
                let keys = prepare_new_seat(&dir, petname, *intent)?;
                new.push((
                    keys.endpoint_hex,
                    keys.capability_hex,
                    Some(petname.clone()),
                ));
                pending_mints.extend(keys.mint);
                pending_backfills.extend(keys.backfill);
            }
        }
        (existing, new)
    };

    let grants_block = if args.grants_none {
        println!("grants: none — the grant plane is structurally untouched by this ceremony");
        GrantsBlock::None
    } else {
        let manifest_path = args.grants.as_ref().expect("checked at parse");
        let manifest_bytes = std::fs::read(manifest_path)
            .map_err(|e| anyhow::anyhow!("read {}: {e}", manifest_path.display()))?;
        let manifest = parse_grants_manifest(&manifest_bytes)?;
        let (installed_seq, installed_records) = match &args.installed_grants {
            Some(path) => {
                let bytes = std::fs::read(path)
                    .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
                let (seq, records) = installed_grant_records(&bytes)?;
                println!(
                    "{}: installed grant seq {seq}, {} record(s) (structural decode — \
                     the phone's floor and the narrow-only parents)",
                    path.display(),
                    records.len()
                );
                (seq, records)
            }
            // The bootstrap ceremony — no set is installed anywhere, so the
            // floor is 0 and there are no narrow-only parents.
            None => {
                debug_assert!(args.no_installed_grants, "checked at parse");
                println!(
                    "grants: bootstrap ceremony (--no-installed-grants) — installed_seq floor 0"
                );
                (0, Vec::new())
            }
        };
        check_seats_in_existing(&manifest.records, &existing)?;
        enforce_narrow_only(&manifest.records, &installed_records)?;
        let edited_in_place = manifest
            .records
            .iter()
            .filter(|row| installed_records.iter().any(|p| p.grant_id == row.grant_id))
            .count();
        println!(
            "grants: replace — {} record(s), installed_seq floor {installed_seq}, {} carried \
             id(s) checked narrow-only through mint_compare (an unchanged record passes); \
             revocation is by omission ({} installed id(s) not carried forward)",
            manifest.records.len(),
            edited_in_place,
            installed_records
                .iter()
                .filter(|p| !manifest.records.iter().any(|r| r.grant_id == p.grant_id))
                .count(),
        );
        GrantsBlock::Replace {
            installed_seq,
            refresh_interval_secs: manifest.refresh_interval_secs,
            records: manifest.records,
        }
    };

    let mut id_bytes = [0u8; 16];
    OsRng.fill_bytes(&mut id_bytes);
    let request = ceremony_request_v5(
        &uuid_v4(id_bytes),
        &existing,
        &grants_block,
        request_floor,
        &new,
        &args.relays,
    );
    let request_bytes = serde_json::to_vec_pretty(&request)?;

    if !pending_mints.is_empty() || !pending_backfills.is_empty() {
        // Claim --out BEFORE writing any key or public file: an --out that cannot be created (an
        // existing, preserved request composed with other keys, or a missing
        // parent dir) must refuse while nothing is written yet.
        let mut out = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&args.out)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => anyhow::bail!(
                "{}: exists, so this run would not write a request, and the keys or public \
                 files it writes would belong to no request; move it away to compose fresh",
                args.out.display()
            ),
            Err(e) => anyhow::bail!("create {}: {e}", args.out.display()),
        };
        let dir = ArtifactsDir(args.artifacts.clone().expect("checked at parse"));
        // Every file this run creates is recorded, so a failure removes
        // exactly those and nothing an operator put there.
        let mut created = Vec::new();
        let minted = pending_mints
            .iter()
            .try_for_each(|mint| write_minted(&dir, mint, &mut created))
            .and_then(|()| {
                pending_backfills
                    .iter()
                    .try_for_each(|public| write_public(public, &mut created))
            })
            .and_then(|()| Ok(out.write_all(&request_bytes)?));
        if let Err(e) = minted {
            drop(out);
            for path in created.iter().chain([&args.out]) {
                let _ = std::fs::remove_file(path);
            }
            return Err(e);
        }
    } else if !write_new_file(&args.out, &request_bytes)? {
        println!(
            "{}: existing — preserved byte-identical (the on-device replay \
             check re-imports that exact artifact; delete it to compose fresh)",
            args.out.display()
        );
        return Ok(());
    }
    println!(
        "wrote {} (version 5, installed_epoch {request_floor}, {} existing, \
         {} new, {} relays{}, grants {}, fresh ceremony_id)",
        args.out.display(),
        existing.len(),
        new.len(),
        args.relays.len(),
        if args.lan_only { " — LAN-only" } else { "" },
        match &grants_block {
            GrantsBlock::None => "none".to_string(),
            GrantsBlock::Replace { records, .. } => format!("replace({} records)", records.len()),
        },
    );
    Ok(())
}

/// Create one ceremony artifact exactly once. `create_new` makes the
/// never-overwrite promise atomic across concurrent composers and refuses an
/// existing symlink as an existing path too; an `exists()` precheck cannot.
fn write_new_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<bool> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            file.write_all(bytes)?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

fn parse_provision_args(mut args: std::env::Args) -> Args {
    let mut out = None;
    let mut from_request = None;
    let mut devices = Vec::new();
    let mut strangers = Vec::new();
    let mut revoke = None;
    let mut validity_secs = DEFAULT_VALIDITY_SECS;
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--out" => out = Some(value().into()),
            "--from-request" => from_request = Some(value().into()),
            "--device" => devices.push(value()),
            "--stranger" => strangers.push(value()),
            "--revoke" => revoke = Some(value()),
            "--validity-secs" => {
                validity_secs = value().parse().unwrap_or_else(|_| usage());
                // The member-cert ceiling is also the longest lifetime a signer
                // may choose (ADR 0028 decision 20): verifiers refuse a cert
                // with more remaining life than it plus a one-day skew
                // allowance, so a longer lifetime mints members that drop.
                if validity_secs > MEMBER_CERT_MAX_REMAINING_LIFE_SECS {
                    eprintln!(
                        "--validity-secs {validity_secs} exceeds the member-cert ceiling \
                         ({MEMBER_CERT_MAX_REMAINING_LIFE_SECS} s, {} days), the longest \
                         lifetime a signer may choose",
                        MEMBER_CERT_MAX_REMAINING_LIFE_SECS / 86_400
                    );
                    std::process::exit(2);
                }
            }
            _ => usage(),
        }
    }
    let Some(out) = out else { usage() };
    if !provision_shape_ok(
        from_request.is_some(),
        devices.len(),
        !strangers.is_empty() || revoke.is_some(),
    ) {
        usage();
    }
    if let Some(r) = &revoke
        && !devices.contains(r)
    {
        eprintln!("--revoke {r}: not one of the provisioned --device names");
        std::process::exit(2);
    }
    Args {
        out,
        from_request,
        devices,
        strangers,
        revoke,
        validity_secs,
    }
}

fn main() -> anyhow::Result<()> {
    let mut argv = std::env::args();
    let _bin = argv.next();
    match argv.next().as_deref() {
        Some("provision") => provision(parse_provision_args(argv)),
        Some("compose-request") => compose_request(parse_compose_args(argv)),
        Some("allowance") => allowance(argv),
        _ => usage(),
    }
}

/// `allowance new` / `allowance reissue`: edit the grants manifest
/// (`iroh_mesh_spike::allowance`), write it to `--out`, and say what changed.
fn allowance(argv: std::env::Args) -> anyhow::Result<()> {
    let command = parse_allowance_args(argv).unwrap_or_else(|reason| {
        eprintln!("mesh-root allowance: {reason}");
        usage()
    });
    let budget = |use_count: Option<u32>| match use_count {
        Some(n) => format!("{n} uses"),
        None => "unlimited".to_string(),
    };
    match command {
        AllowanceCommand::New(a) => {
            let edited = new_allowance(&read_manifest(&a.grants)?, &a)?;
            write_manifest(&a.out, &edited)?;
            println!(
                "allowance {:?}: ssh-signing, human in loop, {}, window {} → {}; wrote {} \
                 ({} record(s)) — compose the ceremony with compose-request --grants {}",
                a.id,
                budget(a.budget.use_count()),
                a.not_before_unix,
                a.expires_at_unix,
                a.out.display(),
                edited.records.len(),
                a.out.display(),
            );
        }
        AllowanceCommand::Reissue(r) => {
            let bytes = std::fs::read(&r.installed_grants)
                .map_err(|e| anyhow::anyhow!("read {}: {e}", r.installed_grants.display()))?;
            let (seq, installed) = installed_grant_records(&bytes)?;
            let done = reissue(&read_manifest(&r.grants)?, &installed, &r)?;
            write_manifest(&r.out, &done.manifest)?;
            println!(
                "reissue {:?} → {:?} (installed grant seq {seq}): window {} → {} becomes {} → {}, \
                 budget {} becomes {}; {:?} is omitted (revoked by omission) — wrote {} ({} \
                 record(s)); the phone shows the pair as one REISSUED card",
                done.old.grant_id,
                done.new.grant_id,
                done.old.not_before_unix,
                done.old.expires_at_unix,
                done.new.not_before_unix,
                done.new.expires_at_unix,
                budget(done.old.use_count),
                budget(done.new.use_count),
                done.old.grant_id,
                r.out.display(),
                done.manifest.records.len(),
            );
        }
    }
    Ok(())
}

fn read_manifest(path: &std::path::Path) -> anyhow::Result<GrantsManifest> {
    let bytes = std::fs::read(path).map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
    parse_grants_manifest(&bytes)
}

/// The edited manifest, written once: an existing `--out` is refused, never
/// overwritten (unlike compose-request's request file, nothing re-imports it,
/// so a silent keep would hide that the edit did not land).
fn write_manifest(path: &std::path::Path, manifest: &GrantsManifest) -> anyhow::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(&manifest_json(manifest))?;
    bytes.push(b'\n');
    if !write_new_file(path, &bytes)? {
        anyhow::bail!(
            "{}: exists — the edited manifest never overwrites a file; name a new --out",
            path.display()
        );
    }
    Ok(())
}

fn provision(args: Args) -> anyhow::Result<()> {
    std::fs::create_dir_all(&args.out)?;
    let dir = ArtifactsDir(args.out.clone());

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let root = MeshRoot::generate();

    if let Some(request_path) = &args.from_request {
        let request = std::fs::read(request_path)
            .map_err(|e| anyhow::anyhow!("read {}: {e}", request_path.display()))?;
        let (snapshot, allocations) = rig_sign_genesis(&root, &request, now, args.validity_secs)?;
        let report = genesis_report(&snapshot, &allocations)?;
        // Every artifact is created once, and all three are checked BEFORE
        // the first write: a re-run must not leave a second root's
        // root-pub.sec1 beside the first root's snapshot.
        let outputs = [
            dir.root_pub_path(),
            dir.snapshot_path(1),
            dir.0.join("uuid-map.tsv"),
        ];
        if let Some(existing) = outputs.iter().find(|p| p.exists()) {
            anyhow::bail!(
                "{}: exists — provision never overwrites an artifact; nothing was written",
                existing.display()
            );
        }
        let map = allocations
            .iter()
            .map(|(endpoint, uuid, petname)| {
                format!("{endpoint}\t{uuid}\t{}\n", petname.as_deref().unwrap_or(""))
            })
            .collect::<String>();
        let [root_pub_out, snapshot_out, map_out] = outputs;
        for (path, bytes) in [
            (root_pub_out, root.root_public_sec1()),
            (snapshot_out, prost::Message::encode_to_vec(&snapshot)),
            (map_out, map.into_bytes()),
        ] {
            if !write_new_file(&path, &bytes)? {
                anyhow::bail!(
                    "{}: exists — provision never overwrites an artifact",
                    path.display()
                );
            }
        }
        for line in &report {
            println!("{line}");
        }
        println!(
            "snapshot-1.bin: epoch 1 under the new root {} — {} member(s); uuid-map.tsv \
             written; the root PRIVATE key was never persisted",
            root_fingerprint(&root.root_public_sec1()),
            allocations.len(),
        );
        return Ok(());
    }

    std::fs::write(dir.root_pub_path(), root.root_public_sec1())?;

    let mut certs = Vec::new();
    for (name, minted) in args
        .devices
        .iter()
        .map(|d| (d, true))
        .chain(args.strangers.iter().map(|s| (s, false)))
    {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let secret = iroh::SecretKey::from_bytes(&seed);
        let endpoint_id = *secret.public().as_bytes();
        std::fs::write(dir.secret_path(name), hex_encode(&seed))?;
        std::fs::write(dir.endpoint_id_path(name), hex_encode(&endpoint_id))?;
        // byzantion/3.1: the distinct capability keypair, emitted for every
        // device (strangers too — symmetric with the transport secret; a
        // stranger's is the non-member-issuer negative-test artifact).
        let mut cap_seed = [0u8; 32];
        OsRng.fill_bytes(&mut cap_seed);
        let cap_key = CapabilityKey::from_seed(&cap_seed);
        std::fs::write(dir.capability_secret_path(name), hex_encode(&cap_seed))?;
        std::fs::write(
            dir.capability_pub_path(name),
            hex_encode(&cap_key.public_bytes()),
        )?;
        if minted {
            certs.push(root.mint(CertPayload {
                endpoint_id: endpoint_id.to_vec(),
                device_uuid: name.clone(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: now + args.validity_secs,
                format_version: 0, // stamped by mint
                // byzantion/3.1: dev-provisioned certs attest the capability
                // key emitted beside them — the self-consistent artifact set
                // (the real fleet gets this via the epoch-4 ceremony).
                capability_pubkey: cap_key.public_bytes().to_vec(),
                transport_key_kind: 0, // stamped by mint
                not_before_unix: 0,
                key_provenance: 0,       // stamped by mint (dev_software)
                issuer_key_sec1: vec![], // stamped by mint (self-rooted)
            })?);
        }
        println!(
            "{name}: endpoint_id={} ({})",
            hex_encode(&endpoint_id),
            if minted {
                "member"
            } else {
                "stranger — no cert"
            }
        );
    }

    let stage1 = root.sign_snapshot(1, &certs, &[])?;
    save_signed_snapshot(&stage1, &dir.snapshot_path(1))?;
    println!(
        "snapshot-1.bin: epoch 1 — {} member cert(s), no revocation",
        certs.len()
    );

    if let Some(revoked) = &args.revoke {
        let stage2 = root.sign_snapshot(2, &certs, &[revoked.as_str()])?;
        save_signed_snapshot(&stage2, &dir.snapshot_path(2))?;
        println!("snapshot-2.bin: epoch 2 — {revoked} revoked (the mid-run swap artifact)");
    }

    println!(
        "root-pub.sec1 written; the root PRIVATE key was never persisted \
         (it dies with this process)"
    );
    Ok(())
}

/// `provision`'s member source: a request XOR at least one `--device`.
/// `--stranger` / `--revoke` qualify the device path and are refused beside a
/// request; a CA with no member (strangers only, or nothing) is never minted.
fn provision_shape_ok(from_request: bool, devices: usize, device_extras: bool) -> bool {
    if from_request {
        devices == 0 && !device_extras
    } else {
        devices > 0
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Args, ComposeArgs, check_relays, compose_request, parse_relay, provision,
        provision_shape_ok, write_new_file,
    };

    fn relay(name: &str, url: &str, region: Option<&str>) -> (String, String, Option<String>) {
        (
            name.to_string(),
            url.to_string(),
            region.map(str::to_string),
        )
    }

    /// Every relay installed in a snapshot today composes, alone (with and
    /// without a region) and as one set.
    #[test]
    fn compose_accepts_every_installed_relay() {
        let installed = [
            relay(
                "fsn1",
                "https://fsn1.relay.proxenos.systems",
                Some("eu-fsn1"),
            ),
            relay(
                "hel1",
                "https://hel1.relay.proxenos.systems",
                Some("eu-hel1"),
            ),
            relay(
                "usw1-1",
                "https://usw1-1.relay.beta.proxenos.systems",
                Some("us-west"),
            ),
        ];
        check_relays(&installed).unwrap();
        for one in installed.iter().cloned().chain([relay(
            "fsn1",
            "https://fsn1.relay.proxenos.systems",
            None,
        )]) {
            check_relays(&[one]).unwrap();
        }
    }

    /// `compose-request` applies the rule FIRST: a refused relay stops it
    /// before the installed snapshot is read (it does not exist here, so a
    /// later check would fail on the read instead) and before `--out` is
    /// created.
    #[test]
    fn compose_request_refuses_a_bad_relay_before_reading_or_writing() {
        let dir = tempfile_dir("relay-first");
        let out = dir.join("request.json");
        let args = ComposeArgs {
            installed: dir.join("no-such-snapshot.bin"),
            artifacts: None,
            existing: vec!["00000000-0000-4000-8000-0000000000aa".to_string()],
            new: vec![],
            transition: false,
            new_root: false,
            out: out.clone(),
            relays: vec![relay("fsn1", "https://FSN1.relay.proxenos.systems", None)],
            lan_only: false,
            grants: None,
            grants_none: true,
            installed_grants: None,
            no_installed_grants: false,
            mint: vec![],
            adopt: vec![],
        };
        let err = compose_request(args).unwrap_err().to_string();
        assert!(
            err.starts_with(
                "--relay 1: url is not in its canonical spelling; \
                 use \"https://fsn1.relay.proxenos.systems\""
            ),
            "{err:?}"
        );
        assert!(!out.exists(), "--out was created before the relay check");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The relay input rule refuses at compose, by position, naming the fix
    /// and never echoing the value.
    #[test]
    fn compose_refuses_a_relay_the_input_rule_refuses() {
        let fsn1 = "https://fsn1.relay.proxenos.systems";
        let cases = [
            (
                relay("fsn1", "https://fsn1.relay.pr\u{43e}xenos.systems", None),
                "--relay 2: url is not in its canonical spelling; \
                 use \"https://fsn1.relay.xn--prxenos-bjg.systems\"",
            ),
            (
                relay("fsn1", "https://fsn1.relay.prox\u{200b}enos.systems", None),
                "--relay 2: url is not in its canonical spelling; use \"https://fsn1.relay.proxenos.systems\"",
            ),
            (
                relay("f\u{455}n1", fsn1, None),
                "--relay 2: name is not in the grant-id grammar",
            ),
            (
                relay("fsn1", fsn1, Some("EU fsn1")),
                "--relay 2: region is not in the grant-id grammar",
            ),
        ];
        for (bad, want) in cases {
            let input = [
                relay("hel1", "https://hel1.relay.proxenos.systems", None),
                bad,
            ];
            let err = check_relays(&input).unwrap_err().to_string();
            assert!(
                err.starts_with(want),
                "{err:?} does not start with {want:?}"
            );
            assert!(err.is_ascii(), "{err:?}");
        }
    }

    /// A refused relay is named by its own position, not the last one: the
    /// refused relay comes FIRST, ahead of an installed one.
    #[test]
    fn compose_names_a_refused_relay_by_its_own_position() {
        let input = [
            relay("fsn1", "https://fsn1.relay.pr\u{43e}xenos.systems", None),
            relay("hel1", "https://hel1.relay.proxenos.systems", None),
        ];
        assert_eq!(
            check_relays(&input).unwrap_err().to_string(),
            "--relay 1: url is not in its canonical spelling; \
             use \"https://fsn1.relay.xn--prxenos-bjg.systems\""
        );
    }

    /// A duplicate is refused at compose, as mint and the phone refuse it: by
    /// its position and the one it repeats, never its text.
    #[test]
    fn compose_refuses_a_duplicate_relay_by_its_position() {
        let names = [
            relay("west", "https://a.relay.proxenos.systems", None),
            relay("hel1", "https://hel1.relay.proxenos.systems", None),
            relay("west", "https://b.relay.proxenos.systems", None),
        ];
        assert_eq!(
            check_relays(&names).unwrap_err().to_string(),
            "--relay 3: name repeats relay entry 1"
        );
        let urls = [
            relay("fsn1", "https://fsn1.relay.proxenos.systems", None),
            relay("fsn2", "https://fsn1.relay.proxenos.systems/", None),
        ];
        assert_eq!(
            check_relays(&urls).unwrap_err().to_string(),
            "--relay 2: url repeats relay entry 1 after parse"
        );
    }

    /// A malformed `--relay` is refused by its own position, never its text;
    /// a well-formed one splits at the first `|`.
    #[test]
    fn a_malformed_relay_flag_is_named_by_its_position() {
        let refusal = "expected name=url or name=url|region, name and url non-empty";
        for value in ["west=", "=https://a.example", "west", "west=|eu"] {
            assert_eq!(
                parse_relay(value, 2),
                Err(format!("--relay 2: {refusal}")),
                "{value:?}"
            );
        }
        assert_eq!(
            parse_relay("west=https://a.example|eu-west", 1),
            Ok((
                "west".to_string(),
                "https://a.example".to_string(),
                Some("eu-west".to_string())
            ))
        );
    }

    /// A genesis request over one real key pair (the composer's shape).
    fn genesis_request(dir: &std::path::Path) -> std::path::PathBuf {
        let capability = proxenos_mesh_cert::CapabilityKey::from_seed(&[9u8; 32]);
        let new = vec![(
            "01".repeat(32),
            iroh_mesh_spike::snapshot::hex_encode(&capability.public_bytes()),
            None,
        )];
        let request = iroh_mesh_spike::ceremony::ceremony_request_v5(
            "id-d2",
            &[],
            &iroh_mesh_spike::grants::GrantsBlock::None,
            0,
            &new,
            &[],
        );
        let path = dir.join("genesis.json");
        std::fs::write(&path, serde_json::to_vec(&request).unwrap()).unwrap();
        path
    }

    fn from_request(out: &std::path::Path, request: &std::path::Path) -> Args {
        Args {
            out: out.to_path_buf(),
            from_request: Some(request.to_path_buf()),
            devices: vec![],
            strangers: vec![],
            revoke: None,
            validity_secs: 3_600,
        }
    }

    /// A re-run into a directory that already holds an earlier root's
    /// snapshot refuses before writing anything — no second root's
    /// root-pub.sec1 lands beside the first root's files.
    #[test]
    fn provision_from_request_refuses_before_any_write() {
        let dir = tempfile_dir("d2");
        let request = genesis_request(&dir);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("snapshot-1.bin"), b"an earlier root's snapshot").unwrap();
        let err = provision(from_request(&out, &request))
            .unwrap_err()
            .to_string();
        assert!(err.contains("nothing was written"), "{err}");
        assert!(
            !out.join("root-pub.sec1").exists(),
            "no root-pub.sec1 was written"
        );
        assert!(!out.join("uuid-map.tsv").exists());
        // And a clean directory provisions all three.
        let fresh = dir.join("fresh");
        provision(from_request(&fresh, &request)).unwrap();
        for name in ["root-pub.sec1", "snapshot-1.bin", "uuid-map.tsv"] {
            assert!(fresh.join(name).exists(), "{name}");
        }
    }

    fn tempfile_dir(tag: &str) -> std::path::PathBuf {
        let mut nonce = [0u8; 16];
        OsRng.fill_bytes(&mut nonce);
        let dir = std::env::temp_dir().join(format!(
            "proxenos-mesh-root-{tag}-{}-{}",
            std::process::id(),
            nonce.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn provision_refuses_a_memberless_ca() {
        assert!(
            !provision_shape_ok(false, 0, false),
            "neither devices nor a request"
        );
        assert!(!provision_shape_ok(false, 0, true), "strangers only");
        assert!(provision_shape_ok(false, 2, true));
        assert!(provision_shape_ok(true, 0, false));
        assert!(
            !provision_shape_ok(true, 1, false),
            "a request beside --device"
        );
        assert!(
            !provision_shape_ok(true, 0, true),
            "a request beside --stranger"
        );
    }
    use rand_core::{OsRng, RngCore as _};

    #[test]
    fn ceremony_artifact_creation_never_overwrites() {
        let mut nonce = [0u8; 16];
        OsRng.fill_bytes(&mut nonce);
        let path = std::env::temp_dir().join(format!(
            "proxenos-mesh-root-create-new-{}-{}",
            std::process::id(),
            nonce.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ));

        assert!(write_new_file(&path, b"first ceremony").unwrap());
        assert!(!write_new_file(&path, b"second ceremony").unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"first ceremony");
        std::fs::remove_file(path).unwrap();
    }
}
