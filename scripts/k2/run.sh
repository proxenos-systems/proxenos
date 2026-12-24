#!/usr/bin/env bash
# MEASUREMENT BRANCH ONLY, never merged. One daemon test, notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured, ten times
# each at main (1b8b7359) and at #1055 (this tree's code, ebd58014), alternated: H MM HH ... H. No retry.
# wait.patch goes into the test helper of BOTH arms: it waits 120 s for its guest, not 15 s, and prints when the guest answered and
# whether the 15 s would have been missed. So we see whether such a guest is slow or stuck. No limit of proxd's is changed.
# While each guest boots, watch.sh reads the cgroup files of its scope and of every parent. Runs on one self-hosted Linux runner.
# Both arms use the runner's newest guest archive, the pinned VMM and the same environment as ci.yml's test step.
# Main's build has its own target folder under RUNNER_TEMP, removed at the end; this tree's uses the runner's warm one.
set -uo pipefail
stop() { echo "::error::$*"; exit 3; }
MAIN=1b8b735963ae0b6af134e4d5838b1ad46ee5dc81
CODE=ebd58014e9ac2f60a775021f2efc23751e815573
HERE=$PWD
WORK="$RUNNER_TEMP/k2"
OUT="$WORK/readings"
STOP_MINUTE=66 # of the job; a try takes 260 s at most, the job is cut at 75 min
LAST=$((${K2_JOB_START:?} + STOP_MINUTE * 60))
rm -rf -- "$WORK"
mkdir -p "$OUT" "$WORK/logs" || stop "folders"
WATCH=""
PATCHED=""
finish() {
  if [ -n "$WATCH" ]; then kill "$WATCH" 2>/dev/null; fi
  if [ -n "$PATCHED" ]; then git -C "$HERE" apply -R scripts/k2/wait.patch; fi
  git -C "$HERE" worktree remove --force "$WORK/main" 2>/dev/null
  rm -rf -- "$WORK/main" "$WORK/main-target"
}
trap finish EXIT
trap 'exit 130' INT TERM HUP

# The code is #1055's: this branch adds only the workflow and scripts/k2.
[ -z "$(git diff --name-only "$CODE" HEAD -- . ':!.github/workflows/runner-selftest.yml' ':!scripts/k2')" ] || stop "this tree is not $CODE"
git worktree add -q --detach "$WORK/main" "$MAIN" || stop "the worktree for main"
git -C "$WORK/main" apply "$HERE/scripts/k2/wait.patch" || stop "the longer wait, main"
git apply scripts/k2/wait.patch || stop "the longer wait, #1055"
PATCHED=1
HELPER=crates/proxenos-daemon/tests/integration/common/mod.rs
[ "$(git diff --name-only)" = "$HELPER" ] && [ "$(git -C "$WORK/main" diff --name-only)" = "$HELPER" ] || stop "the longer wait changed another file"
cmp "$HELPER" "$WORK/main/$HELPER" || stop "the two arms' helpers differ"
echo "kernel $(uname -r); $(systemctl --version | head -1); $(nproc) CPUs"
for f in /sys/kernel/mm/transparent_hugepage/enabled /sys/kernel/mm/transparent_hugepage/defrag /sys/module/kvm/parameters/halt_poll_ns \
  /sys/devices/system/cpu/cpuidle/current_driver /sys/devices/system/cpu/cpuidle/current_governor; do
  echo "$f: $(cat "$f" 2>&1)"
done

cache="$RUNNER_TOOL_CACHE/proxenos-fc-guest"
[ "$(find "$cache" -name '*.tar.zst' | wc -l)" -eq 1 ] || stop "not exactly one guest archive is kept on this runner"
img=$(find "$cache" -name '*.tar.zst')
echo "$(basename "$img" .tar.zst)  $img" | sha256sum --check --status - || stop "the guest archive is not what its name says"
echo "guest $(basename "$img")"
assets/firecracker-vmm/fetch.sh "$RUNNER_TEMP/fc-vmm" || stop "the VMM"
export PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE=$img PROXENOS_FIRECRACKER_BINARY="$RUNNER_TEMP/fc-vmm/firecracker"
export PROXENOS_TEST_FC_GUEST_DIR="$RUNNER_TOOL_CACHE/proxenos-fc-guest-unpacked"
export PROXENOS_TEST_BASE_IMAGE_DIR="$RUNNER_TOOL_CACHE/proxenos-base-image-unpacked"
# A skip fails the test:
export PROXENOS_REQUIRE_FIRECRACKER_TIER=1 PROXENOS_REQUIRE_SSH_TOOLS=1 PROXENOS_REQUIRE_LIVE_SANDBOX=1
export PROXENOS_REQUIRE_LANDLOCK=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1
export PROXENOS_TEST_PROXD_LOG="warn,proxenos_sandbox::backend::firecracker=info"
export CARGO_INCREMENTAL=0 CARGO_TERM_COLOR=never

