// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The crate's table tests, one binary (the macOS gate's cost is per test
//! binary). Each module ports the iOS tests named in its header.

#[path = "table/baseline.rs"]
mod baseline;
#[path = "table/decode.rs"]
mod decode;
#[path = "table/diff.rs"]
mod diff;
#[path = "table/first_request.rs"]
mod first_request;
#[path = "table/grant_diff.rs"]
mod grant_diff;
#[path = "table/messages.rs"]
mod messages;
#[path = "table/render.rs"]
mod render;
#[path = "table/rows.rs"]
mod rows;
#[path = "table/screen.rs"]
mod screen;
