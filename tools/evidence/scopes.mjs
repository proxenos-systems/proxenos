// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The one switch: a results directory joins by carrying an `evidence-registry.json` and being listed here.
// A module of its own, with no import and no side effect, so tools/tracker/tracker.mjs reads the same list as
// tools/evidence/evidence.mjs without loading evidence.mjs, which runs git when it loads.
export const SCOPES = ['docs/prds/gortyn/results', 'docs/prds/release-readiness/results'];
