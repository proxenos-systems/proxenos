#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# scrub: ANSI codes, CRs, the machine SID's domain part, the user profile path.
LC_ALL=C sed -e 's/\x1b\[[0-9;]*m//g' -e 's/\r$//' -e 's/S-1-5-21-720390108-2935705586-3133287330/S-1-5-21-<mjolnir>/g' -e 's/C:\\Users\\[Dd]ustin/%USERPROFILE%/g' -e 's#C:/Users/[Dd]ustin#%USERPROFILE%#g' "$@"
