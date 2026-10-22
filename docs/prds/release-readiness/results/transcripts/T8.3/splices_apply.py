# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# release-readiness T8.3 discrimination splices (clause 3): the non-author
# verifier's edit table, applied and restored by splices_run.sh at 58d2979e.
import sys, json
W = "/Users/dustin/workspace/proxenos/.claude/worktrees/rr-t8-b2-splice2/"
C = "crates/proxenos-mesh-cert/src/lib.rs"
S = "crates/proxenos-mesh/src/supervisor.rs"
K = "crates/proxenos-kernel/src/grant_plane.rs"
CEIL_BLOCK = """    if !within_remaining_life_ceiling(payload.not_after_unix, now_unix) {
        return Err(CertError::RemainingLifeExceedsCeiling {
            not_after_unix: payload.not_after_unix,
            now_unix,
        });
    }
"""
EXPIRED = """    if payload.not_after_unix < now_unix {
        return Err(CertError::Expired);
    }
"""
WINDOW = "payload.not_after_unix.saturating_sub(payload.not_before_unix) > MEMBER_CERT_MAX_REMAINING_LIFE_SECS + MEMBER_CERT_CLOCK_SKEW_SECS"
SPL = {
 "S1": [(C, CEIL_BLOCK, "", 1)],
 "S2": [(C, "Some(ceiling) => not_after_unix <= ceiling,", "Some(ceiling) => not_after_unix < ceiling,", 1)],
 "S3": [(C, "        .and_then(|t| t.checked_add(MEMBER_CERT_CLOCK_SKEW_SECS))\n", "", 1)],
 "S4": [(C, "        None => true,\n    }\n}", "        None => false,\n    }\n}", 1)],
 "S5": [(C, "    if !within_remaining_life_ceiling(payload.not_after_unix, now_unix) {\n        return Err(CertError::RemainingLifeExceedsCeiling {",
         "    if " + WINDOW + " {\n        return Err(CertError::RemainingLifeExceedsCeiling {", 1)],
 "S6": [(C, CEIL_BLOCK, "", 1), (C, EXPIRED, EXPIRED + CEIL_BLOCK, 1)],
 "S7": [(C, "            now_unix <= not_after && within_remaining_life_ceiling(not_after, now_unix)\n",
         "            within_remaining_life_ceiling(not_after, now_unix)\n", 1)],
 "S8": [(C, "            now_unix <= not_after && within_remaining_life_ceiling(not_after, now_unix)\n",
         "            now_unix <= not_after && not_after < now_unix.saturating_add(MEMBER_CERT_MAX_REMAINING_LIFE_SECS + MEMBER_CERT_CLOCK_SKEW_SECS)\n", 1)],
 "S9": [(C, "                    ceiling_dropped_not_after.push(not_after);\n", "", 1)],
 "S10": [(C, "remaining-life ceiling (90 days plus 1 day of clock skew)", "remaining-life ceiling (91 days plus 1 day of clock skew)", 1)],
 "S11": [(S, "            if !set.ceiling_heal_due(now) {\n                return;\n            }\n", "", 1)],
 "S12": [(S, "        self.heal_ceiling_drops(now_unix());\n", "", 1)],
 "S13": [(S, "        if self.heal_refused_epoch == Some(epoch) {\n            return;\n        }\n", "", 1)],
 "S14": [(S, "                self.heal_refused_epoch = Some(epoch);\n", "", 2)],
 "S15": [(S, "            if epoch_moved {\n                coord.on_installed(epoch);\n            } else {\n                coord.prune_directory(epoch);\n            }\n",
          "            if epoch_moved {\n                coord.on_installed(epoch);\n            }\n", 1)],
 "S16": [(S, """fn rfc3339_unix(secs: u64) -> String {
    i64::try_from(secs)
        .ok()
        .and_then(|s| time::OffsetDateTime::from_unix_timestamp(s).ok())
        .map(rfc3339)
        .unwrap_or_default()
}""", """fn rfc3339_unix(secs: u64) -> String {
    secs.to_string()
}""", 1)],
 "S17": [(S, "            Ok(c) if c.epoch() == epoch => c,\n", "            Ok(c) => c,\n", 1)],
 "S18": [(K, "        let in_band = age_secs >= half\n            || cert_not_after.is_some_and(|not_after| not_after.saturating_sub(now_unix) <= half);\n",
          "        let in_band = false;\n", 1)],
 "S18L": [(K, "        let in_band = age_secs >= half\n", "        let in_band = false\n", 1)],
}
if sys.argv[1] == "--dump":
    out = {k: [{"file": p, "before": o, "after": n, "count": c} for p, o, n, c in v] for k, v in SPL.items()}
    print(json.dumps(out))
    sys.exit(0)
for path, old, new, n in SPL[sys.argv[1]]:
    t = open(W + path).read()
    c = t.count(old)
    assert c == n, (sys.argv[1], path, c, n)
    t = t.replace(old, new)
    open(W + path, "w").write(t)
print("applied", sys.argv[1])
