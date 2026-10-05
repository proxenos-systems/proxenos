// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! `mesh-root allowance` (gortyn/phase-6 decision 11, P6-13): the composer's
//! sugar for writing an allowance, and for reissuing an installed record.
//!
//! An allowance is an `ssh-signing` record marked `human_in_loop`: every use
//! waits for a user-verified human approval at the seat (today Touch ID), and
//! its budget is either a count (`--uses N`) or none (`--unlimited`). Both
//! budget flags are explicit on `new`; there is no silent default.
//!
//! Both subcommands EDIT the operator's grants manifest and nothing else. The
//! edited manifest is re-read through [`parse_grants_manifest`], the parser
//! `compose-request` uses, so every manifest rule (id grammar, canonical uuids,
//! the class window ceiling, the binding codec) judges the result, and the
//! ceremony is then composed with `compose-request --grants <out>` exactly as
//! before. The composer stays untrusted: the phone's diff is the gate.
//!
//! A reissue copies an INSTALLED record (read from `--installed-grants`, the
//! same artifact `compose-request` takes) under a NEW id the operator names,
//! changing only the window and the budget. The phone pairs the omitted old id
//! and the added new one as ONE "REISSUED" card when their payloads differ in
//! nothing but id, window and budget, and it computes that from the signed
//! records alone; the checks here only make the honest path land there.

use std::path::PathBuf;

use anyhow::{anyhow, bail};
use proxenos_grants::{Binding, GrantClass, SshSigningBindingV1, decode_binding};
use proxenos_mesh_cert::{GrantRecordPayload, resolve_grant_profile};

use crate::grants::{GrantRecordRow, GrantsManifest, enforce_narrow_only, parse_grants_manifest};

/// The budget, stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    /// `--uses N`: a counted budget; every ask spends one use, answered or not.
    Uses(u32),
    /// `--unlimited`: no counted budget (the record has no `use_count`).
    Unlimited,
}

impl Budget {
    pub fn use_count(self) -> Option<u32> {
        match self {
            Self::Uses(n) => Some(n),
            Self::Unlimited => None,
        }
    }
}

/// `mesh-root allowance new`'s flags.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAllowance {
    pub grants: PathBuf,
    pub out: PathBuf,
    pub id: String,
    pub seat: String,
    pub subject_user: String,
    pub not_before_unix: u64,
    pub expires_at_unix: u64,
    pub binding: SshSigningBindingV1,
    pub budget: Budget,
}

/// `mesh-root allowance reissue`'s flags.
#[derive(Debug, Clone, PartialEq)]
pub struct Reissue {
    pub grants: PathBuf,
    pub out: PathBuf,
    pub installed_grants: PathBuf,
    pub old_id: String,
    pub new_id: String,
    /// `(not_before, expires_at)`; `None` keeps the installed window.
    pub window: Option<(u64, u64)>,
    /// `None` keeps the installed budget.
    pub budget: Option<Budget>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AllowanceCommand {
    New(NewAllowance),
    Reissue(Reissue),
}

/// Parse `allowance new …` / `allowance reissue <old-id> …` (the words after
/// `allowance`). An `Err` names what is wrong; the caller prints it beside the
/// usage text.
pub fn parse_allowance_args(
    args: impl IntoIterator<Item = String>,
) -> Result<AllowanceCommand, String> {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        Some("new") => parse_new(args).map(AllowanceCommand::New),
        Some("reissue") => parse_reissue(args).map(AllowanceCommand::Reissue),
        Some(other) => Err(format!(
            "unknown allowance action {other:?} (new | reissue)"
        )),
        None => Err("an action is required: new | reissue".into()),
    }
}

/// A flag that takes one value, set at most once.
fn set_once(slot: &mut Option<String>, flag: &str, value: String) -> Result<(), String> {
    if slot.replace(value).is_some() {
        return Err(format!("{flag} given twice"));
    }
    Ok(())
}

fn unix(flag: &str, value: &str) -> Result<u64, String> {
    value
        .parse()
        .map_err(|_| format!("{flag} {value:?}: expected unix seconds"))
}

