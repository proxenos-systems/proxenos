#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// pipe-relay.mjs — an ssh ProxyCommand wrapper for G6 that timestamps the
// SERVER's side of the transport. While an ssh client waits on its agent for
// a signature it reads nothing from the server, so the client alone can only
// say whether the server was gone by the time the hold ended; this relay
// records when the server actually spoke and when it closed.
//
//   ssh -o ProxyCommand='node pipe-relay.mjs <log> nc %h %p' …
//   ssh -o ProxyCommand='node pipe-relay.mjs <log> <the host's own ProxyCommand…>' …

import { appendFileSync } from "node:fs";
import { spawn } from "node:child_process";

const [log, cmd, ...args] = process.argv.slice(2);
const opened = Date.now();
let lastServerByte = null;
let serverBytes = 0;
const rec = (o) => appendFileSync(log, JSON.stringify({ epoch_ms: Date.now(), since_open_ms: Date.now() - opened, ...o }) + "\n");

const child = spawn(cmd, args, { stdio: ["pipe", "pipe", "inherit"] });
rec({ event: "relay_open", cmd: [cmd, ...args].join(" ") });
// Every chunk, both ways: a server that answers the client's NEXT auth
// request after a hold was alive at the hold's end; ssh's own "Permission
// denied" after the last refused key is printed client-side and proves nothing.
process.stdin.on("data", (d) => {
  rec({ event: "client_data", bytes: d.length });
  child.stdin.write(d);
});
process.stdin.on("end", () => child.stdin.end());
child.stdout.on("data", (d) => {
  serverBytes += d.length;
  lastServerByte = Date.now();
  rec({ event: "server_data", bytes: d.length });
  process.stdout.write(d);
});
child.stdout.on("end", () => rec({ event: "server_eof", server_bytes: serverBytes, last_server_byte_ms: lastServerByte ? lastServerByte - opened : null }));
process.stdin.on("end", () => rec({ event: "client_eof" }));
child.on("exit", (code, signal) => {
  rec({ event: "relay_exit", code, signal });
  process.exit(0);
});
