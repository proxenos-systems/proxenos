#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T8.4 proof batch: each patch applied, checked as made, run through panoptest,
# reversed (trap), file sha re-checked. One control per suite. Prints one
# summary line per run. Run from the worktree root on a clean tree at the head.
set -uo pipefail
ROOT="$PWD"
HEAD="$(git rev-parse --short=8 HEAD)"
a() { printf 'test(/(^|::)%s$/)' "$1"; }
P1="$(a voucher_tiers_never_cross_table) | $(a voucher_tiers_never_cross) | $(a basic_round_trip_and_each_verifier_admits_only_its_own_tier) | $(a verify_refusal_matrix) | $(a ordering_tier_gate_precedes_expiry)"
P2="$(a mint_and_signing_bytes_admit_exactly_the_two_tiers) | $(a mint_refuses_malformed_shapes_at_the_source)"
P3="$(a relay_registration_signatures_never_cross_actions_or_families) | $(a relay_registration_proofs_never_cross_actions) | $(a relay_registration_golden_vectors_pin_the_layout) | $(a layout_is_label_action_nonce_root)"
P4="$(a the_cap_runs_before_any_decode) | $(a an_over_cap_token_is_refused_for_length)"
P5="test(=connect_token::tests::refusal_arms)"
CONTROL="package(proxenos-mesh-cert) & ($P1 | $P2 | $P3 | $P4 | $P5)"
DOC=VerifiedBasicVoucher

[ -z "$(git status --porcelain)" ] || { echo "tree not clean"; exit 1; }
summ() { # $1 label, $2 patch sha16 or -, then panoptest's output on stdin
  local out run verdict counts
  out="$(cat)"
  run="$(printf '%s\n' "$out" | sed -n 's/^run //p')"
  verdict="$(printf '%s\n' "$out" | sed -nE 's/^suite [^:]+: ([A-Z_]+).*/\1/p')"
  counts="$(printf '%s\n' "$out" | sed -n 's/^tests: //p')"
  [ -z "$counts" ] && counts="$(tail -1 "$ROOT/.panoptest/runs/$run/stdout.log" 2>/dev/null)"
  echo "$1 | patch $2 | head $HEAD | run $run | $verdict | $counts"
}
one() { # $1 id, $2 suite, then --param args
  local id="$1" suite="$2"; shift 2
  local P=".claude/splices/t84-$id.patch" F
  F="$(sed -n 's|^+++ b/||p' "$P")"
  local before; before="$(shasum -a 256 "$F" | cut -c1-16)"
  trap 'git apply -R "$P" 2>/dev/null' EXIT
  git apply "$P" && git diff -- "$F" | cmp -s - "$P" || { echo "$id: did not land as made"; git apply -R "$P"; exit 1; }
  panoptest run "$suite" --root "$ROOT" "$@" 2>&1 | summ "$id" "$(shasum -a 256 "$P" | cut -c1-16)"
  git apply -R "$P"; trap - EXIT
  [ "$(shasum -a 256 "$F" | cut -c1-16)" = "$before" ] || { echo "$id: restore mismatch"; exit 1; }
}
one p1-verify-admits-either-tier discriminate --param filter="$P1"
one p2-mint-admits-any-tier discriminate --param filter="$P2"
one p3-action-byte-constant discriminate --param filter="$P3"
one p4-no-cap-before-decode discriminate --param filter="$P4"
one p5-no-empty-artifact-check-at-decode discriminate --param filter="$P5"
panoptest run discriminate --root "$ROOT" --param filter="$CONTROL" 2>&1 | summ control -
one d1-basic-is-the-premium-type discriminate-doc --param package=proxenos-mesh-cert --param filter="$DOC"
one d2-basic-field-public discriminate-doc --param package=proxenos-mesh-cert --param filter="$DOC"
panoptest run discriminate-doc --root "$ROOT" --param package=proxenos-mesh-cert --param filter="$DOC" 2>&1 | summ doc-control -
git status --porcelain
