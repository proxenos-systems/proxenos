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
//! membership checked compose-side as a convenience; keys verbatim from
//! the installed cert), `--new <petname>` enrolls a fresh seat (the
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

use iroh_mesh_spike::allowance::{
    AllowanceCommand, manifest_json, new_allowance, parse_allowance_args, reissue,
};
use iroh_mesh_spike::ceremony::{
    ceremony_request_v5, installed_members, petname_error, resolve_existing, transition_new_entries,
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
       mesh-root compose-request --installed <snapshot.bin> --out <file>\n\
         (--relay 'name=url[|region]'... | --lan-only)\n\
         (--transition | [--existing <uuid>]... [--new <petname>]... [--artifacts <dir>])\n\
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
         \n\
         compose-request writes a VERSION-5 ceremony request (fresh ceremony_id;\n\
         installed_epoch read from --installed, the anti-rollback floor) against\n\
         the INSTALLED snapshot, structurally decoded — the phone is the gate.\n\
         --existing carries an installed member forward (uuid must be canonical\n\
         and installed; keys verbatim from its cert). --new enrolls a fresh seat\n\
         under a proposed petname (the phone allocates the UUID), and each --new\n\
         states where its keys come from: --adopt <petname> uses the keys already\n\
         in --artifacts (all must be there), --mint <petname> generates them\n\
         there for a throwaway seat (none may exist; written 0600 on Unix, the\n\
         directory's inherited ACL on Windows). Nothing is minted unless every\n\
         other check passed. --transition is the one-time flag-day mode:\n\
         every installed member re-enrolls as new, keys verbatim, its retiring\n\
         name as the proposed petname (grants compose only with --grants-none\n\
         there — a transition's seats are all new). The ceiling must be\n\
         explicit: repeat --relay per entry, or pass --lan-only for the\n\
         deliberate empty set — neither refuses. The grant plane must be\n\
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

/// One `--relay` value: `name=url[|region]`.
fn parse_relay(value: &str) -> (String, String, Option<String>) {
    let Some((name, rest)) = value.split_once('=') else {
        usage()
    };
    let (url, region) = match rest.split_once('|') {
        Some((url, region)) => (url, Some(region.to_string())),
        None => (rest, None),
    };
    if name.is_empty() || url.is_empty() {
        usage();
    }
    (name.to_string(), url.to_string(), region)
}

fn parse_compose_args(mut args: std::env::Args) -> ComposeArgs {
    let mut installed = None;
    let mut artifacts = None;
    let mut existing = Vec::new();
    let mut new = Vec::new();
    let mut transition = false;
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
            "--out" => out = Some(value().into()),
            "--relay" => relays.push(parse_relay(&value())),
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
    // Membership must be STATED one way: the transition mode (which derives
    // it whole from the installed snapshot), or explicit rows — never both,
    // never neither.
    if transition && (!existing.is_empty() || !new.is_empty()) {
        usage();
    }
    if !transition && existing.is_empty() && new.is_empty() {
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
    // A transition ceremony's seats are all `new`, and a grant on a new
    // member is inexpressible — so grants compose only with --grants-none.
    if transition && grants.is_some() {
        usage();
    }
    ComposeArgs {
        installed,
        artifacts,
        existing,
        new,
        transition,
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

fn compose_request(args: ComposeArgs) -> anyhow::Result<()> {
    let snapshot_bytes = std::fs::read(&args.installed)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", args.installed.display()))?;
    let (installed_epoch, installed) = installed_members(&snapshot_bytes)?;
    println!(
        "{}: epoch {installed_epoch}, {} installed member(s) (structural decode — \
         the phone's baseline diff is the gate)",
        args.installed.display(),
        installed.len()
    );

    let mut pending_mints = Vec::new();
    let mut pending_backfills = Vec::new();
    let (existing, new) = if args.transition {
        let new = transition_new_entries(&installed)?;
        for (endpoint_hex, _, petname) in &new {
            println!(
                "transition: endpoint {}… re-enrolls as NEW (proposed petname \
                 {:?}, keys verbatim from the installed cert)",
                &endpoint_hex[..8],
                petname.as_deref().unwrap_or(""),
            );
        }
        (Vec::new(), new)
    } else {
        let existing = resolve_existing(&installed, &args.existing)?;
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
        installed_epoch,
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
                    .try_for_each(|public| write_public(&dir, public, &mut created))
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
        "wrote {} (version 5, installed_epoch {installed_epoch}, {} existing, \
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
    let mut devices = Vec::new();
    let mut strangers = Vec::new();
    let mut revoke = None;
    let mut validity_secs = DEFAULT_VALIDITY_SECS;
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--out" => out = Some(value().into()),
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
    if devices.is_empty() {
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

#[cfg(test)]
mod tests {
    use super::write_new_file;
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
