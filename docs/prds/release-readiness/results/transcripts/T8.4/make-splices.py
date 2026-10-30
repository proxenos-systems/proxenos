#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Make the T8.4 proof-batch patches against the CURRENT clean head.

Each splice edits one file in place, `git diff -- <file>` writes the patch to
.claude/splices/t84-<id>.patch, and `git apply -R` restores the file. Run from
the worktree root on a clean tree.
"""
import pathlib
import subprocess
import sys

MC = "crates/proxenos-mesh-cert/src"
SPLICES = [
    ("p1-verify-admits-either-tier", f"{MC}/voucher.rs",
     "    if payload.tier != tier {\n        return Err(VoucherError::UnknownTier);",
     "    if !mintable_tier(payload.tier) || tier == 0 {\n        return Err(VoucherError::UnknownTier);"),
    ("p2-mint-admits-any-tier", f"{MC}/voucher.rs",
     "    tier == VOUCHER_TIER_PREMIUM || tier == VOUCHER_TIER_BASIC\n}",
     "    let _ = tier;\n    true\n}"),
    ("p3-action-byte-constant", f"{MC}/relay_registration.rs",
     "    body.push(action.as_byte());",
     "    let _ = action;\n    body.push(1);"),
    ("p4-no-cap-before-decode", f"{MC}/connect_token.rs",
     "    if token.len() > CONNECT_TOKEN_MAX_LEN {\n        return Err(ConnectTokenError::TooLong);\n    }\n    let bytes",
     "    let bytes"),
    ("p5-no-empty-artifact-check-at-decode", f"{MC}/connect_token.rs",
     "    if !artifacts_present(&voucher, &cert) {\n        return Err(ConnectTokenError::Malformed);\n    }\n    Ok((voucher, cert))",
     "    Ok((voucher, cert))"),
    ("d1-basic-is-the-premium-type", f"{MC}/voucher.rs",
     None, None),  # handled below: struct + impl -> a type alias
    ("d2-basic-field-public", f"{MC}/voucher.rs",
     "pub struct VerifiedBasicVoucher {\n    payload: RelayVoucherPayload,\n}",
     "pub struct VerifiedBasicVoucher {\n    /// SPLICE\n    pub payload: RelayVoucherPayload,\n}"),
]


def run(*args):
    return subprocess.run(args, check=True, capture_output=True, text=True).stdout


def main():
    if run("git", "status", "--porcelain").strip():
        sys.exit("tree not clean")
    out = pathlib.Path(".claude/splices")
    out.mkdir(parents=True, exist_ok=True)
    for sid, path, old, new in SPLICES:
        p = pathlib.Path(path)
        s = p.read_text()
        if sid.startswith("d1"):
            start = s.index("#[derive(Debug)]\npub struct VerifiedBasicVoucher {")
            end = s.index("/// Verify a BASIC voucher:", start)
            new_s = s[:start] + "pub type VerifiedBasicVoucher = VerifiedVoucher;\n\n" + s[end:]
        else:
            if s.count(old) != 1:
                sys.exit(f"{sid}: anchor count {s.count(old)}")
            new_s = s.replace(old, new)
        p.write_text(new_s)
        patch = out / f"t84-{sid}.patch"
        patch.write_text(run("git", "diff", "--", path))
        run("git", "apply", "-R", str(patch))
        if run("git", "status", "--porcelain").strip():
            sys.exit(f"{sid}: restore left the tree dirty")
        print(f"made {patch}")


main()
