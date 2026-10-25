# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# release-readiness T8 D2(b) discrimination splices, run 2: the non-author
# verifier's edit table re-derived against 5f8ebe69's text.
import sys, json
W = "/Users/dustin/workspace/proxenos/.claude/worktrees/rr-t8-d2b-splice/"
S = "crates/proxenos-mesh/src/supervisor.rs"
T = "crates/proxenos-agora/src/store.rs"
L = "crates/proxenos-agora/src/slots.rs"
G = "crates/proxenos-agora/src/lib.rs"

S_DUE = """                if !set.ceiling_heal_due(now) {
                    return InstallDisposition::AlreadyCurrent { epoch: set.epoch() };
                }
"""
S_LATCHCHK = """            if *gate
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                == Some(epoch)
            {
                return InstallDisposition::AlreadyCurrent { epoch };
            }
"""
S_PAIR = "                Some(bytes) if installed.epoch == epoch => (Cow::Owned(bytes.clone()), None, epoch),\n"
S_REFLATCH = """                tracing::warn!(target: "mesh", epoch = heal_epoch, %reason, "snapshot_reevaluate_refused");
                *gate
                    .reevaluate_refused
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
"""
S_REFROW = """                if let Some(tx) = gate.events {
                    // An unbounded send fails only when the daemon-side
                    // receiver is gone (shutdown).
                    let _ = tx.send(MeshEvent::SnapshotRejected {
                        reason: reason.clone(),
                        source: REEVALUATE_SOURCE,
                        suppressed: 0,
                    });
                }
"""
S_GUARD = "        if !still_installed || cur.epoch() != heal_epoch {\n"
S_SKEW = """        if candidate.epoch() != cur.epoch() {
            let (current, cand) = (cur.epoch(), candidate.epoch());
            drop(cur);
            let reason = format!("epoch skew: installed={current} candidate={cand}");
            tracing::warn!(target: "mesh", epoch = heal_epoch, %reason, "snapshot_reevaluate_refused");
            *gate
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
            return InstallDisposition::Invalid { reason };
        }
"""
S_SKEW_VIA_REFUSE = """        if candidate.epoch() != cur.epoch() {
            let (current, cand) = (cur.epoch(), candidate.epoch());
            drop(cur);
            return refuse(format!("epoch skew: installed={current} candidate={cand}"));
        }
"""
S_SKEWLATCH = """            tracing::warn!(target: "mesh", epoch = heal_epoch, %reason, "snapshot_reevaluate_refused");
            *gate
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
            return InstallDisposition::Invalid { reason };
"""
S_COMMIT = "        let epoch = commit_candidate(&gate, cur, candidate, &bytes, REEVALUATE_SOURCE);\n"
S_MONO = """        if cur.member_ids().any(|id| !candidate.contains(id)) {
            return InstallDisposition::AlreadyCurrent { epoch: cur.epoch() };
        }
"""
S_PRUNE = """            if epoch_moved {
                coord.on_installed(epoch);
            } else {
                coord.prune_directory(epoch);
            }
"""
S_RUNTICK = "                    core.on_tick(bytes, now_unix());\n"

T_DUE = """                    if !set.ceiling_heal_due(now) {
                        return InstallOutcome::AlreadyCurrent { epoch: set.epoch() };
                    }
"""
T_ARM = "                    Some(bytes) if installed.epoch == epoch && latched != Some(epoch) => {\n"
T_REFLATCH = """            *self
                .reevaluate_refused
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(heal_epoch);
"""
T_GUARD = "            if !still_installed || cur.epoch() != heal_epoch {\n"
T_SKEW = """            if candidate.epoch() != cur.epoch() {
                let (current, cand) = (cur.epoch(), candidate.epoch());
                drop(cur);
                return refuse_reevaluate(format!(
                    "epoch skew: installed={current} candidate={cand}"
                ));
            }
"""
T_COMMIT = "            return self.commit(cur, candidate, &bytes, REEVALUATE_SOURCE);\n"
T_MONO = """            if cur.member_ids().any(|id| !candidate.contains(id)) {
                return InstallOutcome::AlreadyCurrent { epoch: cur.epoch() };
            }
"""
T_PUSH = "        self.coord.on_installed(epoch);\n"
T_PUSH_SKIP_HEAL = """        if source != REEVALUATE_SOURCE {
            self.coord.on_installed(epoch);
        }
"""
T_LOG = '        tracing::info!(target: "agora", source = %source, epoch, members, "snapshot_installed");\n'
L_DETACH = """        if self.detached() {
            return InstallOutcome::Invalid {
                reason: "slot no longer registered (pruned); reconnect".to_string(),
            };
        }
"""
G_SINGLE = "                    state.reevaluate(crate::boot::now_unix());\n"
G_HREEV = "                    registry.reevaluate(now);\n"
G_HCLOCK = "                    let now = crate::boot::now_unix();\n"
G_HOSTED = """                    registry.reevaluate(now);
                    let swept = registry.sweep(relay_service.clients(), now);
"""

