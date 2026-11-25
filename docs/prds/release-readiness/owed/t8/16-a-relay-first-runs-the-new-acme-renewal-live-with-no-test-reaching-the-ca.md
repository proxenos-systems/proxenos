# owed/release-readiness/t8/16 — A relay first runs tokio-rustls-acme 0.10.0's certificate renewal live, with no test reaching the certificate authority
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-11-24 — the iroh 1.5.0 bump lane, from the operator's word on the build-start acme read (rr-iroh-bump-acme-track-1)
> **Blocking:** None (the operator's ruling rr-arb98-acme-blocking-3, 2026-11-24): it gates neither the release nor a relay's redeploy; the repair below is kept ready.

The iroh 1.5.0 move takes tokio-rustls-acme from 0.9.1 to 0.10.0. Agora's relay uses it, through
iroh-relay's `CertConfig::LetsEncrypt`, when `[relay.tls]` is set
(`crates/proxenos-agora/src/relay.rs`). The bump lane read the whole 0.9.1 → 0.10.0 `src/` diff and
found the order, challenge and renewal logic unchanged (rr-iroh-bump-reads-1). No test in the
repository reaches a certificate authority, so the new client has not run against one.

A relay takes the new client only when it is redeployed. With a certificate in its cache, it does
not contact the certificate authority at start: tokio-rustls-acme 0.10.0 loads the cached
certificate and waits until its renewal point, `not_after` minus a third of the certificate's
lifetime (`src/state.rs:242-247`), before it orders. For a 90-day certificate that is 30 days
before expiry. So the first live run of the new client is that relay's first renewal after the
redeploy. A failed order is retried with a doubling wait, capped at 2^16 s
(`src/state.rs:424-425`), while the relay keeps serving the old certificate. iroh-relay 1.5.0 logs
a failed ACME event at error level and a successful one at debug (its `src/server.rs:776-778`).
Agora's journal admits a target other than its own only at error
(`crates/proxenos-agora/src/logging.rs:91-97`, `journal_admits`), so a failed order reaches the
relay's journal and a successful order or renewal does not. Besides that line, a failure shows
only in the served certificate's validity dates, which do not move past the renewal point, and
then in the lapse.

Read in 0.10.0's source, not measured: a relay started with an empty certificate cache orders
at once. `AcmeState::new` starts the cache load (`src/state.rs:177-185`). The directory cache
returns no certificate when its file is absent (`src/caches/dir.rs:66-73`). An empty load falls
through (`src/state.rs:397`) to the order step, which runs without a wait
(`src/state.rs:431-458`).

**Being ready to repair.** After a relay's renewal point, a third of its certificate's lifetime
before expiry, the operator reads that relay's journal for ACME error lines and reads the served
certificate's validity dates. A failed renewal is retried while the old certificate keeps serving,
so a failure found at the renewal point leaves the rest of that third to repair it: about 30 days
for a 90-day certificate. The repair is to roll the relay back to a build from before this change
(tokio-rustls-acme 0.9.1) or to fix forward. Read in the source, not measured: 0.9.1 finds and
parses the certificate and account files 0.10.0 writes (the same file names,
`src/caches/dir.rs:41-59` in both versions; the same PEM bundle and the same PKCS#8 account bytes);
how either version loads the account bytes back was not read.

**Close:** a live order or renewal under tokio-rustls-acme 0.10.0, observed on a relay and
recorded with its date. Success is read from the served certificate's new validity dates, with no
ACME error line in the relay's journal since the redeploy (a success writes no journal line). This
is the operator's act on a relay.

Open ends:
- A check that warns before a relay's certificate lapses.
- Whether a relay started with an empty certificate cache does order at once, as the source reads
  above. Not measured.
- Whether a rolled-back relay renews from a cache the new client wrote. Not measured.
