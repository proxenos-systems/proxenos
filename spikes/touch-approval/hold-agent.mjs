#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// hold-agent.mjs — an ssh-agent for the gortyn/6.0 spike's G6 and G7. Plain
// node (the guests carry node 24; the host runs node or bun), no deps.
//
// G6 (hold tolerance): proxy to a real agent, but HOLD every sign request for
// N seconds before forwarding it, so a server's patience with an in-flight
// `userauth` sign is measured, not guessed. Every step is logged with its
// wall-clock time, including the client closing while the sign is held.
//
// G7 (the failure line): list keys under a REWRITTEN comment and refuse every
// sign, so the client prints the line an agent reads when approval is refused.
// With no upstream it serves the public keys in HOLD_AGENT_PUBKEYS alone — a
// public key is all a server needs to answer PK_OK, and all the client needs
// to print the comment; no private key is ever inside a guest.
//
//   HOLD_AGENT_LISTEN     unix socket to serve (required)
//   HOLD_AGENT_UPSTREAM   the real agent to proxy to (proxy mode)
//   HOLD_AGENT_PUBKEYS    an authorized_keys-format file (static mode)
//   HOLD_AGENT_ONLY_FP    list only the key with this SHA256: fingerprint
//   HOLD_AGENT_COMMENT    rewrite each listed comment to "<fp> <this>"
//   HOLD_AGENT_HOLD_SECS  hold each sign this long first (default 0)
//   HOLD_AGENT_REFUSE     1 → answer SSH_AGENT_FAILURE to every sign
//   HOLD_AGENT_LOG        JSONL log path (default stderr)

import { createHash } from "node:crypto";
import { appendFileSync, existsSync, readFileSync, unlinkSync } from "node:fs";
import net from "node:net";

const env = process.env;
const LISTEN = env.HOLD_AGENT_LISTEN;
const UPSTREAM = env.HOLD_AGENT_UPSTREAM;
const HOLD_MS = Number(env.HOLD_AGENT_HOLD_SECS ?? 0) * 1000;
const REFUSE = env.HOLD_AGENT_REFUSE === "1";
const COMMENT = env.HOLD_AGENT_COMMENT;
const ONLY_FP = env.HOLD_AGENT_ONLY_FP;
if (!LISTEN || (!UPSTREAM && !env.HOLD_AGENT_PUBKEYS)) {
  console.error("hold-agent: HOLD_AGENT_LISTEN and one of HOLD_AGENT_UPSTREAM / HOLD_AGENT_PUBKEYS are required");
  process.exit(64);
}

const FAILURE = 5, REQUEST_IDENTITIES = 11, IDENTITIES_ANSWER = 12, SIGN_REQUEST = 13;

function log(rec) {
  const line = JSON.stringify({ t: new Date().toISOString(), epoch_ms: Date.now(), ...rec }) + "\n";
  if (env.HOLD_AGENT_LOG) appendFileSync(env.HOLD_AGENT_LOG, line);
  else process.stderr.write(line);
}

const fp = (blob) => "SHA256:" + createHash("sha256").update(blob).digest("base64").replace(/=+$/, "");
const u32 = (n) => {
  const b = Buffer.alloc(4);
  b.writeUInt32BE(n);
  return b;
};
const sshString = (b) => Buffer.concat([u32(b.length), b]);
const frame = (type, payload = Buffer.alloc(0)) => Buffer.concat([u32(payload.length + 1), Buffer.from([type]), payload]);

function readStr(buf, off) {
  const n = buf.readUInt32BE(off);
  return [buf.subarray(off + 4, off + 4 + n), off + 4 + n];
}

/** Decode an IDENTITIES_ANSWER payload into [{blob, comment}]. */
function decodeIdentities(p) {
  const n = p.readUInt32BE(0);
  let off = 4;
  const keys = [];
  for (let i = 0; i < n; i++) {
    let blob, comment;
    [blob, off] = readStr(p, off);
    [comment, off] = readStr(p, off);
    keys.push({ blob, comment: comment.toString("utf8") });
  }
  return keys;
}

function encodeIdentities(keys) {
  return frame(
    IDENTITIES_ANSWER,
    Buffer.concat([u32(keys.length), ...keys.flatMap((k) => [sshString(k.blob), sshString(Buffer.from(k.comment, "utf8"))])]),
  );
}

function rewrite(keys) {
  return keys
    .filter((k) => !ONLY_FP || fp(k.blob) === ONLY_FP)
    .map((k) => (COMMENT === undefined ? k : { blob: k.blob, comment: `${fp(k.blob)} ${COMMENT}` }));
}

