#!/usr/bin/env node
// Set the Delta X Software Pro version everywhere it lives. No dependencies.
//
//   node scripts/bump-version.mjs 3.1.0          # write the new version
//   node scripts/bump-version.mjs --check        # check that every file agrees
//   node scripts/bump-version.mjs --check 3.1.0  # ...and equals 3.1.0 (the release workflow)
//
// Files:
//   Cargo.toml          [workspace.package] version (every crate inherits it; the app
//                       version Tauri shows and compares updates with)
//   Cargo.lock          the entries of the workspace crates
//   package.json        "version"
//   package-lock.json   top-level "version" and packages[""].version

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

const p = (rel) => join(root, rel);
const read = (rel) => readFileSync(p(rel), "utf8");

function die(msg) {
  console.error(`bump-version: ${msg}`);
  process.exit(1);
}

/** The `version = "…"` line inside [workspace.package]. */
function cargoVersion(text) {
  const section = /^\[workspace\.package\][^\n]*\n([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(text);
  const inner = section && /^version\s*=\s*"([^"]*)"/m.exec(section[1]);
  if (!inner) die("Cargo.toml has no [workspace.package] version");
  const start = section.index + section[0].indexOf(section[1]) + inner.index;
  return { version: inner[1], start, end: start + inner[0].length };
}

/** Package names of the workspace members (read from each member's Cargo.toml). */
function workspaceCrates() {
  const members = /^members\s*=\s*\[([\s\S]*?)\]/m.exec(read("Cargo.toml"));
  if (!members) die("Cargo.toml has no workspace members");
  return [...members[1].matchAll(/"([^"]+)"/g)].map(([, dir]) => {
    const name = /^name\s*=\s*"([^"]+)"/m.exec(read(`${dir}/Cargo.toml`));
    if (!name) die(`${dir}/Cargo.toml has no package name`);
    return name[1];
  });
}

function lockVersions() {
  if (!existsSync(p("Cargo.lock"))) return {};
  const lock = read("Cargo.lock");
  const out = {};
  for (const name of workspaceCrates()) {
    const m = new RegExp(`\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]*)"`).exec(lock);
    if (m) out[`Cargo.lock (${name})`] = m[1];
  }
  return out;
}

function writeJson(rel, obj) {
  writeFileSync(p(rel), JSON.stringify(obj, null, 2) + "\n");
}

function current() {
  const out = { "Cargo.toml": cargoVersion(read("Cargo.toml")).version, ...lockVersions() };
  out["package.json"] = JSON.parse(read("package.json")).version;
  if (existsSync(p("package-lock.json"))) {
    const lock = JSON.parse(read("package-lock.json"));
    out["package-lock.json"] = lock.version;
    if (lock.packages?.[""]) out['package-lock.json packages[""]'] = lock.packages[""].version;
  }
  return out;
}

function check(expected) {
  const versions = current();
  for (const [file, v] of Object.entries(versions)) console.log(`${file.padEnd(36)} ${v}`);
  const distinct = new Set(Object.values(versions));
  if (distinct.size !== 1) die("the versions differ between files");
  const [v] = distinct;
  if (expected && v !== expected) die(`the version is ${v}, the tag says ${expected}`);
  console.log(`OK: ${v}`);
}

function bump(next) {
  if (!SEMVER.test(next)) die(`"${next}" is not a version like 3.1.0 or 3.1.0-beta.1`);

  const toml = read("Cargo.toml");
  const m = cargoVersion(toml);
  writeFileSync(p("Cargo.toml"), toml.slice(0, m.start) + `version = "${next}"` + toml.slice(m.end));
  console.log(`Cargo.toml          ${m.version} -> ${next}`);

  if (existsSync(p("Cargo.lock"))) {
    const names = workspaceCrates().join("|");
    const re = new RegExp(`(\\[\\[package\\]\\]\\nname = "(?:${names})"\\nversion = ")[^"]*(")`, "g");
    const lock = read("Cargo.lock");
    const updated = lock.replace(re, `$1${next}$2`);
    if (updated !== lock) {
      writeFileSync(p("Cargo.lock"), updated);
      console.log(`Cargo.lock          workspace crates -> ${next}`);
    }
  }

  const pkg = JSON.parse(read("package.json"));
  console.log(`package.json        ${pkg.version} -> ${next}`);
  pkg.version = next;
  writeJson("package.json", pkg);

  if (existsSync(p("package-lock.json"))) {
    const lock = JSON.parse(read("package-lock.json"));
    lock.version = next;
    if (lock.packages?.[""]) lock.packages[""].version = next;
    writeJson("package-lock.json", lock);
    console.log(`package-lock.json   -> ${next}`);
  }

  console.log(`\nNext: move the notes under "## [${next}]" in CHANGELOG.md, commit "release: v${next}",`);
  console.log(`      then tag v${next} and push the tag (see docs/release.md).`);
}

const args = process.argv.slice(2);
if (args[0] === "--check") {
  check(args[1]);
} else if (args.length === 1 && !args[0].startsWith("-")) {
  bump(args[0].replace(/^v/, ""));
} else {
  console.log("Usage: node scripts/bump-version.mjs <version> | --check [version]");
  process.exit(args.length === 0 || args[0] === "--help" || args[0] === "-h" ? 0 : 1);
}