arm_env() { # main builds beside the runner's warm target, never in it
  if [ "$1" = main ]; then cd "$WORK/main" && export CARGO_TARGET_DIR="$WORK/main-target"; else cd "$HERE" && unset CARGO_TARGET_DIR; fi
}
for arm in head main; do
  start=$(date +%s)
  (arm_env "$arm" && cargo nextest run --locked -p proxenos-daemon --test integration --no-run) > "$WORK/logs/build-$arm.log" 2>&1 \
    || { tail -40 "$WORK/logs/build-$arm.log"; stop "the build of $arm failed: no try was made"; }
  echo "build $arm: $(($(date +%s) - start)) s"
done
df -h "$RUNNER_TEMP" | tail -1

TEST='ssh_e2e::notice::notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured'
facts() { date -Is; head -1 /proc/stat; cat /proc/loadavg /proc/pressure/cpu /proc/pressure/memory /proc/pressure/io; grep -E '^(MemFree|MemAvailable|Cached|AnonHugePages):' /proc/meminfo
  cat /proc/buddyinfo; grep -E '^(compact_stall|compact_fail|compact_success|allocstall_[a-z0-9_]+|thp_fault_alloc|thp_fault_fallback) ' /proc/vmstat; }
bad=0
n=0
one() {
  local arm=$1 d rc t0 t1 shots id from
  if [ "$(date +%s)" -ge "$LAST" ]; then echo "STOP RULE: minute $STOP_MINUTE of the job, no try for $arm"; return; fi
  n=$((n + 1))
  from=$(date -u +%FT%TZ)
  d="$OUT/$(printf '%02d' "$n")-$arm"
  mkdir "$d"
  facts > "$d/before.txt" 2>&1
  bash "$HERE/scripts/k2/watch.sh" "$d" & WATCH=$!
  t0=$(date +%s%3N)
  (arm_env "$arm" && timeout --signal=TERM --kill-after=20 240 cargo nextest run --locked -p proxenos-daemon --test integration --retries 0 \
    --no-tests=fail --success-output immediate --failure-output immediate -E "test(=$TEST)") > "$WORK/logs/$n.log" 2>&1
  rc=$?
  t1=$(date +%s%3N)
  touch "$d/stop"; wait "$WATCH"; WATCH=""
  facts > "$d/after.txt" 2>&1
  # The test destroys its VM also when it fails. A try that was cut could leave one: stop only the VMs that this try's log names.
  for id in $(grep -aoE 'sandbox_id=[0-9a-f-]{36}' "$WORK/logs/$n.log" | sort -u | cut -d= -f2 | tr -d -); do
    if systemctl --user --quiet is-active "proxenos-vm-$id.scope"; then echo "    LEFT BEHIND, stopping it"; systemctl --user stop "proxenos-vm-$id.scope"; fi
  done
  shots=$(find "$d" -name 'proxenos-vm-*.txt' | wc -l)
  echo "TRY $n $arm from $from exit $rc wall $((t1 - t0)) ms snapshots $shots"
  sed 's/\x1b\[[0-9;]*m//g' "$WORK/logs/$n.log" | grep -aoE '^ *[0-9T:.-]+Z .*(Running Firecracker|Artificially kick|Linux version [^ ]+|Run /[^ ]+)|K2-GUEST .*|Error: .*' | cut -c1-200 | sed 's/^/    /'
  # As ci.yml shows a failed test, so that a slow guest's console is kept; also when the guest came late and the test then passed.
  if [ "$rc" -ne 0 ] || grep -aq 'K2-GUEST .*: MISS' "$WORK/logs/$n.log"; then echo "::group::try $n, $arm, whole output"; cat "$WORK/logs/$n.log"; echo "::endgroup::"; fi
  grep -aqE 'Running Firecracker' "$WORK/logs/$n.log" || { echo "    INSTRUMENT ERROR: no guest was started"; bad=1; }
  grep -aq 'K2-GUEST ' "$WORK/logs/$n.log" || { echo "    INSTRUMENT ERROR: the longer wait said nothing"; bad=1; }
  [ "$shots" -ge 1 ] || { echo "    INSTRUMENT ERROR: no cgroup file was read"; bad=1; }
}
one head
for i in 1 2 3 4 5 6 7 8 9; do
  if [ $((i % 2)) -eq 1 ]; then one main; one main; else one head; one head; fi
done
one head
echo "done; tries $n; instrument errors: $bad"
# A failed test is a result, not a red job.
exit "$bad"
