#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-56 — the FALLBACK held upstream, used only if a `-c` key
// behind hold-askpass.sh does not block a headless `ssh-agent -D` on the
// leg's OS (OQ2 / H2 — the `hold-agent.sh --self-test` answer decides). It
// is a Unix-domain relay in FRONT of the stock ssh-agent: it forwards every
// frame transparently EXCEPT the first `SSH_AGENTC_SIGN_REQUEST` (type 13),
// which it PARKS — stamping `entered.stamp` (the request is genuinely in
// flight) and blocking until the leg writes the fifo — then forwards, and
// relays the agent's response, after which it is a pure pass-through.
//
// The ssh-agent wire framing is `[u32be length][u8 type][payload]`
// (`PROTOCOL.agent`); this parses only enough to find the type byte of each
// client→agent frame. It never inspects a key blob: the leg holds exactly
// one confirm key on this dedicated agent, so the first sign request IS the
// leg's.
//
//   hold-proxy.mjs --listen SOCK --upstream SOCK --hold-dir DIR
//   hold-proxy.mjs --self-test
//
// The driver reads `<hold-dir>/entered.stamp` and writes `<hold-dir>/
// release.fifo` exactly as with hold-askpass.sh, so g6-fleet.mjs is unchanged.

import assert from "node:assert/strict";
import net from "node:net";
import { createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, requireOptions } from "../gortyn-m24/common.mjs";

const NAME = "hold-proxy";
const SSH_AGENTC_SIGN_REQUEST = 13;

function nowIso() { return new Date().toISOString(); }

/// A stateful framer over the client→agent byte stream. `push(chunk)`
/// returns the list of `{ type, frame }` fully-received frames (each `frame`
/// the complete `[len][type][payload]` bytes to forward), keeping any
/// partial tail buffered. The agent→client direction is never parsed.
export function makeFramer() {
  let buf = Buffer.alloc(0);
  return function push(chunk) {
    buf = Buffer.concat([buf, chunk]);
    const out = [];
    for (;;) {
      if (buf.length < 4) break;
      const len = buf.readUInt32BE(0);
      if (buf.length < 4 + len) break;
      const frame = buf.subarray(0, 4 + len);
      const type = len >= 1 ? frame[4] : -1;
      out.push({ type, frame: Buffer.from(frame) });
      buf = buf.subarray(4 + len);
    }
    return out;
  };
}

function ensureFifo(path) {
  if (existsSync(path)) return;
  // `mkfifo(1)` is portable; node has no fs.mkfifo in stable.
  execFileSync("mkfifo", [path]);
}

/// Block until the fifo receives a write (a byte read is enough).
function waitFifo(path) {
  return new Promise((resolve, reject) => {
    const s = createReadStream(path);
    let done = false;
    const finish = (err) => { if (done) return; done = true; s.destroy(); err ? reject(err) : resolve(); };
    s.on("data", () => finish());
    s.on("end", () => finish());
    s.on("error", finish);
  });
}

export function serve(cfg, { onEntered } = {}) {
  ensureFifo(join(cfg.holdDir, "release.fifo"));
  let held = false; // one hold for the whole proxy lifetime.
  const server = net.createServer((client) => {
    const upstream = net.connect(cfg.upstream);
    const framer = makeFramer();
    let queue = Promise.resolve();
    upstream.on("data", (d) => client.write(d));
    upstream.on("error", () => client.destroy());
    upstream.on("close", () => client.end());
    client.on("data", (chunk) => {
      const frames = framer(chunk);
      for (const { type, frame } of frames) {
        queue = queue.then(async () => {
          if (type === SSH_AGENTC_SIGN_REQUEST && !held) {
            held = true;
            writeFileSync(join(cfg.holdDir, "entered.stamp"), `${nowIso()}\n`);
            writeFileSync(join(cfg.holdDir, "prompt.txt"), "hold-proxy: parking the first sign request\n");
            onEntered?.();
            await waitFifo(join(cfg.holdDir, "release.fifo"));
            writeFileSync(join(cfg.holdDir, "released.stamp"), `${nowIso()}\n`);
          }
          upstream.write(frame);
        });
      }
    });
    client.on("error", () => upstream.destroy());
    client.on("close", () => upstream.end());
  });
  server.listen(cfg.listen);
  return server;
}

