#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""release-readiness T8.1 discrimination splices (clause 3).

Each splice edits source, runs the pinning tests it targets, and restores
every edited file byte for byte, also on failure. A baseline run per group
proves the tests pass unspliced. The output is one JSON line per run. A
splice discriminates when at least one of its tests fails.

Run from the repository root, on a clean tree at the record's pinned head:

    python3 -I docs/prds/release-readiness/results/transcripts/T8.1/splices.py
"""
import json
import pathlib
import subprocess

ROOT = pathlib.Path.cwd()
AGORA = ROOT / "crates/proxenos-agora/src"
ENT = ROOT / "ee/crates/proxenos-entitlementd/src"

# (group, cargo args, nextest filter expression)
GROUPS = {
    "0188": (["-p", "proxenos-agora"],
             "test(the_journal_names_no_client) | test(/^logging::tests::/)"
             " | test(publish_pushes_notify_and_tears_down_the_revoked_member)"),
    "rule1": (["-p", "proxenos-agora"],
              "test(a_tier_mismatch_is_refused_as_an_unknown_issuer)"),
    "0189": (["--manifest-path", "ee/Cargo.toml", "-p", "proxenos-entitlementd"],
             "test(no_route_logs_a_per_root_identifier)"
             " | test(a_rail_transport_error_names_no_transaction)"),
    "RT2-03": (["--manifest-path", "ee/Cargo.toml", "-p", "proxenos-entitlementd"],
               "test(/a_plan_outside_the_table_mints_nothing|a_comp_row_still_mints_paid"
               "|mixed_rows_select_only_the_paid_row_in_either_order"
               "|another_plans_active_row_does_not_revive_a_lapsed_paid_row"
               "|the_expiry_is_clamped_to_the_period_end_plus_grace/)"),
}

SPLICES = [
    ("0188", "allow-list removed (every target at every level)", AGORA / "logging.rs",
     [("    target == \"agora\" || target.starts_with(\"proxenos_agora\") || *meta.level() <= Level::ERROR",
       "    let _ = target;\n    true")]),
    ("0188", "field allow-list removed (every field printed)", AGORA / "logging.rs",
     [("} else if JOURNAL_FIELDS.contains(&name) {", "} else {")]),
    ("0188", "default Full formatter (span fields printed)", AGORA / "logging.rs",
     [("        .event_format(SpanlessFormat)\n", "")]),
    ("rule1", "UnknownTier arm removed (refusal names the tier)", AGORA / "access.rs",
     [("""            Err(VoucherError::UnknownTier) => {
                return self.entitlement_deny(
                    id,
                    cid,
                    &format!("invalid voucher ({})", VoucherError::UnknownIssuer.reason()),
                );
            }
""", "")]),
    ("0189", "root back on the mint line", ENT / "routes.rs",
     [('tracing::info!("voucher minted");', 'tracing::info!(root = %hash_hex, "voucher minted");')]),
    ("0189", "root back on the bind line", ENT / "subscribe.rs",
     [('_ => tracing::info!(outcome = label, "subscription bound"),',
       '_ => tracing::info!(root = %hash_hex, outcome = label, "subscription bound"),')]),
    ("0189", "rail transport error keeps its URL", ENT / "appstore/client.rs",
     [("ClientError::Transport(e.without_url())", "ClientError::Transport(e)")]),
    ("RT2-03", "a non-relay plan mapped to PAID (every app_store plan)", ENT / "store.rs",
     [("(Rail::AppStore, Some(plan)) if PAID_RELAY_PLANS.contains(&plan) => {",
       "(Rail::AppStore, Some(_plan)) => {")]),
    ("RT2-03", "tier filter removed (pre-RT2-03 candidates)", ENT / "store.rs",
     [(".filter(|row| redemption_tier(row.rail, row.plan.as_deref()) == Some(tier))",
       ".filter(|_row| tier == tier)")]),
    ("RT2-03", "tier applied after selection (first redeemable row by id)", ENT / "store.rs",
     [
         ('.filter(|row| redemption_tier(row.rail, row.plan.as_deref()) == Some(tier))',
          '.filter(|_row| true)'),
         ("""            .min_by_key(|row| {
                (
                    std::cmp::Reverse(row.current_period_end.unwrap_or(i64::MAX)),
                    row.id,
                )
            })
            .cloned();
        match selected {
            Some(row) => Ok(RootStatus::Active(Box::new(row))),""",
          """            .min_by_key(|row| row.id)
            .cloned();
        match selected {
            Some(row) if redemption_tier(row.rail, row.plan.as_deref()) == Some(tier) => {
                Ok(RootStatus::Active(Box::new(row)))
            }
            Some(_) => Ok(RootStatus::Inactive {
                unredeemable: false,
            }),"""),
     ]),
    ("RT2-03", "clamp removed (flat 7-day validity)", ENT / "routes.rs",
     [("Some(end) => ceiling.min(end.saturating_add(VOUCHER_PERIOD_GRACE_SECS)),",
       "Some(_end) => ceiling,")]),
]


def run(group):
    args, expr = GROUPS[group]
    out = subprocess.run(
        ["cargo", "nextest", "run", *args, "--no-fail-fast", "-E", expr],
        capture_output=True, text=True,
    )
    lines = (out.stdout + out.stderr).splitlines()
    ran = sorted({l.split()[-1] for l in lines if l.strip().startswith(("PASS [", "FAIL ["))})
    failed = sorted({l.split()[-1] for l in lines if l.strip().startswith("FAIL [")})
    return out.returncode, ran, failed


def verdict(rc, ran, failed):
    """A splice that does not build runs no test: that is an instrument fault,
    never "the pins survived". Only a run that ran every pin can discriminate."""
    if not ran:
        return {"status": "build_failed", "discriminates": None}
    return {"status": "ran", "discriminates": bool(failed)}


def main():
    head = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    dirty = subprocess.run(["git", "status", "--porcelain", "--untracked-files=no"],
                           capture_output=True, text=True).stdout.strip()
    print(json.dumps({"head": head, "tracked_tree_clean": not dirty}))
    for group in GROUPS:
        rc, ran, failed = run(group)
        print(json.dumps({"group": group, "splice": "none (baseline)", "rc": rc,
                          "ran": len(ran), "failed": failed, **verdict(rc, ran, failed)}))
    for group, name, path, edits in SPLICES:
        original = path.read_bytes()
        text = original.decode()
        for old, new in edits:
            assert text.count(old) == 1, f"{name}: anchor found {text.count(old)} times"
            text = text.replace(old, new)
        path.write_text(text)
        try:
            rc, ran, failed = run(group)
        finally:
            path.write_bytes(original)
        print(json.dumps({"group": group, "splice": name, "rc": rc, "ran": len(ran),
                          "failed": failed, **verdict(rc, ran, failed)}))


if __name__ == "__main__":
    main()
