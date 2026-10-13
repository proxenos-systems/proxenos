# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Shared by the ios/tools scripts that drive Xcode (simulator-tests.sh,
# archive.sh). Sourced, never run: it defines functions and sets nothing
# until called. Each caller sets FAIL_TAG (its name in CI annotations)
# before sourcing.

# Every step that can fail ends in `fail`, so a failure names itself (and
# annotates in CI) instead of set -e ending the script without a word.
fail() {
    [ "${GITHUB_ACTIONS:-}" = "true" ] && echo "::error::${FAIL_TAG:-ios-tools}: $1"
    echo "FAIL: $1" >&2
    exit 1
}

# xcodebuild refuses to run under the Command Line Tools; default to the
# full Xcode when xcode-select points there and DEVELOPER_DIR is unset.
default_developer_dir() {
    if [ -z "${DEVELOPER_DIR:-}" ]; then
        case "$(xcode-select -p 2>/dev/null || true)" in
            *CommandLineTools*)
                [ -d /Applications/Xcode.app ] || fail "xcode-select points at the Command Line Tools and /Applications/Xcode.app is absent"
                export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer ;;
        esac
    fi
}
