// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Force a rebuild of `proxenos-store` whenever a migration file is added
// or modified. The `sqlx::migrate!` proc-macro reads the directory at
// compile time, but cargo's incremental tracking does not pick up newly-
// created migration files on its own — without this hint, adding a new
// `NNNN_*.sql` file leaves an older binary cached and downstream tests
// hit "no such table" errors. CI builds from scratch, so this only bites
// in local dev, but it is cheap to add and saves a future debugging trip.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
