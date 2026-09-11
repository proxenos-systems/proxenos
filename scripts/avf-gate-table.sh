#!/usr/bin/env bash
# Exercise the real gate.sh avf with a fake nextest transcript. No Rust build,
# signing or VM boot: fake cargo handles only the three expected calls, and
# fake uname makes the warm-up/signing helpers take their non-macOS no-op.
# Pin what a caller sees after the gate captures a successful test's output:
# all self-skip/limitation shapes must survive, ordinary output stays quiet,
# and a failing nextest still fails the gate. Registered in panoptest.toml.
set -uo pipefail
cd "$(dirname "$0")/.."

table_tmp="$(mktemp -d)"
trap 'rm -rf "$table_tmp"' EXIT
mkdir -p "$table_tmp/bin"

cat >"$table_tmp/bin/uname" <<'EOF'
#!/usr/bin/env bash
echo Linux
EOF
cat >"$table_tmp/bin/cargo-nextest" <<'EOF'
#!/usr/bin/env bash
echo 'fake cargo-nextest must only be discovered, never executed directly' >&2
exit 99
EOF
cat >"$table_tmp/bin/cargo" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
case "$*" in
  'nextest run --workspace --no-run -E '*)
    [ "$#" -eq 6 ] || exit 99
    exit 0 ;;
  'nextest list --workspace --list-type binaries-only --message-format json')
    printf '%s\n' '{"rust-binaries":{"proxenos-sandbox":{"binary-path":"/fake/sandbox-lib"},"proxenos-sandbox::integration":{"binary-path":"/fake/sandbox-integration"}}}' ;;
  'nextest run --workspace --success-output immediate -E '*)
    [ "$#" -eq 7 ] || exit 99
    printf '%s\n' "$FAKE_GATE_TRANSCRIPT"
    exit "$FAKE_GATE_EXIT" ;;
  *) echo "fake cargo: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$table_tmp/bin/uname" "$table_tmp/bin/cargo-nextest" "$table_tmp/bin/cargo"

fails=0
# row <name> <transcript> <warning count> <required diagnostic> [nextest exit]
row() {
  local name="$1" transcript="$2" count="$3" diagnostic="$4" nextest_exit="${5:-0}"
  local output status expected_exit=0 verdict=PASS
  output="$(PATH="$table_tmp/bin:$PATH" FAKE_GATE_TRANSCRIPT="$transcript" \
    FAKE_GATE_EXIT="$nextest_exit" scripts/gate.sh avf 2>&1)"
  status=$?
  [ "$nextest_exit" -eq 0 ] || expected_exit=1
  if [ "$status" -ne "$expected_exit" ]; then
    verdict="FAIL (exit $status, expected $expected_exit)"
  elif [ "$count" -eq 0 ]; then
    if grep -q '^WARN  avf:' <<<"$output"; then
      verdict='FAIL (ordinary output produced a skip warning)'
    fi
  elif ! grep -Fq "WARN  avf: $count skip/limitation diagnostic(s)" <<<"$output"; then
    verdict="FAIL (missing warning for $count diagnostic(s))"
  fi
  if [ -n "$diagnostic" ] && ! grep -Fq -- "$diagnostic" <<<"$output"; then
    verdict="FAIL (hidden diagnostic: $diagnostic)"
  fi
  if [ "$expected_exit" -eq 0 ] && ! grep -q '^GATE: PASSED (avf)$' <<<"$output"; then
    verdict='FAIL (successful nextest did not finish the gate)'
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then
    fails=$((fails + 1))
    printf '%s\n' "$output" | sed 's/^/    | /'
  fi
}

parity='PARITY-SKIP native_macos_vm: embedded image is empty'
skipping='skipping live_macos_pty_attach_interactive_session: PROXENOS_LIVE_PTY_TESTS not set'
g1='skip: g1_avf_clone_push_refusal_and_revocation: ssh-add not on PATH'
limitation='live_macos_recipe_launch_claude_code_against_omlx: REACHED the documented v1.0 limitation — claude attempted the inference call but the CONNECT-only egress cannot carry a plain-http base URL (docs/future/0016). Egress trail: []'

row ordinary-success 'PASS test completed its assertions' 0 ''
row parity-skip "  $parity" 1 "$parity"
row daemon-skip "  $skipping" 1 "$skipping"
row g1-prerequisite-skip "  $g1" 1 "$g1"
row documented-limitation "  $limitation" 1 "$limitation"
row ordinary-mentions $'a diagnostic mentions skip: without reporting a skip\nskippingish is not the skip prefix\nunrelated_test: REACHED the documented milestone' 0 ''
row mixed-diagnostics "$(printf '%s\n' "$parity" "  $skipping" "$g1" "  $g1" "$limitation")" 4 "$g1"
row failing-nextest 'the test assertion failed' 0 'GATE: FAILED (avf)' 101

if [ "$fails" -ne 0 ]; then
  echo "avf-gate-table: $fails row(s) FAILED"
  exit 1
fi
echo 'avf-gate-table: every row PASSED'