const staticKeys = env.HOLD_AGENT_PUBKEYS
  ? readFileSync(env.HOLD_AGENT_PUBKEYS, "utf8")
      .split("\n")
      .filter((l) => l.trim() && !l.startsWith("#"))
      .map((l) => {
        const [, b64, ...c] = l.trim().split(/\s+/);
        return { blob: Buffer.from(b64, "base64"), comment: c.join(" ") };
      })
  : null;

/** Split a byte stream into agent frames. */
class Frames {
  constructor(sock) {
    this.buf = Buffer.alloc(0);
    this.waiters = [];
    this.queue = [];
    this.closed = false;
    sock.on("data", (d) => {
      this.buf = Buffer.concat([this.buf, d]);
      while (this.buf.length >= 4 && this.buf.length >= 4 + this.buf.readUInt32BE(0)) {
        const n = this.buf.readUInt32BE(0);
        const f = { type: this.buf[4], payload: this.buf.subarray(5, 4 + n) };
        this.buf = this.buf.subarray(4 + n);
        const w = this.waiters.shift();
        if (w) w(f);
        else this.queue.push(f);
      }
    });
    const end = () => {
      this.closed = true;
      for (const w of this.waiters.splice(0)) w(null);
    };
    sock.on("end", end);
    sock.on("close", end);
    sock.on("error", end);
  }
  next() {
    if (this.queue.length) return Promise.resolve(this.queue.shift());
    if (this.closed) return Promise.resolve(null);
    return new Promise((r) => this.waiters.push(r));
  }
}

let conns = 0;
const server = net.createServer(async (client) => {
  const conn = ++conns;
  const opened = Date.now();
  let clientClosedAt = null;
  client.on("close", () => {
    clientClosedAt = Date.now();
    log({ conn, event: "client_closed", after_ms: clientClosedAt - opened });
  });
  client.on("error", () => {});
  log({ conn, event: "client_open" });
  let upstream = null, upFrames = null;
  if (UPSTREAM) {
    upstream = net.createConnection(UPSTREAM);
    upstream.on("error", (e) => log({ conn, event: "upstream_error", error: String(e) }));
    upFrames = new Frames(upstream);
  }
  const relay = async (f) => {
    upstream.write(frame(f.type, f.payload));
    return upFrames.next();
  };
  const frames = new Frames(client);
  for (;;) {
    const f = await frames.next();
    if (!f) break;
    if (f.type === REQUEST_IDENTITIES) {
      const keys = staticKeys ?? decodeIdentities((await relay(f)).payload);
      const listed = rewrite(keys);
      log({ conn, event: "identities", listed: listed.map((k) => ({ fp: fp(k.blob), comment: k.comment })) });
      client.write(encodeIdentities(listed));
    } else if (f.type === SIGN_REQUEST) {
      const [blob, off] = readStr(f.payload, 0);
      const [data, off2] = readStr(f.payload, off);
      const flags = f.payload.readUInt32BE(off2);
      const kind = data[0] === 0x53 && data.subarray(0, 6).toString() === "SSHSIG" ? "sshsig" : "userauth?";
      const received = Date.now();
      log({ conn, event: "sign_received", fp: fp(blob), flags, kind, hold_ms: HOLD_MS });
      if (HOLD_MS) await new Promise((r) => setTimeout(r, HOLD_MS));
      const held = Date.now() - received;
      if (clientClosedAt) {
        log({ conn, event: "sign_abandoned", held_ms: held, client_closed_after_ms: clientClosedAt - received });
        break;
      }
      if (REFUSE || !upstream) {
        log({ conn, event: "sign_refused", held_ms: held });
        client.write(frame(FAILURE));
      } else {
        const resp = await relay(f);
        log({ conn, event: "sign_forwarded", held_ms: held, upstream_type: resp?.type, upstream_ms: Date.now() - received - held });
        client.write(resp ? frame(resp.type, resp.payload) : frame(FAILURE));
      }
    } else if (upstream) {
      const resp = await relay(f);
      client.write(resp ? frame(resp.type, resp.payload) : frame(FAILURE));
    } else {
      log({ conn, event: "other_refused", type: f.type });
      client.write(frame(FAILURE));
    }
  }
  upstream?.destroy();
});

if (existsSync(LISTEN)) unlinkSync(LISTEN);
server.listen(LISTEN, () => log({ event: "listening", listen: LISTEN, upstream: UPSTREAM ?? null, hold_ms: HOLD_MS, refuse: REFUSE, comment: COMMENT ?? null }));
