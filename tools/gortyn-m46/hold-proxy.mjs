#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-56 — the FALLBACK held upstream, used only if a `-c` key
// behind hold-askpass.sh does not block a headless `ssh-agent -D` on the
// leg's OS (H2 — `hold-agent.sh --self-test` on K decides). It is a
// Unix-domain relay in FRONT of the stock ssh-agent, K's `ssh_agent_socket`
// for the whole collection: it forwards every frame transparently EXCEPT an
// `SSH_AGENTC_SIGN_REQUEST` (type 13) for the ONE leg key (`--key-pub`)
// while the hold is ARMED (`<hold-dir>/release.fifo` exists — `hold-agent.sh
// arm` creates it). That request it PARKS — recording its own pid and a
// prompt naming the key's fingerprint, then stamping `entered.stamp` (the
// request is genuinely in flight) — until the leg writes the fifo; then it
// forwards the request, relays the agent's answer, and DISARMS (unlinks the
// fifo). Every other key, and the leg key while disarmed, passes untouched —
// so window 1's legs sign through it unchanged.
//
// The ssh-agent wire framing is `[u32be length][u8 type][payload]`
// (`PROTOCOL.agent`); a sign request's payload is `string key_blob, string
// data, uint32 flags`. This parses only the type byte and the key blob.
//
//   hold-proxy.mjs --listen SOCK --upstream SOCK --hold-dir DIR --key-pub FILE
//   hold-proxy.mjs --self-test
//
// The hold driver reads `<hold-dir>/{entered.stamp,askpass.pid,prompt.txt}`
// and writes `<hold-dir>/release.fifo` exactly as with hold-askpass.sh, so
// `g6-fleet.mjs hold` is unchanged. Here the "askpass pid" is the proxy's
// own: the process whose liveness keeps the request parked.

