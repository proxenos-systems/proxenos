// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// gortyn/3.3 P3-32a — the G1 rig's IN-GUEST held-connection holder for the
// VM tiers. On a VM the sandbox's agent socket has no host-side path (the
// guest relay bridges /run/proxenos/agent.sock to vsock 52007), so the
// "existing agent connection" the revocation criterion needs must be held
// from INSIDE the guest. `exec_in` has no stdin and returns at exit, so
// this process is started detached and rendezvous with the rig over the
// writable workspace share: it records the reply kinds of an identities
// request and a sign request (12, 14), publishes `ready`, waits for `go`
// (the rig revokes the presence capability in between), sends the SAME
// sign bytes again, records the reply kind (5 = FAILURE) and whether the
// broker then closed the connection (EOF), and publishes `result.json`.
//
// Every file is published by write-to-temp + rename so the rig never reads
// a partial file across the share. The happens-before is pinned by the
// recorded kinds, not by timing: a 14 before `ready` and a 5 after `go` on
// ONE connection is the per-request revocation.
//
// Usage: node g1_holder.js <dir> <g3-samples>
//   <dir>          the rendezvous directory on the share (holds sign.bin;
//                  receives ready, go, result.json)
//   <g3-samples>   optional: N extra timed SSHSIG round trips BEFORE `ready`
//                  (an OBSERVATION of the vsock hop, never a criterion; 0 = off)
"use strict";
const fs = require("node:fs");
const net = require("node:net");
const path = require("node:path");

const dir = process.argv[2];
const g3Samples = Number(process.argv[3] || "0");
const SOCKET = "/run/proxenos/agent.sock";
const SSH_AGENTC_REQUEST_IDENTITIES = 11;
const GO_TIMEOUT_MS = 120_000;
const REPLY_TIMEOUT_MS = 30_000;
// Shorter than the rig's wait for result.json (30 s): a broker that serves
// the post-revoke sign never closes the connection, and the rig must then
// see `sign_kind_after: 14, eof: false` and fail on the KIND, not time out.
const EOF_TIMEOUT_MS = 10_000;

const result = {
  socket: SOCKET,
  identities_kind: null,
  sign_kind_before: null,
  sign_kind_after: null,
  eof: false,
  g3_observation: null,
  error: null,
};

// One dated line into holder.log after each step, which a failure prints: the
// last one names the last step that ended. The sync is for the Firecracker
// share (9p, `cache=mmap`): without it a line stays in the guest's page cache
// for a second or more, and a guest that stands still never sends it. The host
// then syncs its own disk, which the holder waits for: each line says what the
// sync before it took, so that a slow disk is not read as a slow guest. A sync
// that fails must not end the holder.
let lastSync = "";
function step(name) {
  console.error(`${new Date().toISOString()} ${name}${lastSync}`);
  const started = process.hrtime.bigint();
  let failed = "";
  try { fs.fsyncSync(2); } catch (e) { failed = `, failed: ${e.code}`; }
  const ms = Number(process.hrtime.bigint() - started) / 1e6;
  lastSync = ` (sync before: ${ms.toFixed(1)} ms${failed})`;
}

function publish(name, bytes) {
  const tmp = path.join(dir, `.${name}.tmp`);
  fs.writeFileSync(tmp, bytes);
  fs.renameSync(tmp, path.join(dir, name));
}

function finish(code) {
  publish("result.json", JSON.stringify(result, null, 2) + "\n");
  process.exit(code);
}

