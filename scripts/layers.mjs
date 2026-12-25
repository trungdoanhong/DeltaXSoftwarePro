// The order of the interface's folders: a file imports from its own layer or from a lower one,
// and two features (or screens, or panels) do not import each other. Imports that went the other
// way before this was checked are listed in architecture-exceptions.json; the list only shrinks.

/** From the top: what may import everything, to what may import nothing above it. */
const LAYERS = [
  /^src\/(?:main\.tsx|App\.tsx|panels\/index\.ts|testing\/.*)$/,
  /^src\/screens\//,
  /^src\/panels\//,
  /^src\/features\//,
  /^src\/(?:workspace|store|components|i18n|styles)\//,
  /^src\/api\//,
  // The kit for plugin writers is shared too: the app writes its programs with it.
  /^(?:shared|plugins\/starter\/sdk)\//,
];

/** 0 for the top layer; -1 for a file that has no place yet. */
export const layerOf = (path) => LAYERS.findIndex((layer) => layer.test(path));

/** `src/features/paths` for a file in it: the parts of one layer that stand alone. */
function part(path) {
  return /^src\/(?:screens|panels|features)\/[^/]+(?=\/)/.exec(path)?.[0] ?? null;
}

/** What is against the order in `edges`, a list of `[from, to]` paths. */
export function violations(edges) {
  const upward = new Set();
  const unknown = new Set();
  const between = new Set();
  for (const [from, to] of edges) {
    const [a, b] = [layerOf(from), layerOf(to)];
    for (const [path, layer] of [[from, a], [to, b]]) if (layer < 0) unknown.add(path);
    if (a < 0 || b < 0) continue;
    if (b < a) upward.add(`${from} -> ${to}`);
    const [x, y] = [part(from), part(to)];
    if (a === b && x && y && x !== y) between.add(`${x} -> ${y}`);
  }
  const mutual = [...between]
    .map((edge) => edge.split(" -> "))
    .filter(([x, y]) => x < y && between.has(`${y} -> ${x}`))
    .map(([x, y]) => `${x} <-> ${y}`);
  return { upward: [...upward].sort(), mutual: mutual.sort(), unknown: [...unknown].sort() };
}

/** Messages for what is new against the listed exceptions, and for what no longer happens. */
export function against(found, listed) {
  const out = found.unknown.map((path) => `${path} has no layer: give its folder a place in scripts/layers.mjs`);
  const rules = { upward: "imports from a layer above it", mutual: "import each other" };
  for (const kind of ["upward", "mutual"]) {
    for (const line of found[kind]) if (!listed[kind].includes(line)) out.push(`${line}: ${rules[kind]}`);
    for (const line of listed[kind]) if (!found[kind].includes(line)) out.push(`${line}: no longer happens, remove it from scripts/architecture-exceptions.json`);
  }
  return out;
}
