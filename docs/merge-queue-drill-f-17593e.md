<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# Merge-queue drill F marker

This file exists only for the merge-queue S3 drill (check e). Drill E's queue
run fails unless this file is in the tree, so E is ejected while F, built
behind it, is rebuilt without E and lands. The S3 record PR removes this
file; the record is in `docs/release-engineering-followups.md`.