SPL = {
 # ---- seat: crates/proxenos-mesh/src/supervisor.rs ----
 "S1": [(S, S_DUE, "", 1)],  # no ceiling_heal_due gate
 "S2": [(S, S_LATCHCHK, "", 1)],  # latch check before the clone removed
 "S3": [(S, S_REFLATCH, "                tracing::warn!(target: \"mesh\", epoch = heal_epoch, %reason, \"snapshot_reevaluate_refused\");\n", 1)],  # refuse() never latches
 "S4": [(S, S_REFROW, "", 1)],  # refuse() writes no rejected row
 "S5": [(S, S_GUARD, "        if cur.epoch() != heal_epoch {\n", 1)],  # GUARD: under-guard byte compare dropped
 "S6": [(S, S_GUARD, "        if !still_installed {\n", 1)],  # GUARD: under-guard cur.epoch()!=heal_epoch dropped
 "S6b": [(S, S_GUARD, "        if false && !still_installed && cur.epoch() != heal_epoch {\n", 1)],  # GUARD: both under-guard checks dropped
 "S16": [(S, S_PAIR, "                Some(bytes) => (Cow::Owned(bytes.clone()), None, epoch),\n", 1)],  # GUARD: pair read's installed.epoch==epoch dropped
 "S7": [(S, S_SKEW, "", 1)],  # skew guard dropped
 "S8": [(S, S_SKEW, S_SKEW_VIA_REFUSE, 1)],  # skew writes a rejected row (via refuse)
 "S9": [(S, S_SKEWLATCH, "            tracing::warn!(target: \"mesh\", epoch = heal_epoch, %reason, \"snapshot_reevaluate_refused\");\n            return InstallDisposition::Invalid { reason };\n", 1)],  # skew does not latch
 "S10": [(S, S_COMMIT, S_MONO + S_COMMIT, 1)],  # monotone heal: never removes a member
 "S11": [(S, S_COMMIT, S_COMMIT.replace("REEVALUATE_SOURCE", '"file"'), 1)],  # wrong audit source
 "S12": [(S, "        self.reevaluate(now);\n", "", 1)],  # on_tick never re-evaluates
 "S13": [(S, "        self.reevaluate(now);\n", "        self.reevaluate(now_unix());\n", 1)],  # on_tick ignores its clock
 "S14": [(S, S_PRUNE, "            if epoch_moved {\n                coord.on_installed(epoch);\n            }\n", 1)],  # heal skips prune_directory
 "S15": [(S, "        if candidate.epoch() <= cur.epoch() {\n", "        if candidate.epoch() < cur.epoch() {\n", 1)],  # Offer loosened to >=
 "S17": [(S, S_RUNTICK, "", 1)],  # run loop tick call removed
 "S18": [(S, S_RUNTICK, "                    // core.on_tick(bytes, now_unix());\n", 1)],  # run loop tick call commented out
 "S19": [(S, S_RUNTICK, "                    core.on_tick(bytes, 0);\n", 1)],  # run loop tick at a constant clock
 # ---- relay: crates/proxenos-agora/src/store.rs ----
 "R1": [(T, T_DUE, "", 1)],  # no due check
 "R2": [(T, T_ARM, "                    Some(bytes) if installed.epoch == epoch => {\n", 1)],  # latch ignored
 "R3": [(T, T_REFLATCH, "", 1)],  # refuse_reevaluate never latches
 "R4": [(T, T_ARM, "                    Some(bytes) if latched != Some(epoch) => {\n", 1)],  # GUARD: pair read's installed.epoch==epoch dropped
 "R5": [(T, T_GUARD, "            if cur.epoch() != heal_epoch {\n", 1)],  # GUARD: under-mutex byte compare dropped
 "R6": [(T, T_GUARD, "            if !still_installed {\n", 1)],  # GUARD: under-mutex heal_epoch compare dropped
 "R7": [(T, T_GUARD, "            if false && !still_installed && cur.epoch() != heal_epoch {\n", 1)],  # GUARD: both dropped
 "R8": [(T, T_SKEW, "", 1)],  # skew guard dropped
 "R9": [(T, T_COMMIT, T_MONO + T_COMMIT, 1)],  # monotone heal
 "R10": [(T, T_PUSH, "", 1)],  # commit never pushes
 "R11": [(T, T_PUSH, T_PUSH_SKIP_HEAL, 1)],  # the heal does not push its unchanged epoch
 "R12": [(T, "candidate.epoch() < floor || candidate.epoch() <= installed", "candidate.epoch() < floor || candidate.epoch() < installed", 1)],  # Offer loosened to >=
 "R13": [(T, "        self.gate(Intake::Reevaluate, 0, None, now)\n", "        let _ = now;\n        InstallOutcome::AlreadyCurrent { epoch: self.epoch() }\n", 1)],  # AgoraState::reevaluate disabled
 "R14": [(T, T_LOG, '        tracing::info!(target: "agora", source, epoch, members, "snapshot_installed");\n', 1)],  # install line: bare &str field (Debug-quoted)
 # ---- relay: slots.rs ----
 "L1": [(L, L_DETACH, "", 1)],  # install_by: detached refusal dropped
 "L2": [(L, "        self.install_by(Intake::Reevaluate, None, now)\n", "        self.state.reevaluate(now)\n", 1)],  # slot heal bypasses install_by
 "L3": [(L, ".filter(|slot| matches!(slot.reevaluate(now), InstallOutcome::Installed { .. }))",
         ".filter(|_slot| false)", 1)],  # registry reevaluate visits no slot
 # ---- relay: lib.rs tick arms ----
 "G1": [(G, G_SINGLE, "", 1)],  # single-mesh tick: reevaluate removed
 "G2": [(G, G_HREEV, "", 1)],  # hosted tick: reevaluate removed
 "G3": [(G, G_HOSTED, "                    let swept = registry.sweep(relay_service.clients(), now);\n                    registry.reevaluate(now);\n", 1)],  # hosted: after the sweep
 "G4": [(G, G_SINGLE, "                    // state.reevaluate(crate::boot::now_unix());\n", 1)],  # single-mesh call commented out
 "G5": [(G, G_HREEV, "                    // registry.reevaluate(now);\n", 1)],  # hosted call commented out
 "G6": [(G, G_HREEV, "                    registry.reevaluate(0);\n", 1)],  # hosted reevaluate at a constant clock
 "G7": [(G, G_HCLOCK, "                    let now = 0;\n", 1)],  # hosted tick's clock constant
 "G8": [(G, G_SINGLE, "                    state.reevaluate(0);\n", 1)],  # single-mesh reevaluate at a constant clock
}
if sys.argv[1] == "--dump":
    out = {k: [{"file": p, "before": o, "after": n, "count": c} for p, o, n, c in v] for k, v in SPL.items()}
    print(json.dumps(out))
    sys.exit(0)
if sys.argv[1] == "--check":
    ok = True
    for k, v in SPL.items():
        for path, old, new, n in v:
            c = open(W + path).read().count(old)
            if c != n:
                ok = False; print("MISMATCH", k, path, c, n)
    print("all match" if ok else "mismatch")
    sys.exit(0 if ok else 1)
for path, old, new, n in SPL[sys.argv[1]]:
    t = open(W + path).read()
    c = t.count(old)
    assert c == n, (sys.argv[1], path, c, n)
    t = t.replace(old, new)
    open(W + path, "w").write(t)
print("applied", sys.argv[1])
