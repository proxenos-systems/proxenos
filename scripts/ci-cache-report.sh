#!/usr/bin/env bash
#
# Report build-cache disk usage at the end of a CI run.
#
# REPORTS ONLY. It never deletes anything, and that is deliberate. Eviction
# belongs to the host. A self-hosted guest reclaims at three points, none of
# them mid-job: the nightly cache refresh, a free-space floor checked before
# each job, and a daily high-water sweep. A bare-metal runner kept as the
# rollback lever has a daily `cargo sweep` and a hard disk quota. A cleanup step
# here would add latency to every PR and would only ever run when CI runs —
# precisely the moment it may already be too late.
#
# Output goes to the step log, plus a `::warning::` annotation when free space
# gets low. Annotations rather than a PR comment on purpose: a comment needs
# `pull-requests: write` on every run just to report a number, and ci.yml
# declares `permissions: contents: read`. Annotations surface in the run summary
# and the PR checks UI at zero permission cost.
#
# Useful on BOTH runner types and intentionally run unconditionally, so the
# hosted lane keeps exercising it — a self-hosted-only step is one that is never
# tested until the day it matters. On hosted it documents the headroom the
# "Free up runner disk" step bought; on self-hosted it shows whether the warm
# target/ is growing toward its cap.
#
# Design + measurements: docs/build/self-hosted-ci-runner.md
set -euo pipefail

cd "$(dirname "$0")/.."

# Low-free-space threshold in GiB. The hosted `linux` job starts with ~47 GiB
# free of 72 after the SDK purge, uses ~36 GiB, and builds a ~94 MB base image
# into every artifact (ci.yml's "Free up runner disk"; run 42005743048 ended at
# 11 GiB free), so the default is set where there is still room to react rather
# than where the build has already failed.
warn_free_gib="${CI_CACHE_WARN_FREE_GIB:-6}"

# High-water mark for the in-tree target/ alone, in GiB. A self-hosted runner's
# target/ is wiped each night by nightly-cache-refresh.yml, so one day's growth
# sits far below this; crossing it means the nightly wipe stopped reaching this
# runner (the macOS runner's target/ had grown to 146 GB before it had one).
# A warning only: a size never fails a job.
warn_target_gib="${CI_CACHE_WARN_TARGET_GIB:-100}"

# Set only by the Windows lanes: size target/ and free space, nothing else. On
# the self-hosted Windows runner a du of CARGO_HOME alone took most of the
# report's six minutes (#922's first windows run), and target/ is the one
# resource the report exists to watch there.
target_only="${CI_CACHE_REPORT_TARGET_ONLY:-}"

# KiB used under a path, or nothing when du fails or prints no number: a read
# that fails is reported, never fatal, so it cannot end the report before a
# later line.
# -x so a bind-mounted or symlinked CARGO_HOME cannot inflate the total with
# another filesystem's contents.
size_kib() {
    local kib
    kib=$(du -sxk "$1" 2>/dev/null | cut -f1) || kib=""
    if [[ "$kib" =~ ^[0-9]+$ ]]; then echo "$kib"; fi
    return 0
}

# target/ first, warning included, so nothing after it can keep it from the log.
target_kib=0
if [ -d target ]; then
    target_kib=$(size_kib target)
    if [ -n "$target_kib" ]; then
        target_gib=$((target_kib / 1024 / 1024))
        echo "target/: ${target_gib} GiB (warn above ${warn_target_gib} GiB)"
        if [ "$target_gib" -gt "$warn_target_gib" ]; then
            echo "::warning title=CI target/ large::target/ is ${target_gib} GiB on this runner (warn above ${warn_target_gib} GiB). nightly-cache-refresh.yml wipes it each night on a self-hosted runner: check that its last run reached this one."
        fi
    else
        target_kib=0
        echo "target/: unreadable (du failed)"
    fi
else
    echo "target/: absent"
fi

echo
echo "== filesystem =="
df -h . || true

total_kib=$target_kib
if [ -z "$target_only" ]; then
    echo
    echo "== build caches =="
    for d in target ee/target spikes/iroh-mesh/target crates/proxenos-sandbox/tests/fixtures/seccomp-probe/target ios/mesh-cert-ffi/target macos/proxenos-factor-ffi/target "${CARGO_HOME:-$HOME/.cargo}" "$HOME/ci-app-cache" \
             "$HOME/Library/Developer/CoreSimulator" "$HOME/Library/Developer/XCTestDevices" "$HOME/Library/Logs/CoreSimulator"; do
        if [ "$d" = target ] && [ -d target ]; then
            # Sized above.
            printf '  %-64s %8s MiB\n' "$d" "$((target_kib / 1024))"
        elif [ -d "$d" ]; then
            kib=$(size_kib "$d")
            if [ -n "$kib" ]; then
                printf '  %-64s %8s MiB\n' "$d" "$((kib / 1024))"
                total_kib=$((total_kib + kib))
            else
                printf '  %-64s %8s\n' "$d" "unreadable"
            fi
        else
            printf '  %-64s %8s\n' "$d" "absent"
        fi
    done
    printf '  %-64s %8s MiB\n' "TOTAL" "$((total_kib / 1024))"
fi

# df in 1 KiB blocks; --output is coreutils-only, so parse the portable form.
# A column that is not a number (a filesystem name with a space shifts it) is
# printed as read, never computed.
free_kib=$(df -Pk . 2>/dev/null | awk 'NR==2 {print $4}') || free_kib=""
echo
if [[ "$free_kib" =~ ^[0-9]+$ ]]; then
    free_gib=$((free_kib / 1024 / 1024))
    echo "free: ${free_gib} GiB (warn below ${warn_free_gib} GiB)"
    if [ -n "$target_only" ]; then
        sized="target/ is $((target_kib / 1024 / 1024)) GiB (no other cache is sized on this lane)"
    else
        sized="build caches total $((total_kib / 1024 / 1024)) GiB"
    fi
    if [ "$free_gib" -lt "$warn_free_gib" ]; then
        echo "::warning title=CI cache disk low::${free_gib} GiB free on the runner; ${sized}. A self-hosted guest reclaims at its next job start (the pre-job floor) or at the nightly cache refresh, never mid-job: if a step here hit ENOSPC, re-run a PR run on a clear disk; a merge-queue entry is ejected and is enqueued again on fresh merge words. On a hosted runner this run may be close to ENOSPC."
    fi
else
    echo "free: not a number in df's output ('${free_kib}')"
fi
