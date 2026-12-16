// Keep onboarding usable on a case-sensitive, clean checkout.
import { execFileSync } from "node:child_process";
import { readFileSync, existsSync } from "node:fs";
import { posix } from "node:path";

const tracked = execFileSync("git", ["ls-files", "-z"], { encoding: "utf8" }).split("\0").filter(Boolean);
const files = new Set(tracked.filter(file => existsSync(file)));
const targets = new Set(files);
for (const file of files) {
  for (let dir = posix.dirname(file); dir !== "."; dir = posix.dirname(dir)) targets.add(dir);
}

const errors = [];
for (const file of [
  "CONTRIBUTING.md", ".github/CODEOWNERS", ".github/pull_request_template.md",
  "docs/engineering/setup.md", "docs/engineering/modules.md",
  "docs/engineering/decisions.md", "docs/engineering/elbot-lab.md",
]) {
  if (!files.has(file)) errors.push("Missing tracked handover file: " + file);
}

// Only simple inline links and ATX headings are used in the team guides.
const text = file => readFileSync(file, "utf8");
function hasHeading(file, anchor) {
  for (const [, title] of text(file).matchAll(/^#{1,6}\s+(.+)$/gm)) {
    const slug = title.trim().toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, "").replaceAll(" ", "-");
    if (slug === anchor) return true;
  }
  return false;
}

let count = 0;
for (const file of files) {
  if (!file.endsWith(".md") || /^(third_party|fixtures|examples|plugins\/starter)\//.test(file)) continue;
  const source = text(file);
  for (const match of source.matchAll(/\[[^\]\n]*\]\(([^()\s]+)\)/g)) {
    const href = match[1];
    if (/^(?:[a-z]+:|\/\/)/i.test(href)) continue;
    const [path, anchor] = href.split("#");
    const target = path ? posix.join(posix.dirname(file), decodeURIComponent(path)).replace(/\/$/, "") : file;
    count++;
    if (!targets.has(target) || (anchor && target.endsWith(".md") && !hasHeading(target, decodeURIComponent(anchor)))) {
      const line = source.slice(0, match.index).split("\n").length;
      errors.push(file + ":" + line + " missing tracked link target: " + href);
    }
  }
}
if (errors.length) {
  console.error(errors.join("\n"));
  process.exitCode = 1;
} else {
  console.log("Handover files present. Verified " + count + " local Markdown links.");
}