/// `--uses N` XOR `--unlimited`: `None` when neither was given.
fn budget(uses: Option<String>, unlimited: bool) -> Result<Option<Budget>, String> {
    match (uses, unlimited) {
        (Some(_), true) => Err("--uses and --unlimited are exclusive".into()),
        (Some(n), false) => {
            let n: u32 = n
                .parse()
                .map_err(|_| format!("--uses {n:?}: expected a whole number of uses"))?;
            if n == 0 {
                return Err("--uses 0 authorizes nothing; use --unlimited for no cap".into());
            }
            Ok(Some(Budget::Uses(n)))
        }
        (None, true) => Ok(Some(Budget::Unlimited)),
        (None, false) => Ok(None),
    }
}

fn required(slot: Option<String>, flag: &str) -> Result<String, String> {
    slot.ok_or_else(|| format!("{flag} is required"))
}

fn parse_new(mut args: impl Iterator<Item = String>) -> Result<NewAllowance, String> {
    let (mut grants, mut out, mut id, mut seat, mut subject_user) = (None, None, None, None, None);
    let (mut not_before, mut expires_at, mut uses) = (None, None, None);
    let mut unlimited = false;
    let mut binding = SshSigningBindingV1::default();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--grants" => set_once(&mut grants, &flag, value()?)?,
            "--out" => set_once(&mut out, &flag, value()?)?,
            "--id" => set_once(&mut id, &flag, value()?)?,
            "--seat" => set_once(&mut seat, &flag, value()?)?,
            "--subject-user" => set_once(&mut subject_user, &flag, value()?)?,
            "--not-before" => set_once(&mut not_before, &flag, value()?)?,
            "--expires-at" => set_once(&mut expires_at, &flag, value()?)?,
            "--uses" => set_once(&mut uses, &flag, value()?)?,
            "--unlimited" => unlimited = true,
            // The binding's dimensions, named after its fields; the
            // production codec judges the combination when the edited
            // manifest is re-read.
            "--key" => binding.key_fingerprints.push(value()?),
            "--kind" => binding.kinds.push(value()?),
            "--user" => binding.users.push(value()?),
            "--any-user" => binding.any_user = true,
            "--dest-hostkey" => binding.dest_hostkey_fingerprints.push(value()?),
            "--any-destination" => binding.any_destination = true,
            "--allow-unbound-destination" => binding.allow_unbound_destination = true,
            "--namespace" => binding.sshsig_namespaces.push(value()?),
            "--requester" => binding.requester_device_uuids.push(value()?),
            "--allow-self-requester" => binding.allow_self_requester = true,
            other => return Err(format!("allowance new: unknown flag {other:?}")),
        }
    }
    let budget = budget(uses, unlimited)?.ok_or("a budget is required: --uses N or --unlimited")?;
    Ok(NewAllowance {
        grants: required(grants, "--grants")?.into(),
        out: required(out, "--out")?.into(),
        id: required(id, "--id")?,
        seat: required(seat, "--seat")?,
        subject_user: required(subject_user, "--subject-user")?,
        not_before_unix: unix("--not-before", &required(not_before, "--not-before")?)?,
        expires_at_unix: unix("--expires-at", &required(expires_at, "--expires-at")?)?,
        binding,
        budget,
    })
}

fn parse_reissue(mut args: impl Iterator<Item = String>) -> Result<Reissue, String> {
    let old_id = match args.next() {
        Some(old) if !old.starts_with("--") => old,
        _ => {
            return Err(
                "reissue needs the old grant id first: reissue <old-id> --id <new-id>".into(),
            );
        }
    };
    let (mut grants, mut out, mut installed, mut new_id) = (None, None, None, None);
    let (mut not_before, mut expires_at, mut uses) = (None, None, None);
    let mut unlimited = false;
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--grants" => set_once(&mut grants, &flag, value()?)?,
            "--out" => set_once(&mut out, &flag, value()?)?,
            "--installed-grants" => set_once(&mut installed, &flag, value()?)?,
            "--id" => set_once(&mut new_id, &flag, value()?)?,
            "--not-before" => set_once(&mut not_before, &flag, value()?)?,
            "--expires-at" => set_once(&mut expires_at, &flag, value()?)?,
            "--uses" => set_once(&mut uses, &flag, value()?)?,
            "--unlimited" => unlimited = true,
            other => return Err(format!("allowance reissue: unknown flag {other:?}")),
        }
    }
    let window = match (not_before, expires_at) {
        (Some(nb), Some(exp)) => Some((unix("--not-before", &nb)?, unix("--expires-at", &exp)?)),
        (None, None) => None,
        _ => return Err("--not-before and --expires-at move the window together".into()),
    };
    Ok(Reissue {
        grants: required(grants, "--grants")?.into(),
        out: required(out, "--out")?.into(),
        // The old record is resolved, and the new id checked, against the
        // installed set: without it a reissue cannot know what it copies.
        installed_grants: required(installed, "--installed-grants")?.into(),
        old_id,
        new_id: required(new_id, "--id")?,
        window,
        budget: budget(uses, unlimited)?,
    })
}

