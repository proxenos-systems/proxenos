# owed/release-readiness/t9/108 — A relay client can outlive agora's relay: `run`'s start-up error, and the relay library's spawn error and shutdown

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** After 1.0.
> **Filed:** 2026-11-29 — join-r2b, from #867's second outside round (the hosted path's fix, 3ca9bcf6), on the operator's ruling rr-867-owed-106-108-1; number assigned by the orchestrator; widened 2026-11-30 from #867's third outside round, on the operator's answer rr-867-outside3-1

## The gap

`run`, agora's single-mesh entry point (`crates/proxenos-agora/src/lib.rs`, as on main),
starts the relay half first (`lib.rs:174-186` at e33910e4) and then the coordinator half. The
coordinator's key load and its endpoint bind (`lib.rs:198-215`) return their errors with `?`. On
either error `run` returns while the relay it started is still serving: nothing shuts the relay
server down, and a client the relay admitted is not closed by that error.

The hosted entry point, `run_hosted`, had the same gap; #867's second outside round fixed it there
(3ca9bcf6; `lib.rs:558-561` at e33910e4: the bind's error arm shuts the relay down before it
returns, pinned by `run_hosted_shuts_the_relay_down_when_the_coordinator_bind_fails`). `run` was
left as main has it: the round's finding named the hosted path only.

This item is a reading of the code. Nothing in it was measured.

## The relay library's shutdown and spawn error (added from #867's third outside round)

#867's third outside round found two more ways a relay client can outlive the relay. Both are
inside iroh-relay 1.5.0, and both reach `run_hosted` as well as `run`.

1. **The shutdown is not a drain.** A client's HTTP upgrade runs in a detached task (iroh-relay
   1.5.0 `server/http_server.rs:632`), and the task registers the client
   (`server/http_server.rs:928`) when the upgrade completes. `Clients::shutdown`
   (`server/clients.rs:62-66`) takes its list of keys once, so a client that registers after
   that list is taken is not shut down. Every place agora awaits the relay's shutdown has this
   window: `run`'s end (`lib.rs:316`), `run_hosted`'s coordinator-bind error arm (`lib.rs:562`)
   and `run_hosted`'s end (`lib.rs:676`).
2. **The spawn's error does not drain.** `Server::spawn` starts serving HTTPS
   (`server.rs:831`) before it spawns the QUIC address-discovery server (`server.rs:843-852`).
   If that spawn fails, its `?` returns the error and drops the HTTP server; the supervisor's
   clean-up (`server.rs:1003-1005`) calls the HTTP server's shutdown without awaiting it. A
   client admitted in that window is not drained. Agora's own `relay_service().expect` stays
   sound: it runs only after a successful spawn.

Once agora's stop has begun, a second terminate signal, like a second interrupt, does nothing: the
async runtime's signal handlers stay installed for the life of the process (tokio 1.53.3,
`src/signal/unix.rs` 383-384 and `src/signal/ctrl_c.rs` 21-31). So a stop the relay's shutdown
holds ends only when the process is killed. The relay step of agora's stop has no bound of agora's
own: it ends on the relay library's timers. On Unix, a stop signal (an interrupt or a terminate)
sent while agora is still starting, once its listeners are registered (before anything binds, in
both modes), is held until start-up ends and the loop takes it; so if start-up stalls, the signal
appears to do nothing, and only a kill ends the process. The same holds once agora runs: a SIGHUP
re-read (and, in the hosted mode, a SIGUSR1 re-read) reads its file inside the loop, so a stop
signal sent while that read stalls is held until the read returns. Before #867's second security
review a terminate signal ended such a process at once; since it, the signal waits for the read
(#867's fifth outside review).

Reach: a relay operator's failure or an ordinary stop (a coordinator bind error; the
address-discovery port in use with TLS on), plus a client's timing. Only a caller that keeps its
runtime after `run` or `run_hosted` returns is exposed: agora's binary, the only caller in the
repo (`crates/proxenos-agora/src/main.rs:27`), exits its process when `run` returns.

The operator chose a stated limit, in `run_hosted`'s comment on the bind's error arm
(`lib.rs`, at #867's comment-only commit), over binding the coordinator before the relay
spawns. That reorder would have covered only the bind-error case, and its effect on the
coordinator's first relay connection was read, not measured.

This section is a reading of the code. Nothing in it was measured.

## What closing it takes

As of #1001 (2026-12-21), points 1 and 2 are done, and this item stays Owed for points 3 and 4, which are inside iroh-relay.

- Point 1: `run` loads the coordinator's key before the relay starts, and a failed bind shuts the relay down before `run` returns (`stopped_by`, `crates/proxenos-agora/src/relay.rs`).
- Point 2, the pins, each proved at 427e78fdd52fdabbc2e1964fbba0064cda2a1a74: `a_missing_coordinator_key_ends_run_before_the_relay_binds` (20261222-045613Z-97319-000000) and `a_failed_start_ends_the_relays_clients` (20261222-045549Z-86230-000000), both MET, 1 run, 1 failed. The second runs `stopped_by` against a real relay with a connected client. That `run` calls it when the bind fails is not tested.

The first section, "The gap", describes `run` as it was before #1001.

1. `run` shuts its relay down before it returns any error after the relay has started, the key
   load's included.
2. A pin that fails when the shutdown is removed, as `run_hosted`'s does.
3. The relay's shutdown leaves no client registered, on every path that awaits it: iroh-relay
   drains (a release that does, or an upstream change), or agora closes any client registered
   after the shutdown began. A pin that fails without the fix: a client whose upgrade is held
   until the shutdown has begun ends with the relay.
4. A failed relay spawn leaves no client admitted: iroh-relay serves nothing until every
   server in it has started, or awaits the HTTP server's shutdown on the error. A pin, if the
   fix is agora's; otherwise the iroh-relay version that carries it is named here.
