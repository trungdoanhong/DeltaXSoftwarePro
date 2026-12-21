// Check runtime dependencies. Tests, type-only imports and lazy imports do not
// participate in module initialization. TypeScript handles extension/index lookup.
import { execFileSync } from "node:child_process";
import { relative, resolve, sep } from "node:path";
import ts from "typescript";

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
const { packages } = JSON.parse(execFileSync("cargo", [
  "metadata", "--format-version", "1", "--locked", "--offline", "--no-deps",
], { encoding: "utf8" }));
const crates = new Set(packages.map((pkg) => pkg.name));
for (const pkg of packages) {
  const rule = allowed[pkg.name.replace(/^deltax-/, "")];
  if (!rule) {
    report(`Review the dependency policy for new crate ${pkg.name}`);
    continue;
  }
  for (const dep of pkg.dependencies) {
    if (dep.kind || !crates.has(dep.name)) continue;
    if (!rule.includes(dep.name.replace(/^deltax-/, ""))) report(`Forbidden dependency: ${pkg.name} -> ${dep.name}`);
  }
}

function typeOnly(statement) {
  const decl = statement.importClause ?? statement;
  const bindings = (decl.namedBindings ?? decl.exportClause)?.elements;
  return decl.isTypeOnly || (!decl.name && bindings?.length && bindings.every((binding) => binding.isTypeOnly));
}

const files = ts.sys.readDirectory(resolve("src"), [".ts", ".tsx"], ["**/*.test.*", "**/*.d.ts"]);
const graph = new Map(files.map((file) => [localPath(file), []]));
const options = { moduleResolution: ts.ModuleResolutionKind.Bundler };
for (const file of files) {
  const from = localPath(file);
  const ast = ts.createSourceFile(file, ts.sys.readFile(file), ts.ScriptTarget.Latest);
  function checkImport(spec) {
    if (spec === "@tauri-apps/api/core" && !from.startsWith("src/api/")) {
      report(`${from} must use the frontend API for IPC`);
    }
    if (!spec.startsWith(".")) return;
    const target = ts.resolveModuleName(spec, file, options, ts.sys).resolvedModule;
    if (!target) return;
    const to = localPath(target.resolvedFileName);
    if (to === "src/features/plugins/PluginsPanel.tsx" && from !== "src/panels/index.ts") {
      report(`${from} must use the plugin catalog instead of importing PluginsPanel`);
    }
    return to;
  }
  function visit(node) {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      if (node.moduleSpecifier && !typeOnly(node)) {
        const to = checkImport(node.moduleSpecifier.text);
        if (graph.has(to)) graph.get(from).push(to);
      }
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
if (errors.length) {
  console.error(errors.join("\n"));
  process.exitCode = 1;
} else {
  console.log(`Architecture OK: ${packages.length} crates, ${graph.size} frontend modules.`);
}
