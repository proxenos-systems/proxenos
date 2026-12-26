#!/usr/bin/env bash
# Exercise the real gate.sh avf with a fake nextest transcript. No Rust build,
# signing or VM boot: fake cargo handles only the three expected calls, and
# fake uname makes the warm-up/signing helpers take their non-macOS no-op.
# Pin what a caller sees after the gate captures a successful test's output:
# all self-skip/limitation shapes must survive, ordinary output stays quiet,
# and a failing nextest still fails the gate. The gate keeps that output as a
# log and prints its path and sha256, green or red. It runs in a throwaway
# tree, so no fake log lands among the real ones. Registered in panoptest.toml.
set -uo pipefail
cd "$(dirname "$0")/.."

# Two steps, each checked: `cd ""` succeeds in place, and the EXIT trap would
# then delete the caller's directory.
table_tmp="$(mktemp -d)" && [ -n "$table_tmp" ] && table_tmp="$(cd "$table_tmp" && pwd -P)" \
  || { echo 'avf-gate-table: mktemp -d failed' >&2; exit 2; }
trap 'rm -rf "$table_tmp"' EXIT
mkdir -p "$table_tmp/bin" "$table_tmp/tmp" "$table_tmp/tree/scripts"
tree="$table_tmp/tree"
logs="$tree/target/gate-logs"
cp .gitignore "$tree/"
cp scripts/gate.sh scripts/warm-macos-test-binaries.sh scripts/codesign-proxd-macos.sh "$tree/scripts/"
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR
{ git -C "$tree" init -q && git -C "$tree" add -A \
  && git -C "$tree" -c user.name=table -c user.email=table@example.invalid \
    -c commit.gpgsign=false -c core.hooksPath=/dev/null commit -q -m tree \
  && head="$(git -C "$tree" rev-parse --short HEAD)"; } \
  || { echo 'avf-gate-table: cannot make the throwaway tree' >&2; exit 2; }

cat >"$table_tmp/bin/uname" <<'EOF'
#!/usr/bin/env bash
echo Linux
EOF
# A clock that stands still, or the two-runs row would pass whenever a second
# went by between its runs.
cat >"$table_tmp/bin/date" <<'EOF'
#!/usr/bin/env bash
[ "$*" = '-u +%Y%m%dT%H%M%SZ' ] || { echo "fake date: unexpected call: $*" >&2; exit 99; }
echo 20260102T030405Z
EOF
# The gate's temporary files in a folder of the table's own: macOS's mktemp
# does not follow TMPDIR.
cat >"$table_tmp/bin/mktemp" <<'EOF'
#!/usr/bin/env bash
exec /usr/bin/mktemp "${0%/bin/mktemp}/tmp/gate.XXXXXX"
EOF
# A copy that breaks off, on demand.
cat >"$table_tmp/bin/cp" <<'EOF'
#!/usr/bin/env bash
[ -n "${FAKE_GATE_CP_BREAKS:-}" ] || exec /bin/cp "$@"
head -c 5 "$1" >"$2"
echo 'fake cp: no space left' >&2
exit 1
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
    [ -z "${FAKE_GATE_LOSE_LOG:-}" ] || rm -rf "${0%/bin/cargo}/tree/target/gate-logs"
    exit "$FAKE_GATE_EXIT" ;;
  *) echo "fake cargo: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$table_tmp/bin"/*

fails=0
# row <name> <transcript> <warning count> <required diagnostic> [nextest exit]
row() {
  local name="$1" transcript="$2" count="$3" diagnostic="$4" nextest_exit="${5:-0}"
  local output status expected_exit=0 verdict=PASS
  output="$(PATH="$table_tmp/bin:$PATH" FAKE_GATE_TRANSCRIPT="$transcript" \
    FAKE_GATE_EXIT="$nextest_exit" "$tree/scripts/gate.sh" avf 2>&1)"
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

# log_row <name> <nextest exit> <-dirty or empty> <runs>: each run leaves one
# file that holds the transcript, is named for its time and head, and is printed
# with its own hash; the transcript's skip line still warns, and no temporary
# file stays.
log_row() {
  local name="$1" nextest_exit="$2" dirty="$3" runs="$4" output='' verdict=PASS transcript f n
  transcript="transcript of $name"$'\n'"  $skipping"
  rm -rf "$logs" "$table_tmp/tmp"; mkdir "$table_tmp/tmp"
  for ((n = 0; n < runs; n++)); do
    output+="$(PATH="$table_tmp/bin:$PATH" FAKE_GATE_TRANSCRIPT="$transcript" \
      FAKE_GATE_EXIT="$nextest_exit" "$tree/scripts/gate.sh" avf 2>&1)"$'\n'
  done
  n=0
  for f in "$logs"/*; do
    [ -f "$f" ] || continue
    n=$((n + 1))
    [[ "$f" =~ /avf-20260102T030405Z-"$head$dirty"-[0-9]+\.log$ ]] || verdict="FAIL (log name: ${f##*/})"
    [ "$(cat "$f")" = "$transcript" ] || verdict='FAIL (the log is not the transcript)'
    grep -Fxq "avf log: $f sha256 $(shasum -a 256 <"$f" | cut -d' ' -f1)" <<<"$output" \
      || verdict='FAIL (no line with the path and hash)'
  done
  [ "$(grep -Fxc "      $skipping" <<<"$output")" -eq "$runs" ] || verdict='FAIL (the skip line was not read)'
  [ -z "$(ls -A "$table_tmp/tmp")" ] || verdict='FAIL (a temporary file stays)'
  [ "$n" -eq "$runs" ] || verdict="FAIL ($n log(s), expected $runs)"
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then
    fails=$((fails + 1))
    printf '%s\n' "$output" | sed 's/^/    | /'
  fi
}

