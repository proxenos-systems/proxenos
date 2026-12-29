// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Consolidated integration-test binary: one binary instead of 5, so macOS
//! performs its first-exec security assessment on a single freshly-linked
//! artifact. Each former `tests/<name>.rs` is a module below (see
//! docs/future/0024 for why test-binary count is the macOS dev-loop bottleneck).

mod bench_wiremock;
mod common;
mod hosted_e2e;
mod llamacpp_e2e;
mod lmstudio_wiremock_e2e;
mod proxy_env;
mod reconcile;
mod vllm_wiremock_e2e;
mod wiremock_e2e;