/// The manifest as `parse_grants_manifest` reads it (records in the given
/// order, each through [`GrantRecordRow::to_v5_json`], whose keys are the
/// manifest's own).
pub fn manifest_json(manifest: &GrantsManifest) -> serde_json::Value {
    let mut top = serde_json::json!({
        "records": manifest.records.iter().map(GrantRecordRow::to_v5_json).collect::<Vec<_>>(),
    });
    if let Some(secs) = manifest.refresh_interval_secs {
        top["refresh_interval_secs"] = secs.into();
    }
    top
}

/// Judge an edited manifest exactly as `compose-request --grants` will.
fn reparse(manifest: &GrantsManifest) -> anyhow::Result<GrantsManifest> {
    parse_grants_manifest(&serde_json::to_vec(&manifest_json(manifest))?)
}

/// `allowance new`: the manifest plus one allowance.
pub fn new_allowance(
    manifest: &GrantsManifest,
    a: &NewAllowance,
) -> anyhow::Result<GrantsManifest> {
    let mut records = manifest.records.clone();
    records.push(GrantRecordRow {
        grant_id: a.id.clone(),
        subject_user: a.subject_user.clone(),
        seat_device_uuid: a.seat.clone(),
        class: GrantClass::SshSigning,
        binding: Binding::SshSigningV1(a.binding.clone()),
        not_before_unix: a.not_before_unix,
        expires_at_unix: a.expires_at_unix,
        use_count: a.budget.use_count(),
        human_in_loop: true,
    });
    reparse(&GrantsManifest {
        refresh_interval_secs: manifest.refresh_interval_secs,
        records,
    })
}

/// What a reissue did, for the operator's printout.
#[derive(Debug, Clone)]
pub struct Reissued {
    pub manifest: GrantsManifest,
    pub old: GrantRecordRow,
    pub new: GrantRecordRow,
}

/// The fields a reissue may change, masked: what is left must be equal for
/// the phone to pair the two records.
fn masked(mut payload: GrantRecordPayload) -> GrantRecordPayload {
    payload.grant_id.clear();
    payload.not_before_unix = 0;
    payload.expires_at_unix = 0;
    payload.use_count = None;
    payload
}

