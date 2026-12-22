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
Agora's journal admits a target other than its own only at error, and since #1001 not the error lines a stranger can cause (`crates/proxenos-agora/src/logging.rs`, `journal_admits` and `stranger_driven`). A failed order's line is not one of those, so it still reaches the relay's journal, and a successful order or renewal does not. Besides that line, a failure shows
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
how either version loads the account bytes back was not read. A relay redeployed from a build with
the certificate check (the first open end below) also journals the served certificate's new dates
after a renewal, and a `certificate renewal overdue` line once one is late (the agora README).

**Close:** a live order or renewal under tokio-rustls-acme 0.10.0, observed on a relay and
recorded with its date. Success is read from the served certificate's new validity dates, with no
ACME error line in the relay's journal since the redeploy (a success writes no journal line). This
is the operator's act on a relay.

Open ends:
- A check that warns before a relay's certificate lapses: built (the operator's ruling
  rr-cert-lapse-plan-2). A relay with `[relay.tls]` reads the dates of the certificate it serves
  and journals them under `proxenos_agora::cert`, with `warn` and `error` lines while a renewal is
  overdue and an `error` line once it has lapsed (the agora README). Its pins are proved by splices
  at head 414c5617fecf0ce5713753b2e640917c32a72b85, each applied to a clean tree (panoptest
  `discriminate-package`, proxenos-agora with `mesh`):
  - splice S1 (`61e17bf2769419b6`) on `the_verdict_at_each_edge`: discriminate `20261127-003715Z-38897-000000` MET, 1 selected / 1 failed;
  - splice S2 (`266368a8fb176407`) on `the_verdict_at_each_edge`: discriminate `20261127-003719Z-39093-000000` MET, 1 selected / 1 failed;
  - splice S3 (`390b5c8d3ccdb6e9`) on `the_verdict_at_each_edge`: discriminate `20261127-003722Z-39342-000000` MET, 1 selected / 1 failed;
  - splice S4 (`8eb493d8ea838581`) on `the_verdict_at_each_edge`: discriminate `20261127-003725Z-39524-000000` MET, 1 selected / 1 failed;
  - splice S5 (`52b333b4736a7acb`) on `the_verdict_at_each_edge`: discriminate `20261127-003728Z-39691-000000` MET, 1 selected / 1 failed;
  - splice S6 (`acf1e228318f1bee`) on `the_read_returns_the_served_certificates_dates`: discriminate `20261127-003731Z-40103-000000` MET, 1 selected / 1 failed;
  - splice S7 (`e966cc98a4c3ad24`) on `the_read_returns_the_served_certificates_dates`: discriminate `20261127-003734Z-40278-000000` MET, 1 selected / 1 failed;
  - splice S8 (`7c4db43cdfabba39`) on `a_closed_port_fails_as_connect`: discriminate `20261127-003739Z-40564-000000` MET, 1 selected / 1 failed;
  - splice S9 (`b4fd08a1ffd312f7`) on `the_certificate_check_lines`: discriminate `20261127-003743Z-40787-000000` MET, 1 selected / 1 failed;
  - splice S10 (`d4b90e4e3c0ee5f0`) on `the_certificate_check_lines`: discriminate `20261127-003747Z-40973-000000` MET, 1 selected / 1 failed;
  - splice S11 (`eea5a46d5d7cb1f6`) on `the_certificate_check_lines`: discriminate `20261127-003751Z-41265-000000` MET, 1 selected / 1 failed;
  - splice S12 (`f4faee7f6311a542`) on `the_certificate_check_lines`: discriminate `20261127-003754Z-41478-000000` MET, 1 selected / 1 failed;
  - splice S13 (`6ed19d00fa4322e6`) on `an_unspecified_bind_is_dialled_on_its_loopback`: discriminate `20261127-003800Z-41669-000000` MET, 1 selected / 1 failed;
  - splice S14 (`e7cb70822618c13b`) on `both_run_loops_start_the_certificate_check`: discriminate `20261127-003805Z-42281-000000` MET, 1 selected / 1 failed;
  - splice S15 (`52188306f8e18e4f`) on `only_a_tls_relay_is_checked`: discriminate `20261127-003809Z-42546-000000` MET, 1 selected / 1 failed;
  - splice S16 (`67a5c6fbf42e62cc`) on `a_trickling_listener_is_cut_off_at_the_bound`: discriminate `20261127-003813Z-42800-000000` MET, 1 selected / 1 failed;
  - splice S17 (`10a07f2201eb5d66`, the read's deadline set to its start) on `a_trickling_listener_is_cut_off_at_the_bound`: discriminate `20261127-004932Z-4009-000000` MET, 1 selected / 1 failed, run at head 91eef4a4123cc966e18b8c4c1944dfe5564a78a7, which changes only docs after 414c5617;
  - control, the eight pins unspliced: `20261127-003822Z-43217-000000` VIOLATED, 8 selected / 0 failed.
  Superseded, run at head fb885dc3 before the first local review's fixes: `20261126-225928Z-70472-000000`, `20261126-225931Z-70725-000000`, `20261126-225934Z-71019-000000`, `20261126-225938Z-71259-000000`, `20261126-225941Z-71419-000000`, `20261126-225944Z-71647-000000`, `20261126-225947Z-71815-000000`, `20261126-225951Z-72020-000000`, `20261126-225955Z-72348-000000`, `20261126-225959Z-72594-000000`, `20261126-230002Z-72847-000000`, `20261126-230005Z-73046-000000`, `20261126-230009Z-73286-000000`, `20261126-230013Z-73582-000000`, `20261126-230018Z-73897-000000`, `20261126-230021Z-74196-000000`, `20261126-230030Z-74645-000000`.
  Superseded, run at head a85c81f6 before the first review's fixes: `20261126-202247Z-22173-000000`, `20261126-202254Z-23076-000000`, `20261126-202257Z-23653-000000`, `20261126-202301Z-24114-000000`, `20261126-202304Z-24556-000000`, `20261126-202307Z-25144-000000`, `20261126-202311Z-25612-000000`, `20261126-202316Z-26240-000000`, `20261126-202321Z-26844-000000`, `20261126-202324Z-27331-000000`, `20261126-202328Z-27834-000000`, `20261126-202332Z-28437-000000`, `20261126-202336Z-29058-000000`, `20261126-202341Z-29693-000000`, `20261126-202350Z-31051-000000`, `20261126-202357Z-31851-000000`.
  Superseded, run at head 0656bc33 with the change uncommitted in the tree: `20261126-171312Z-55543-000000`, `20261126-171316Z-57454-000000`, `20261126-171319Z-58262-000000`, `20261126-171322Z-58398-000000`, `20261126-171325Z-58575-000000`, `20261126-171328Z-58888-000000`, `20261126-171331Z-59025-000000`, `20261126-171335Z-59175-000000`, `20261126-171339Z-59448-000000`, `20261126-171342Z-59623-000000`, `20261126-171346Z-59872-000000`, `20261126-171349Z-60133-000000`, `20261126-171353Z-60330-000000`, `20261126-171357Z-60566-000000`, `20261126-171401Z-60748-000000`, `20261126-171405Z-60962-000000`.
  Not observed by that change: the check's first live read on a real relay; a relay
  has the check only once it is redeployed from a build that carries it. Whether anything reads
  those lines is the deployment's (the README's reading contract).
- Whether a relay started with an empty certificate cache does order at once, as the source reads
  above. Not measured.
- Whether a rolled-back relay renews from a cache the new client wrote. Not measured.
