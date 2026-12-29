// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The guest's half of `client_end.rs` (owed/release-readiness/t13/218), one part a
// run:
//   question  ends its sending half, then waits for the answer that comes only after
//             that end
//   farewell  the destination answers, and closes first once the client has confirmed
//             the answer; the client then stays open for another 8 s
//   download  clients leave in the middle of a download, with bytes unread. Prints
//             CONNECTS and how many ms each took to open its tunnel, "!" for one
//             that got none. A failed run prints the times known at the first error.
//             Then the longest time between two turns of a 100 ms timer, and the
//             guest's processor times before and after (owed t13/224)
//   linger    one such client, which stands still for 5 s first
//   upload    the destination reads nothing. One tunnel measures how much the whole
//             path holds; then `COUNT` tunnels send amounts around that, so that the
//             last bytes of some lie in the micro-VM monitor's buffer. Then every client
//             resets its connection. Prints per tunnel: SENT <id> <bytes> taken|stuck;
//             "taken" means that the guest's relay has read every byte of it.
//
// Usage: node client_end.js <host> <port> question|farewell|download|linger|upload
"use strict";
const fs = require("node:fs");
const net = require("node:net");

const [host, port, part] = process.argv.slice(2);
const [proxyHost, proxyPort] = process.env.PROXENOS_EGRESS_PROXY.split(":");
const STEP = 16 * 1024;
const COUNT = 24;
const LIMIT = 64 * 1024 * 1024;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function open(options = {}) {
  return new Promise((resolve, reject) => {
    const socket = net.connect({ port: Number(proxyPort), host: proxyHost, ...options });
    let head = "";
    const onData = (chunk) => {
      head += chunk;
      if (!head.includes("\r\n\r\n")) return;
      socket.off("data", onData);
      if (head.startsWith("HTTP/1.1 200")) resolve(socket);
      else reject(new Error(head));
    };
    socket.on("error", reject);
    socket.on("data", onData);
    socket.write(`CONNECT ${host}:${port} HTTP/1.1\r\nHost: ${host}:${port}\r\n\r\n`);
  });
}

async function question() {
  const socket = await open();
  const answer = new Promise((resolve) => {
    let got = "";
    socket.on("data", (chunk) => (got += chunk));
    socket.on("end", () => resolve(got));
  });
  socket.end("question");
  const late = sleep(15000).then(() => "none in 15 s");
  console.log(`ANSWER ${await Promise.race([answer, late])}`);
}

async function farewell() {
  const socket = await open({ allowHalfOpen: true });
  let got = "";
  socket.on("data", (chunk) => {
    got += chunk;
    if (got === "so long") socket.write("got it");
  });
  const ended = new Promise((resolve) => socket.on("end", () => resolve(got)));
  socket.write("farewell");
  const late = sleep(15000).then(() => "none in 15 s");
  console.log(`FAREWELL ${await Promise.race([ended, late])}`);
  await sleep(8000);
}

// The times of all processors together since the start, in 1/100 s: user, nice, system,
// idle, iowait, irq, softirq, steal, and two more. "steal" is what the machine below did
// not give. As the kernel prints them, for a person to read. An error is printed in their
// place: a figure must not hide what the test found.
function processorTimes() {
  try {
    return fs.readFileSync("/proc/stat", "utf8").split("\n", 1)[0];
  } catch (error) {
    return String(error);
  }
}

// Each client reads a little, stands still until the path behind it is full, and
// closes.
async function download(count = COUNT, still = 1000) {
  const took = [];
  const before = processorTimes();
  let [turn, pause] = [performance.now(), 0];
  const look = () => {
    const now = performance.now();
    [turn, pause] = [now, Math.max(pause, now - turn)];
  };
  // It does not keep a script alive whose connections have all gone.
  setInterval(look, 100).unref();
  const clients = Array.from({ length: count }, async () => {
    const from = performance.now();
    const ms = () => Math.round(performance.now() - from);
    const socket = await open().catch((error) => {
      took.push(`${ms()}!`);
      throw error;
    });
    took.push(ms());
    const first = new Promise((resolve) => socket.once("data", resolve));
    socket.write("download");
    await first;
    socket.pause();
    await sleep(still);
    socket.destroy();
  });
  try {
    await Promise.all(clients);
  } finally {
    look();
    console.log(`CONNECTS ${took.join(" ")}`);
    console.log(`LONGEST PAUSE ${Math.round(pause)} ms`);
    console.log(`GUEST BEFORE ${before}\nGUEST AFTER ${processorTimes()}`);
  }
}

// What the two ends of my connection to the relay still hold, from the
// tx_queue and rx_queue columns of /proc/net/tcp.
function queued(socket) {
  const mine = ":" + socket.localPort.toString(16).toUpperCase().padStart(4, "0");
  let bytes = socket.writableLength;
  for (const line of fs.readFileSync("/proc/net/tcp", "utf8").split("\n").slice(1)) {
    const field = line.trim().split(/\s+/);
    if (field.length < 5) continue;
    const [tx, rx] = field[4].split(":").map((hex) => parseInt(hex, 16));
    if (field[1].endsWith(mine)) bytes += tx;
    else if (field[2].endsWith(mine)) bytes += rx;
  }
  return bytes;
}

async function taken(socket) {
  for (let i = 0; i < 300; i++) {
    if (queued(socket) === 0) return true;
    await sleep(5);
  }
  return false;
}

// Sends up to `total` bytes, the first line naming the tunnel and the total;
// returns how many the relay took before it stood still.
async function feed(socket, id, total) {
  let sent = 0;
  while (sent < total) {
    const chunk = Buffer.alloc(Math.min(STEP, total - sent));
    if (sent === 0) chunk.write(`${id} ${total}\n`);
    socket.write(chunk);
    if (!(await taken(socket))) return sent;
    sent += chunk.length;
  }
  return sent;
}

async function upload() {
  const probe = await open();
  const holds = await feed(probe, 0, LIMIT);
  if (holds === LIMIT) throw new Error("the destination did not stall");
  console.log(`HOLDS ${holds}`);
  const sockets = [probe];
  await Promise.all(
    Array.from({ length: COUNT }, async (_, i) => {
      const total = Math.max(STEP, holds + (i - COUNT / 2) * STEP);
      const socket = await open();
      sockets.push(socket);
      const sent = await feed(socket, i + 1, total);
      console.log(`SENT ${i + 1} ${total} ${sent === total ? "taken" : "stuck"}`);
    }),
  );
  for (const socket of sockets) socket.resetAndDestroy();
}

async function main() {
  const linger = () => download(1, 5000);
  await { question, farewell, download, linger, upload }[part]();
  await sleep(200);
  process.exit(0);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
