// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Runs inside a guest image; guest-licences.sh starts it and says what it writes.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";

const at = "/guest-licences";
const components = JSON.parse(readFileSync(`${at}/in/components.json`, "utf8"));
const names = process.argv.slice(2).sort();
const failures = [];
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8" }).trimEnd();

// Node.js and Bun are asked in the image itself. The kernel's version is the one
// build.sh was asked for, not one read from a kernel. musl is linked into the
// guest agent and leaves nothing to ask.
const held = {
  bun: () => run("bun", "--version"),
  linux: () => process.env.KERNEL_VERSION,
  node: () => process.versions.node,
};
for (const name of names) {
  const want = components[name]?.version;
  if (!want) failures.push(`${name}: no entry in components.json`);
  else if (held[name] && held[name]() !== want)
    failures.push(`${name}: the image holds ${held[name]()}, components.json says ${want}`);
}

// dpkg-query prints the JSON itself. Debian's own list notation in the two
// Built-Using fields stays as it is, for a reader of that notation.
const fields = {
  package: "Package",
  version: "Version",
  architecture: "Architecture",
  source: "source:Package",
  source_version: "source:Version",
  built_using: "Built-Using",
  static_built_using: "Static-Built-Using",
  status: "db:Status-Status",
};
const format = Object.entries(fields).map(([key, field]) => `"${key}":"\${${field}}"`);
const packages = run("dpkg-query", "-W", "-f", `{${format.join(",")}}\n`)
  .split("\n")
  .map((line) => JSON.parse(line))
  .filter((p) => p.status === "installed")
  .map(({ status, ...p }) => p);
if (packages.length === 0) failures.push("dpkg-query names no installed package");

// Text -> the names it belongs to: packages of one source often share one.
const texts = new Map();
const add = (text, name) => texts.set(text, [...(texts.get(text) ?? []), name]);
for (const name of names) {
  for (const file of components[name]?.texts ?? [])
    add(readFileSync(`${at}/in/texts/${file}`, "utf8"), `${name} ${components[name].version}`);
}
for (const p of packages) {
  const file = `/usr/share/doc/${p.package}/copyright`;
  let text = "";
  try {
    text = readFileSync(file, "utf8");
  } catch {}
  if (text.trim()) add(text, `${p.package} ${p.version}`);
  else failures.push(`${p.package}: no text at ${file}`);
}

// Debian's copyright files name the common licences by path and leave their text
// out, so those files ship too.
const common = "/usr/share/common-licenses";
for (const file of readdirSync(common).sort())
  add(readFileSync(`${common}/${file}`, "utf8"), `${common}/${file}`);

if (failures.length > 0) {
  for (const f of failures) console.error(`guest-licences: FAIL ${f}`);
  process.exit(1);
}
const rule = "=".repeat(80);
writeFileSync(`${at}/out/packages.jsonl`, packages.map((p) => `${JSON.stringify(p)}\n`).join(""));
writeFileSync(
  `${at}/out/LICENSES.txt`,
  [...texts].map(([text, of]) => `${rule}\n${of.join("\n")}\n${rule}\n\n${text.trimEnd()}\n\n`).join(""),
);
console.log(`guest-licences: ok (${packages.length} packages, ${texts.size} texts, ${names.join(" ")})`);