function parseConfig(argv) {
  const o = parseOptions(argv, {});
  requireOptions(o, ["listen", "upstream", "hold-dir"], []);
  return { listen: o.listen, upstream: o.upstream, holdDir: o["hold-dir"] };
}

// --- self-test ---------------------------------------------------------------

function frame(type, payload = Buffer.alloc(0)) {
  const body = Buffer.concat([Buffer.from([type]), payload]);
  const out = Buffer.alloc(4 + body.length);
  out.writeUInt32BE(body.length, 0);
  body.copy(out, 4);
  return out;
}

async function selfTest() {
  let checks = 0;

  // The framer splits a concatenated, then a split, frame stream correctly.
  {
    const f = makeFramer();
    const two = Buffer.concat([frame(11), frame(13, Buffer.from("blob"))]);
    const got = f(two);
    assert.equal(got.length, 2); checks++;
    assert.equal(got[0].type, 11); checks++;
    assert.equal(got[1].type, 13); checks++;
    // A frame split across two chunks is buffered until complete.
    const whole = frame(13, Buffer.from("xy"));
    assert.equal(f(whole.subarray(0, 3)).length, 0); checks++;
    const rest = f(whole.subarray(3));
    assert.equal(rest.length, 1); checks++;
    assert.equal(rest[0].type, 13); checks++;
  }

  // End-to-end: a fake upstream echoes a canned reply; the proxy parks the
  // first sign request until the fifo is written.
  if (typeof net.createServer === "function") {
    const root = mkdtempSync(join(tmpdir(), "hold-proxy-"));
    const holdDir = join(root, "hd"); mkdirSync(holdDir);
    const upstreamSock = join(root, "up.sock");
    const listenSock = join(root, "front.sock");
    const REPLY = frame(14, Buffer.from("SIGNATURE"));
    const upstream = net.createServer((c) => { c.on("data", () => c.write(REPLY)); });
    await new Promise((r) => upstream.listen(upstreamSock, r));
    const proxy = serve({ listen: listenSock, upstream: upstreamSock, holdDir });
    await new Promise((r) => proxy.on("listening", r));

    const client = net.connect(listenSock);
    let reply = Buffer.alloc(0);
    client.on("data", (d) => { reply = Buffer.concat([reply, d]); });
    await new Promise((r) => client.on("connect", r));
    client.write(frame(SSH_AGENTC_SIGN_REQUEST, Buffer.from("keyblob+data")));

    // Wait for entered.stamp; the reply must NOT have arrived yet.
    for (let i = 0; i < 100 && !existsSync(join(holdDir, "entered.stamp")); i++) await new Promise((r) => setTimeout(r, 20));
    assert(existsSync(join(holdDir, "entered.stamp")), "the sign request was parked (entered.stamp)"); checks++;
    await new Promise((r) => setTimeout(r, 100));
    assert.equal(reply.length, 0, "no reply before release"); checks++;

    // Release and confirm the reply flows.
    writeFileSync(join(holdDir, "release.fifo"), "go\n");
    for (let i = 0; i < 100 && reply.length === 0; i++) await new Promise((r) => setTimeout(r, 20));
    assert(reply.equals(REPLY), "the upstream reply flowed after release"); checks++;
    assert(existsSync(join(holdDir, "released.stamp"))); checks++;

    client.destroy(); proxy.close(); upstream.close();
    await new Promise((r) => setTimeout(r, 50));
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) {
    selfTest().catch((e) => { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); });
  } else {
    const cfg = parseConfig(process.argv.slice(2));
    serve(cfg);
    process.stderr.write(`${NAME}: relaying ${cfg.listen} → ${cfg.upstream}, parking the first sign request (hold dir ${cfg.holdDir})\n`);
  }
}

