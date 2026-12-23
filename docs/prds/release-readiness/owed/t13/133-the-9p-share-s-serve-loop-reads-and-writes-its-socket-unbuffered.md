# owed/release-readiness/t13/133 — The 9p share's serve loop reads and writes its socket unbuffered

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from frigg-upgrade's diagnosis of 2026-12-08; number assigned by the orchestrator

## The gap

`crates/proxenos-sandbox/src/backend/fc_shares.rs` serves each 9p connection by passing the raw
`&UnixStream` to `handle_message` as both its reader and its writer, with no buffering on either
side. Each 9p request and reply therefore takes several small socket syscalls.

To measure, not yet measured: a Twrite and its Rwrite cost about 8–9 `read(2)` and 4 `write(2)`;
a Tread and its Rread cost about 6 and 5.

A separate fact: the vendored p9 server's `MAX_MESSAGE_SIZE` is 64 KiB + 24
(`third_party/p9/src/server/mod.rs`), and `Tversion` clamps the guest's requested 1 MiB `msize` to
it. So a large file moves in 64 KiB RPCs.

## Bounds

In an A/B on the nested hlin guest (n=5 per arm; diagnosis on 2026-12-08, hypothesis-grade),
buffering the transport moved S8's old whole-`node` copy by about 8%: medians 25.8 s and 23.5 s,
ranges overlapping. So buffering is not what made S8 fail (owed/release-readiness/t13/129). Its
effect on bare metal is not measured.

Related: owed/release-readiness/t13/132 (large binaries on the share under nesting).

## Candidate fix

Wrap the stream in a `BufReader` and a `BufWriter` sized to the negotiated `msize`, flushing the
writer after each reply. This is product code in the 9p plane's per-connection thread.