// A raw ssh-agent-protocol client: 4-byte big-endian length + payload; the
// payload's first byte is the message kind.
class AgentClient {
  constructor(sock) {
    this.sock = sock;
    this.buf = Buffer.alloc(0);
    this.waiters = [];
    this.ended = false;
    this.endWaiters = [];
    sock.on("data", (chunk) => {
      this.buf = Buffer.concat([this.buf, chunk]);
      this.drain();
    });
    sock.on("end", () => this.markEnded());
    sock.on("close", () => this.markEnded());
    sock.on("error", () => this.markEnded());
  }
  markEnded() {
    this.ended = true;
    for (const w of this.endWaiters.splice(0)) w();
    for (const w of this.waiters.splice(0)) w.reject(new Error("the agent socket closed before a reply"));
  }
  drain() {
    while (this.waiters.length > 0 && this.buf.length >= 4) {
      const len = this.buf.readUInt32BE(0);
      if (this.buf.length < 4 + len) return;
      const payload = this.buf.subarray(4, 4 + len);
      this.buf = this.buf.subarray(4 + len);
      this.waiters.shift().resolve(payload[0]);
    }
  }
  exchange(frame) {
    return new Promise((resolve, reject) => {
      if (this.ended) return reject(new Error("the agent socket is closed"));
      const timer = setTimeout(() => reject(new Error("agent reply timeout")), REPLY_TIMEOUT_MS);
      this.waiters.push({
        resolve: (kind) => { clearTimeout(timer); resolve(kind); },
        reject: (e) => { clearTimeout(timer); reject(e); },
      });
      this.sock.write(frame);
      this.drain();
    });
  }
  eof(timeoutMs) {
    return new Promise((resolve) => {
      if (this.ended) return resolve(true);
      const timer = setTimeout(() => resolve(false), timeoutMs);
      this.endWaiters.push(() => { clearTimeout(timer); resolve(true); });
    });
  }
}

function connect() {
  return new Promise((resolve, reject) => {
    const sock = net.connect(SOCKET);
    sock.once("connect", () => resolve(new AgentClient(sock)));
    sock.once("error", reject);
  });
}

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitFor(name, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  const p = path.join(dir, name);
  while (Date.now() < deadline) {
    if (fs.existsSync(p)) return true;
    await sleep(100);
  }
  return false;
}

(async () => {
  step("node runs");
  const sign = fs.readFileSync(path.join(dir, "sign.bin"));
  step("the shared folder answered");
  const identities = Buffer.from([0, 0, 0, 1, SSH_AGENTC_REQUEST_IDENTITIES]);
  const client = await connect();
  step("connected to the relay");

  // The positive controls on the held connection.
  result.identities_kind = await client.exchange(identities);
  step("identities answered");
  result.sign_kind_before = await client.exchange(sign);
  step("signed");

  // The optional observation: the same sign N more times, timed in-guest
  // (request write → reply read across the relay + vsock + the broker).
  if (g3Samples > 0) {
    const samples = [];
    for (let i = 0; i < g3Samples; i++) {
      const started = process.hrtime.bigint();
      const kind = await client.exchange(sign);
      const us = Number(process.hrtime.bigint() - started) / 1000;
      if (kind !== 14) {
        result.error = `g3 sample ${i}: kind ${kind} (a refusal is not a latency sample)`;
        return finish(2);
      }
      samples.push(us);
    }
    const sorted = [...samples].sort((a, b) => a - b);
    const rank = (q) => sorted[Math.max(0, Math.ceil(q * sorted.length) - 1)];
    result.g3_observation = {
      n: g3Samples,
      samples_us: samples,
      p50_us: rank(0.5),
      p95_us: rank(0.95),
      max_us: sorted[sorted.length - 1],
      note: "in-guest timing through the guest relay + the vsock hop + the broker; an observation, not a criterion",
    };
    step("timed signatures done");
  }

  publish("ready", "");
  step("ready");
  if (!(await waitFor("go", GO_TIMEOUT_MS))) {
    result.error = "timed out waiting for go";
    return finish(3);
  }
  step("go arrived");

  // The same bytes after the revoke: FAILURE, then the broker drops us.
  result.sign_kind_after = await client.exchange(sign);
  step("the second sign answered");
  result.eof = await client.eof(EOF_TIMEOUT_MS);
  finish(0);
})().catch((e) => {
  result.error = String(e && e.stack ? e.stack : e);
  finish(1);
});