# lost_row <name> <nextest exit>: the log cannot be kept. The verdict is the
# tests' own, no part of a log stays in the folder, and the WARN names the whole
# one, which is still there.
lost_row() {
  local name="$1" nextest_exit="$2" output status verdict=PASS left want='GATE: PASSED (avf)' want_exit=0
  [ "$nextest_exit" -eq 0 ] || { want='GATE: FAILED (avf)'; want_exit=1; }
  rm -rf "$table_tmp/tmp"; mkdir "$table_tmp/tmp"
  output="$(PATH="$table_tmp/bin:$PATH" FAKE_GATE_TRANSCRIPT="transcript of $name" \
    FAKE_GATE_EXIT="$nextest_exit" "$tree/scripts/gate.sh" avf 2>&1)"
  status=$?
  left="$(grep -lFx "transcript of $name" "$table_tmp/tmp"/* 2>/dev/null)"
  if [ "$status" -ne "$want_exit" ] || ! grep -Fxq "$want" <<<"$output"; then
    verdict="FAIL (exit $status, expected $want_exit and '$want')"
  elif [ -z "$left" ]; then
    verdict='FAIL (the whole log is gone)'
  elif ! grep -Fxq "WARN  avf log: not kept in target/gate-logs, still at $left; the verdict is the tests' own" <<<"$output"; then
    verdict='FAIL (no WARN that names the whole log)'
  elif [ -n "$(ls "$logs"/avf-* 2>/dev/null)" ]; then
    verdict='FAIL (a part of a log stays in the folder)'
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
rm -rf "$logs"
echo 'a file where the folder goes' >"$logs"
lost_row log-folder-cannot-be-made 0
rm -f "$logs"
FAKE_GATE_CP_BREAKS=1 lost_row log-copy-breaks-off-on-green 0
FAKE_GATE_CP_BREAKS=1 lost_row log-copy-breaks-off-on-red 101
log_row log-kept-on-green 0 '' 1
log_row log-kept-on-red 101 '' 1
log_row log-of-two-runs 0 '' 2
FAKE_GATE_LOSE_LOG=1 log_row log-folder-lost-mid-run 0 '' 1
touch "$tree/uncommitted"
log_row log-names-a-dirty-tree 0 -dirty 1
rm "$tree/uncommitted"
echo 'no index' >"$tree/.git/index"
log_row log-of-a-tree-git-cannot-read 0 -dirty 1

if [ "$fails" -ne 0 ]; then
  echo "avf-gate-table: $fails row(s) FAILED"
  exit 1
fi
echo 'avf-gate-table: every row PASSED'