/// `allowance reissue <old-id> --id <new-id>`: omit the installed `<old-id>`,
/// add the same record under `<new-id>` with only the window and the budget
/// replaced.
pub fn reissue(
    manifest: &GrantsManifest,
    installed: &[GrantRecordPayload],
    r: &Reissue,
) -> anyhow::Result<Reissued> {
    let old = installed
        .iter()
        .find(|p| p.grant_id == r.old_id)
        .ok_or_else(|| {
            anyhow!(
                "reissue {:?}: not in the installed set — a reissue copies an installed record",
                r.old_id
            )
        })?;
    if installed.iter().any(|p| p.grant_id == r.new_id) {
        bail!(
            "--id {:?} is already installed: a grant id is never reused (the use ledger counts \
             by id) — name a new one",
            r.new_id
        );
    }
    if manifest.records.iter().any(|row| row.grant_id == r.new_id) {
        bail!("--id {:?} is already in the manifest", r.new_id);
    }

    let class = GrantClass::from_discriminant(old.class)
        .map_err(|e| anyhow!("installed grant {:?}: class: {e}", old.grant_id))?;
    let profile = resolve_grant_profile(old.class, old.format_version)
        .map_err(|e| anyhow!("installed grant {:?}: {e}", old.grant_id))?;
    let binding = decode_binding(profile, &old.binding)
        .map_err(|e| anyhow!("installed grant {:?}: binding: {e}", old.grant_id))?;
    let old_row = GrantRecordRow {
        grant_id: old.grant_id.clone(),
        subject_user: old.subject_user.clone(),
        seat_device_uuid: old.seat_device_uuid.clone(),
        class,
        binding,
        not_before_unix: old.not_before_unix,
        expires_at_unix: old.expires_at_unix,
        use_count: old.use_count,
        human_in_loop: old.human_in_loop,
    };

    // A manifest that still carries the old id must carry it UNCHANGED: the
    // reissue copies the installed record, so an edit made here would be
    // dropped without a word.
    if let Some(carried) = manifest.records.iter().find(|row| row.grant_id == r.old_id)
        && carried.to_payload()? != *old
    {
        bail!(
            "reissue {:?}: the manifest edits this record, and a reissue copies the installed one \
             — drop the edit, or omit the old id and add a new record instead",
            r.old_id
        );
    }

    let (not_before_unix, expires_at_unix) = r
        .window
        .unwrap_or((old.not_before_unix, old.expires_at_unix));
    let new_row = GrantRecordRow {
        grant_id: r.new_id.clone(),
        not_before_unix,
        expires_at_unix,
        use_count: r.budget.map_or(old.use_count, Budget::use_count),
        ..old_row.clone()
    };
    // The phone's pairing rule, checked on what will be composed: if the
    // binding did not re-encode to the installed bytes, or the record would
    // mint under another format, the phone would show a revocation and an
    // unrelated addition — so refuse rather than compose that.
    if masked(new_row.to_payload()?) != masked(old.clone()) {
        bail!(
            "reissue {:?}: the new record would differ from the installed one in more than id, \
             window and budget (its format or binding bytes do not carry over)",
            r.old_id
        );
    }

    let mut records: Vec<GrantRecordRow> = manifest
        .records
        .iter()
        .filter(|row| row.grant_id != r.old_id)
        .cloned()
        .collect();
    records.push(new_row.clone());
    let edited = reparse(&GrantsManifest {
        refresh_interval_secs: manifest.refresh_interval_secs,
        records,
    })?;
    // Omitting one id and adding another relaxes nothing for the ids the
    // manifest carries forward: they stay narrow-only.
    enforce_narrow_only(&edited.records, installed)?;
    Ok(Reissued {
        manifest: edited,
        old: old_row,
        new: new_row,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEAT: &str = "00000000-0000-4000-8000-000000005ea7";
    const USER: &str = "123e4567-e89b-12d3-a456-426614174000";
    const KEY_FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const HOST_FP: &str = "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA";
    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 24 * 3600;

    fn argv(words: &str) -> Vec<String> {
        words.split_whitespace().map(str::to_owned).collect()
    }

    /// A complete `allowance new` line, minus its budget flag.
    fn new_line(budget: &str) -> String {
        format!(
            "new --grants g.json --out o.json --id sign-git --seat {SEAT} --subject-user {USER} \
             --not-before {NOW} --expires-at {} --key {KEY_FP} --kind userauth --user git \
             --dest-hostkey {HOST_FP} --allow-self-requester {budget}",
            NOW + 30 * DAY
        )
    }

    fn parse_new_line(budget: &str) -> Result<NewAllowance, String> {
        match parse_allowance_args(argv(&new_line(budget)))? {
            AllowanceCommand::New(a) => Ok(a),
            other => panic!("parsed as {other:?}"),
        }
    }

    fn standing_row(id: &str) -> GrantRecordRow {
        GrantRecordRow {
            grant_id: id.into(),
            subject_user: USER.into(),
            seat_device_uuid: SEAT.into(),
            class: GrantClass::SshSigning,
            binding: Binding::SshSigningV1(SshSigningBindingV1 {
                allow_self_requester: true,
                key_fingerprints: vec![KEY_FP.into()],
                kinds: vec!["userauth".into()],
                users: vec!["git".into()],
                dest_hostkey_fingerprints: vec![HOST_FP.into()],
                ..Default::default()
            }),
            not_before_unix: NOW,
            expires_at_unix: NOW + 30 * DAY,
            use_count: None,
            human_in_loop: false,
        }
    }

    fn allowance_row(id: &str, use_count: Option<u32>) -> GrantRecordRow {
        GrantRecordRow {
            use_count,
            human_in_loop: true,
            ..standing_row(id)
        }
    }

    fn manifest(rows: &[GrantRecordRow]) -> GrantsManifest {
        GrantsManifest {
            refresh_interval_secs: None,
            records: rows.to_vec(),
        }
    }

    fn installed(rows: &[GrantRecordRow]) -> Vec<GrantRecordPayload> {
        rows.iter()
            .map(|row| row.to_payload().expect("payload"))
            .collect()
    }

    fn reissue_args(old: &str, new: &str) -> Reissue {
        Reissue {
            grants: "g.json".into(),
            out: "o.json".into(),
            installed_grants: "grant-set.bin".into(),
            old_id: old.into(),
            new_id: new.into(),
            window: None,
            budget: None,
        }
    }

    // --- parsing --------------------------------------------------------

    #[test]
    fn new_takes_exactly_one_explicit_budget() {
        assert_eq!(
            parse_new_line("--unlimited").unwrap().budget,
            Budget::Unlimited
        );
        assert_eq!(parse_new_line("--uses 4").unwrap().budget, Budget::Uses(4));
        let neither = parse_new_line("").expect_err("no silent default");
        assert!(neither.contains("--uses N or --unlimited"), "{neither}");
        let both = parse_new_line("--uses 4 --unlimited").expect_err("exclusive");
        assert!(both.contains("exclusive"), "{both}");
        let zero = parse_new_line("--uses 0").expect_err("zero authorizes nothing");
        assert!(zero.contains("--unlimited"), "{zero}");
    }

    #[test]
    fn new_maps_each_binding_flag_to_its_field() {
        let a = parse_allowance_args(argv(&format!(
            "new --grants g --out o --id a --seat {SEAT} --subject-user {USER} --not-before 1 \
             --expires-at 2 --key {KEY_FP} --kind userauth --kind sshsig --user git --any-user \
             --dest-hostkey {HOST_FP} --any-destination --allow-unbound-destination \
             --namespace git --requester {SEAT} --allow-self-requester --unlimited"
        )))
        .unwrap();
        let AllowanceCommand::New(a) = a else {
            panic!("{a:?}")
        };
        assert_eq!(
            a.binding,
            SshSigningBindingV1 {
                allow_self_requester: true,
                requester_device_uuids: vec![SEAT.into()],
                key_fingerprints: vec![KEY_FP.into()],
                kinds: vec!["userauth".into(), "sshsig".into()],
                any_user: true,
                users: vec!["git".into()],
                any_destination: true,
                dest_hostkey_fingerprints: vec![HOST_FP.into()],
                allow_unbound_destination: true,
                sshsig_namespaces: vec!["git".into()],
            }
        );
        assert_eq!((a.not_before_unix, a.expires_at_unix), (1, 2));
    }

    #[test]
    fn new_refuses_a_missing_or_doubled_record_flag_and_an_unknown_one() {
        for flag in [
            "--grants",
            "--out",
            "--id",
            "--seat",
            "--subject-user",
            "--not-before",
        ] {
            let line = new_line("--unlimited");
            let words = argv(&line);
            let at = words.iter().position(|w| w == flag).expect(flag);
            let mut cut = words.clone();
            cut.drain(at..at + 2);
            let err = parse_allowance_args(cut).expect_err(flag);
            assert!(err.contains(flag), "{flag}: {err}");
        }
        let doubled =
            parse_allowance_args(argv(&format!("{} --id again", new_line("--unlimited"))))
                .expect_err("twice");
        assert!(doubled.contains("--id given twice"), "{doubled}");
        let unknown = parse_allowance_args(argv(&format!(
            "{} --class ssh-signing",
            new_line("--unlimited")
        )))
        .expect_err("an allowance is ssh-signing; there is no --class");
        assert!(unknown.contains("--class"), "{unknown}");
    }

    #[test]
    fn reissue_requires_the_installed_set_the_new_id_and_a_whole_window() {
        let base = "reissue sign-git --id sign-git-2 --grants g --out o";
        let missing = parse_allowance_args(argv(base)).expect_err("no installed set");
        assert!(
            missing.contains("--installed-grants is required"),
            "{missing}"
        );

        let ok = parse_allowance_args(argv(&format!("{base} --installed-grants s.bin"))).unwrap();
        assert_eq!(
            ok,
            AllowanceCommand::Reissue(Reissue {
                grants: "g".into(),
                out: "o".into(),
                installed_grants: "s.bin".into(),
                old_id: "sign-git".into(),
                new_id: "sign-git-2".into(),
                window: None,
                budget: None,
            })
        );
        let no_id = parse_allowance_args(argv(
            "reissue sign-git --grants g --out o --installed-grants s.bin",
        ))
        .expect_err("the operator names the new id; the composer never invents one");
        assert!(no_id.contains("--id is required"), "{no_id}");
        let no_old = parse_allowance_args(argv("reissue --id x")).expect_err("old id first");
        assert!(no_old.contains("<old-id>"), "{no_old}");
        let half = parse_allowance_args(argv(&format!(
            "{base} --installed-grants s.bin --expires-at 9"
        )))
        .expect_err("half a window");
        assert!(half.contains("together"), "{half}");
    }

    // --- allowance new --------------------------------------------------

    #[test]
    fn new_appends_one_human_in_loop_signing_record_through_the_manifest_parser() {
        let before = manifest(&[standing_row("sign-standing")]);
        for (flag, budget) in [("--unlimited", None), ("--uses 4", Some(4))] {
            let out = new_allowance(&before, &parse_new_line(flag).unwrap()).unwrap();
            assert_eq!(out.records.len(), 2, "the existing record is carried");
            assert_eq!(out.records[0].grant_id, "sign-standing");
            let row = &out.records[1];
            assert_eq!(row.grant_id, "sign-git");
            assert_eq!(row.class, GrantClass::SshSigning);
            assert!(row.human_in_loop);
            assert_eq!(row.use_count, budget, "{flag}");
            // What compose-request will read back is exactly this manifest.
            let reread =
                parse_grants_manifest(&serde_json::to_vec(&manifest_json(&out)).unwrap()).unwrap();
            assert_eq!(
                reread.records[1].to_payload().unwrap(),
                row.to_payload().unwrap()
            );
        }
    }

    #[test]
    fn new_refuses_what_the_manifest_rules_refuse() {
        let a = parse_new_line("--unlimited").unwrap();
        let taken = new_allowance(&manifest(&[standing_row("sign-git")]), &a)
            .expect_err("a duplicate id")
            .to_string();
        assert!(taken.contains("duplicate grant_id"), "{taken}");

        let mut long = a.clone();
        long.expires_at_unix = NOW + 91 * DAY;
        let ceiling = new_allowance(&manifest(&[]), &long)
            .expect_err("over the ceiling")
            .to_string();
        assert!(ceiling.contains("class ceiling"), "{ceiling}");

        let mut keyless = a.clone();
        keyless.binding.key_fingerprints.clear();
        new_allowance(&manifest(&[]), &keyless).expect_err("the codec refuses a keyless binding");

        let mut bad_id = a;
        bad_id.id = "Sign_Git".into();
        let grammar = new_allowance(&manifest(&[]), &bad_id)
            .expect_err("id grammar")
            .to_string();
        assert!(grammar.contains("grant_id"), "{grammar}");
    }

    // --- allowance reissue ----------------------------------------------

    #[test]
    fn reissue_omits_the_old_id_and_adds_the_same_record_with_a_new_window_and_budget() {
        let old = allowance_row("sign-git", Some(4));
        let other = standing_row("sign-standing");
        let mut r = reissue_args("sign-git", "sign-git-2");
        r.window = Some((NOW + 20 * DAY, NOW + 50 * DAY));
        r.budget = Some(Budget::Uses(8));
        let done = reissue(
            &manifest(&[old.clone(), other.clone()]),
            &installed(&[old.clone(), other]),
            &r,
        )
        .unwrap();
        let ids: Vec<&str> = done
            .manifest
            .records
            .iter()
            .map(|r| r.grant_id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["sign-standing", "sign-git-2"],
            "old omitted, new added"
        );
        let new = &done.manifest.records[1];
        assert_eq!(
            (new.not_before_unix, new.expires_at_unix),
            (NOW + 20 * DAY, NOW + 50 * DAY)
        );
        assert_eq!(new.use_count, Some(8));
        assert!(new.human_in_loop);
        assert_eq!(
            masked(new.to_payload().unwrap()),
            masked(old.to_payload().unwrap())
        );
    }

    #[test]
    fn reissue_keeps_an_unstated_window_and_budget_and_reissues_a_standing_record_too() {
        let old = standing_row("sign-standing");
        let done = reissue(
            &manifest(std::slice::from_ref(&old)),
            &installed(std::slice::from_ref(&old)),
            &reissue_args("sign-standing", "sign-standing-2"),
        )
        .unwrap();
        let new = &done.manifest.records[0];
        assert_eq!(new.grant_id, "sign-standing-2");
        assert_eq!(
            (new.not_before_unix, new.expires_at_unix, new.use_count),
            (NOW, NOW + 30 * DAY, None)
        );
        assert!(!new.human_in_loop);

        let unlimited = reissue(
            &manifest(&[]),
            &installed(&[allowance_row("a", Some(4))]),
            &Reissue {
                budget: Some(Budget::Unlimited),
                ..reissue_args("a", "a-2")
            },
        )
        .unwrap();
        assert_eq!(unlimited.manifest.records[0].use_count, None);
    }

    #[test]
    fn reissue_refuses_an_absent_old_id_and_an_installed_or_listed_new_id() {
        let old = allowance_row("sign-git", None);
        let set = installed(&[old.clone(), standing_row("taken")]);
        let absent = reissue(
            &manifest(std::slice::from_ref(&old)),
            &set,
            &reissue_args("nope", "new"),
        )
        .expect_err("absent")
        .to_string();
        assert!(absent.contains("not in the installed set"), "{absent}");

        let reused = reissue(
            &manifest(std::slice::from_ref(&old)),
            &set,
            &reissue_args("sign-git", "taken"),
        )
        .expect_err("installed id")
        .to_string();
        assert!(reused.contains("already installed"), "{reused}");
        let same = reissue(
            &manifest(std::slice::from_ref(&old)),
            &set,
            &reissue_args("sign-git", "sign-git"),
        )
        .expect_err("the old id itself is installed")
        .to_string();
        assert!(same.contains("already installed"), "{same}");

        let listed = reissue(
            &manifest(&[old, standing_row("queued")]),
            &set,
            &reissue_args("sign-git", "queued"),
        )
        .expect_err("listed")
        .to_string();
        assert!(listed.contains("already in the manifest"), "{listed}");
    }

    #[test]
    fn reissue_refuses_a_manifest_that_edits_the_old_record() {
        let old = allowance_row("sign-git", Some(4));
        let mut edited = old.clone();
        edited.human_in_loop = false; // a widening, mixed into a reissue
        let err = reissue(
            &manifest(&[edited]),
            &installed(&[old]),
            &reissue_args("sign-git", "sign-git-2"),
        )
        .expect_err("an edit would be dropped silently")
        .to_string();
        assert!(err.contains("the manifest edits this record"), "{err}");
    }

    #[test]
    fn a_reissue_does_not_relax_narrow_only_for_carried_ids() {
        let old = allowance_row("sign-git", Some(4));
        let carried = standing_row("sign-standing");
        let mut widened = carried.clone();
        widened.expires_at_unix += DAY; // a renewal in place is a widening
        let err = reissue(
            &manifest(&[old.clone(), widened]),
            &installed(&[old, carried]),
            &reissue_args("sign-git", "sign-git-2"),
        )
        .expect_err("the carried id is still checked")
        .to_string();
        assert!(err.contains("pure narrowing"), "{err}");
    }

    #[test]
    fn reissue_reads_a_signed_installed_set() {
        use prost::Message as _;
        let rows = [
            allowance_row("sign-git", Some(4)),
            standing_row("sign-standing"),
        ];
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let records = rows
            .iter()
            .map(|row| {
                root.mint_grant_record(
                    proxenos_mesh_cert::GRANT_SSH_SIGNING_PROFILE_V1,
                    row.to_payload().unwrap(),
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        let set = root
            .sign_grant_set(
                proxenos_mesh_cert::GRANT_SET_PROFILE_V1,
                3,
                NOW,
                None,
                None,
                records,
            )
            .unwrap();
        let (_, payloads) = crate::grants::installed_grant_records(&set.encode_to_vec()).unwrap();
        let done = reissue(
            &manifest(&rows),
            &payloads,
            &reissue_args("sign-git", "sign-git-2"),
        )
        .unwrap();
        assert_eq!(done.old.grant_id, "sign-git");
        assert_eq!(done.new.grant_id, "sign-git-2");
        assert_eq!(
            masked(done.new.to_payload().unwrap()),
            masked(payloads[0].clone())
        );
    }
}
