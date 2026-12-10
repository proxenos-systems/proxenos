#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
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

GIB_KIB=1048576

# Sets kib to the KiB du printed for a path, and partial to 1 when du also
# exited non-zero: it printed its total after an entry it could not read (a file
# locked by antivirus, say), so the total is a lower bound, still worth a
# warning. kib is empty only when du printed no number. Never fatal, so a read
# cannot end the report before a later line.
# -x so a bind-mounted or symlinked CARGO_HOME cannot inflate the total with
# another filesystem's contents.
size_kib() {
    local out rc=0
    out=$(du -sxk "$1" 2>/dev/null) || rc=$?
    kib="${out%%$'\t'*}"
    partial=0
    if ! [[ "$kib" =~ ^[0-9]+$ ]]; then kib=""; return 0; fi
    if [ "$rc" -ne 0 ]; then partial=1; fi
    return 0
}

# target/ first, warning included, so nothing after it can keep it from the log.
# Its size is shown to a tenth of a GiB and compared in KiB, so anything over
# the mark warns.
target_kib="" target_partial=0
if [ -d target ]; then
    size_kib target
    target_kib=$kib target_partial=$partial
    if [ -n "$target_kib" ]; then
        tenths=$((target_kib * 10 / GIB_KIB))
        target_size="$((tenths / 10)).$((tenths % 10)) GiB"
        unread=""
        if [ "$target_partial" = 1 ]; then
            target_size="at least ${target_size}"
            unread=", some entries unreadable"
        fi
        echo "target/: ${target_size}${unread} (warn above ${warn_target_gib} GiB)"
        if [ "$target_kib" -gt $((warn_target_gib * GIB_KIB)) ]; then
            echo "::warning title=CI target/ large::target/ is ${target_size} on this runner (warn above ${warn_target_gib} GiB). nightly-cache-refresh.yml wipes it each night on a self-hosted runner: check that its last run reached this one."
        fi
    else
        target_size=unreadable
        echo "target/: unreadable (du printed no size)"
    fi
else
    target_size=absent
    echo "target/: absent"
fi

echo
echo "== filesystem =="
df -h . || true

total_kib=0
# Set when a read failed or was partial: the total is then a lower bound.
lower=""
if [ -z "$target_only" ]; then
    echo
    echo "== build caches =="
    for d in target ee/target spikes/iroh-mesh/target crates/proxenos-sandbox/tests/fixtures/seccomp-probe/target ios/mesh-cert-ffi/target macos/proxenos-factor-ffi/target "${CARGO_HOME:-$HOME/.cargo}" "$HOME/ci-app-cache" \
             "$HOME/Library/Developer/CoreSimulator" "$HOME/Library/Developer/XCTestDevices" "$HOME/Library/Logs/CoreSimulator"; do
        if [ ! -d "$d" ]; then
            printf '  %-64s %8s\n' "$d" "absent"
            continue
        fi
        if [ "$d" = target ]; then
            # Sized above, not read again.
            kib=$target_kib partial=$target_partial
        else
            size_kib "$d"
        fi
        if [ -z "$kib" ]; then
            printf '  %-64s %8s\n' "$d" "unreadable"
            lower=1
            continue
        fi
        note=""
        if [ "$partial" = 1 ]; then note=" (at least)"; lower=1; fi
        printf '  %-64s %8s MiB%s\n' "$d" "$((kib / 1024))" "$note"
        total_kib=$((total_kib + kib))
    done
    printf '  %-64s %8s MiB%s\n' "TOTAL" "$((total_kib / 1024))" "${lower:+ (at least: a read failed)}"
fi

# df in 1 KiB blocks; --output is coreutils-only, so parse the portable form.
# A column that is not a number (a filesystem name with a space shifts it) is
# printed as read, never computed.
free_kib=$(df -Pk . 2>/dev/null | awk 'NR==2 {print $4}') || free_kib=""
echo
if [[ "$free_kib" =~ ^[0-9]+$ ]]; then
    free_gib=$((free_kib / GIB_KIB))
    echo "free: ${free_gib} GiB (warn below ${warn_free_gib} GiB)"
    if [ -n "$target_only" ]; then
        sized="target/ is ${target_size} (no other cache is sized on this lane)"
    else
        sized="build caches total ${lower:+at least }$((total_kib / GIB_KIB)) GiB"
    fi
    if [ "$free_gib" -lt "$warn_free_gib" ]; then
        echo "::warning title=CI cache disk low::${free_gib} GiB free on the runner; ${sized}. A self-hosted guest reclaims at its next job start (the pre-job floor) or at the nightly cache refresh, never mid-job: if a step here hit ENOSPC, re-run a PR run on a clear disk; a merge-queue entry is ejected and is enqueued again on fresh merge words. On a hosted runner this run may be close to ENOSPC."
    fi
else
    echo "free: not a number in df's output ('${free_kib}')"
fi
