// Check runtime dependencies. Tests, type-only imports and lazy imports do not
// participate in module initialization. TypeScript handles extension/index lookup.
import { execFileSync } from "node:child_process";
import { relative, resolve, sep } from "node:path";
import { readFileSync } from "node:fs";
import ts from "typescript";
import { against, violations } from "./layers.mjs";

const errors = [];
const report = (message) => errors.push(message);
const root = process.cwd();
const localPath = (file) => relative(root, file).split(sep).join("/");

const leaves = ["link", "protocol", "sim", "device", "gscript", "project", "vision"];
const allowed = {
  contract: [],
  ...Object.fromEntries(leaves.map((name) => [name, ["contract"]])),
  core: ["contract", ...leaves],
  mcp: ["contract", "core"],
  remote: ["core"],
  pro: ["core", "mcp", "remote"],
};
/** Tests may also use these: a crate that talks to devices is tried on the simulator. */
const allowedInTests = { protocol: ["sim"], remote: ["sim"] };
const { packages } = JSON.parse(execFileSync("cargo", [
  "metadata", "--format-version", "1", "--locked", "--offline", "--no-deps",
], { encoding: "utf8" }));
const crates = new Set(packages.map((pkg) => pkg.name));
for (const pkg of packages) {
  const name = pkg.name.replace(/^deltax-/, "");
  const rule = allowed[name];
  if (!rule) {
    report(`Review the dependency policy for new crate ${pkg.name}`);
    continue;
  }
  for (const dep of pkg.dependencies) {
    if (!crates.has(dep.name)) continue;
    const may = dep.kind === "dev" ? [...rule, ...(allowedInTests[name] ?? [])] : rule;
    if (!may.includes(dep.name.replace(/^deltax-/, ""))) report(`Forbidden dependency: ${pkg.name} -> ${dep.name}`);
  }
}

function typeOnly(statement) {
  const decl = statement.importClause ?? statement;
  const bindings = (decl.namedBindings ?? decl.exportClause)?.elements;
  return decl.isTypeOnly || (!decl.name && bindings?.length && bindings.every((binding) => binding.isTypeOnly));
}

const files = ts.sys.readDirectory(resolve("src"), [".ts", ".tsx"], ["**/*.test.*", "**/*.d.ts"]);
const graph = new Map(files.map((file) => [localPath(file), []]));
/** Every import between source files, also of types only and lazy ones. */
const edges = [];
const options = { moduleResolution: ts.ModuleResolutionKind.Bundler };
for (const file of files) {
  const from = localPath(file);
  const ast = ts.createSourceFile(file, ts.sys.readFile(file), ts.ScriptTarget.Latest);
  function checkImport(spec) {
    if (spec.startsWith("@tauri-apps/") && !from.startsWith("src/api/")) {
      report(`${from} must reach Tauri through src/api`);
    }
    if (!spec.startsWith(".")) return;
    const target = ts.resolveModuleName(spec, file, options, ts.sys).resolvedModule;
    if (!target) return;
    const to = localPath(target.resolvedFileName);
    if (/\.tsx?$/.test(to)) edges.push([from, to]);
    if (to === "src/features/plugins/PluginsPanel.tsx" && from !== "src/panels/index.ts") {
      report(`${from} must use the plugin catalog instead of importing PluginsPanel`);
    }
    return to;
  }
  function visit(node) {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      if (!node.moduleSpecifier) return;
      const to = checkImport(node.moduleSpecifier.text);
      if (graph.has(to) && !typeOnly(node)) graph.get(from).push(to);
      return;
    }
    if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword
        && ts.isStringLiteral(node.arguments[0])) checkImport(node.arguments[0].text);
    ts.forEachChild(node, visit);
  }
  visit(ast);
}

const done = new Set();
const stack = [];
function visitModule(from) {
  if (done.has(from)) return;
  const cycle = stack.indexOf(from);
  if (cycle !== -1) {
    report(`Runtime import cycle: ${[...stack.slice(cycle), from].join(" -> ")}`);
    return;
  }
  stack.push(from);
  for (const to of graph.get(from)) visitModule(to);
  stack.pop();
  done.add(from);
}
for (const from of graph.keys()) visitModule(from);

const exceptions = JSON.parse(readFileSync("scripts/architecture-exceptions.json", "utf8"));
against(violations(edges), exceptions).forEach(report);
if (errors.length) {
  console.error(errors.join("\n"));
  process.exitCode = 1;
} else {
  console.log(`Architecture OK: ${packages.length} crates, ${graph.size} frontend modules, ${exceptions.upward.length + exceptions.mutual.length} old exceptions.`);
}