import assert from "node:assert/strict";
import net from "node:net";
import { createHash } from "node:crypto";
import { createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";
import { join } from "node:path";

import { parseOptions, requireOptions } from "../gortyn-m24/common.mjs";
import { isMain } from "./m46-common.mjs";

const NAME = "hold-proxy";
const SSH_AGENTC_SIGN_REQUEST = 13;

function nowIso() { return new Date().toISOString(); }

/// The key blob of an OpenSSH public-key line (`<type> <base64> [comment]`).
export function keyBlobOf(pubLine) {
  const parts = pubLine.trim().split(/\s+/);
  assert(parts.length >= 2, "a public key line needs a type and a base64 blob");
  const blob = Buffer.from(parts[1], "base64");
  assert(blob.length > 0, "the public key blob is empty");
  return blob;
}

/// `SHA256:<base64, no padding>` — the fingerprint OpenSSH prints.
export function fingerprintOf(blob) {
  return `SHA256:${createHash("sha256").update(blob).digest("base64").replace(/=+$/, "")}`;
}

/// The key blob a SIGN_REQUEST frame names (`frame` = the whole
/// `[len][type][payload]`), or null for a malformed one.
export function signRequestKeyBlob(frame) {
  if (frame.length < 9 || frame[4] !== SSH_AGENTC_SIGN_REQUEST) return null;
  const bloblen = frame.readUInt32BE(5);
  if (9 + bloblen > frame.length) return null;
  return frame.subarray(9, 9 + bloblen);
}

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

export function serve(cfg) {
  const legBlob = keyBlobOf(readFileSync(cfg.keyPub, "utf8"));
  const legFp = fingerprintOf(legBlob);
  const fifo = join(cfg.holdDir, "release.fifo");
  const server = net.createServer((client) => {
    const upstream = net.connect(cfg.upstream);
    const framer = makeFramer();
    let queue = Promise.resolve();
    upstream.on("data", (d) => client.write(d));
    upstream.on("error", () => client.destroy());
    upstream.on("close", () => client.end());
    client.on("data", (chunk) => {
      for (const { type, frame } of framer(chunk)) {
        queue = queue.then(async () => {
          const blob = type === SSH_AGENTC_SIGN_REQUEST ? signRequestKeyBlob(frame) : null;
          if (blob != null && blob.equals(legBlob) && existsSync(fifo)) {
            writeFileSync(join(cfg.holdDir, "askpass.pid"), `${process.pid}\n`);
            writeFileSync(join(cfg.holdDir, "prompt.txt"), `hold-proxy: parking a sign request\nKey fingerprint ${legFp}.\n`);
            writeFileSync(join(cfg.holdDir, "entered.stamp.tmp"), `${nowIso()}\n`);
            renameSync(join(cfg.holdDir, "entered.stamp.tmp"), join(cfg.holdDir, "entered.stamp"));
            await waitFifo(fifo);
            writeFileSync(join(cfg.holdDir, "released.stamp"), `${nowIso()}\n`);
            try { unlinkSync(fifo); } catch { /* already gone */ }
            // The pid file names THIS long-lived relay, whose liveness says
            // nothing once the hold is over: left behind, it would read as a
            // still-parked hold and refuse every later arm.
            try { unlinkSync(join(cfg.holdDir, "askpass.pid")); } catch { /* already gone */ }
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
  requireOptions(o, ["listen", "upstream", "hold-dir", "key-pub"], []);
  return { listen: o.listen, upstream: o.upstream, holdDir: o["hold-dir"], keyPub: o["key-pub"] };
}

// --- self-test ---------------------------------------------------------------

function frameOf(type, payload = Buffer.alloc(0)) {
  const body = Buffer.concat([Buffer.from([type]), payload]);
  const out = Buffer.alloc(4 + body.length);
  out.writeUInt32BE(body.length, 0);
  body.copy(out, 4);
  return out;
}
function sshString(b) { const len = Buffer.alloc(4); len.writeUInt32BE(b.length, 0); return Buffer.concat([len, b]); }
function signRequest(blob) { return frameOf(SSH_AGENTC_SIGN_REQUEST, Buffer.concat([sshString(blob), sshString(Buffer.from("data")), Buffer.alloc(4)])); }

async function selfTest() {
  let checks = 0;

  // The framer splits a concatenated, then a split, frame stream correctly.
  {
    const f = makeFramer();
    const got = f(Buffer.concat([frameOf(11), frameOf(13, Buffer.from("blob"))]));
    assert.deepEqual(got.map((g) => g.type), [11, 13]); checks++;
    const whole = frameOf(13, Buffer.from("xy"));
    assert.equal(f(whole.subarray(0, 3)).length, 0); checks++;
    assert.equal(f(whole.subarray(3))[0].type, 13); checks++;
  }
  // The key blob and fingerprint readers.
  {
    const blob = Buffer.from("ssh-ed25519-blob-bytes");
    assert(signRequestKeyBlob(signRequest(blob)).equals(blob)); checks++;
    assert.equal(signRequestKeyBlob(frameOf(11)), null); checks++;
    assert.match(fingerprintOf(blob), /^SHA256:[A-Za-z0-9+/]{43}$/); checks++;
  }

  // End-to-end: a fake upstream answers every frame; the proxy parks ONLY
  // the leg key's sign, ONLY while armed, and disarms after the release.
  {
    const root = mkdtempSync(join(tmpdir(), "hold-proxy-"));
    const holdDir = join(root, "hd"); mkdirSync(holdDir);
    const legBlob = Buffer.from("LEG-KEY-BLOB");
    writeFileSync(join(root, "leg.pub"), `ssh-ed25519 ${legBlob.toString("base64")} leg\n`);
    const upstreamSock = join(root, "up.sock");
    const listenSock = join(root, "front.sock");
    const REPLY = frameOf(14, Buffer.from("SIGNATURE"));
    const upstream = net.createServer((c) => { c.on("data", () => c.write(REPLY)); });
    await new Promise((r) => upstream.listen(upstreamSock, r));
    const proxy = serve({ listen: listenSock, upstream: upstreamSock, holdDir, keyPub: join(root, "leg.pub") });
    await new Promise((r) => proxy.on("listening", r));
    const ask = async (frame) => {
      const client = net.connect(listenSock);
      let reply = Buffer.alloc(0);
      client.on("data", (d) => { reply = Buffer.concat([reply, d]); });
      await new Promise((r) => client.on("connect", r));
      client.write(frame);
      return { client, got: () => reply };
    };
    const settle = (ms) => new Promise((r) => setTimeout(r, ms));

    // Disarmed (no fifo): the leg key's sign passes.
    let a = await ask(signRequest(legBlob));
    await settle(80);
    assert(a.got().equals(REPLY), "a disarmed hold parks nothing"); checks++;
    a.client.destroy();
    // Armed: another key's sign passes; the leg key's parks until released.
    execFileSync("mkfifo", [join(holdDir, "release.fifo")]);
    a = await ask(signRequest(Buffer.from("OTHER-KEY")));
    await settle(80);
    assert(a.got().equals(REPLY), "an armed hold still passes other keys"); checks++;
    a.client.destroy();
    a = await ask(signRequest(legBlob));
    for (let i = 0; i < 100 && !existsSync(join(holdDir, "entered.stamp")); i++) await settle(20);
    assert(existsSync(join(holdDir, "entered.stamp")), "the leg sign was parked (entered.stamp)"); checks++;
    assert.equal(readFileSync(join(holdDir, "askpass.pid"), "utf8").trim(), String(process.pid)); checks++;
    assert(readFileSync(join(holdDir, "prompt.txt"), "utf8").includes(fingerprintOf(legBlob)), "the prompt names the held key"); checks++;
    await settle(80);
    assert.equal(a.got().length, 0, "no reply before release"); checks++;
    writeFileSync(join(holdDir, "release.fifo"), "go\n");
    for (let i = 0; i < 100 && a.got().length === 0; i++) await settle(20);
    assert(a.got().equals(REPLY), "the upstream reply flowed after release"); checks++;
    await settle(50);
    assert(!existsSync(join(holdDir, "release.fifo")), "the hold disarmed itself after the release"); checks++;
    assert(!existsSync(join(holdDir, "askpass.pid")), "the relay's own pid is not left to read as a parked hold"); checks++;
    a.client.destroy();
    proxy.close(); upstream.close();
    await settle(50);
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) {
    selfTest().catch((e) => { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); });
  } else {
    try {
      const cfg = parseConfig(process.argv.slice(2));
      serve(cfg);
      process.stderr.write(`${NAME}: relaying ${cfg.listen} → ${cfg.upstream}; parks a sign for ${fingerprintOf(keyBlobOf(readFileSync(cfg.keyPub, "utf8")))} while ${cfg.holdDir}/release.fifo exists\n`);
    } catch (e) { process.stderr.write(`${NAME}: ${e.message}\n`); process.exitCode = 2; }
  }
}
