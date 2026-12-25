// The variables of GScript belong to the whole project: two programs that both write `#Speed`
// change each other. A program a plugin (or the app) writes therefore gives its own names a
// prefix, as the last step before it is saved:
//
//   const source = own("Square", lines.join("\n"));      // #Speed -> #Square_Speed
//
// `#Checked` stays as it is: `assert(#Checked == 1, "…")` stops the program on a real robot
// until a person ticks Checked next to Run in the app. The answer belongs to that program
// alone; do not write `#Checked = 0` or `= 1` in a program.

const ASSIGN = /(?:^|\bTHEN|\bELSE)\s*#([A-Za-z_]\w*)[^\s=;]*\s*=(?!=)/gi;
const LOOP = /^\s*FOR(?:\s+EACH)?\s+#([A-Za-z_]\w*)/i;
const LOCAL = /^\s*LOCAL\s+#?([A-Za-z_]\w*)/i;
const FUNCTION = /^\s*FUNCTION\s+\w+\s*\(([^)]*)\)/i;

/** Names the app gives a meaning: the program's check, and the bits and words the PLC reads. */
const APP_NAMES = ["Checked", "PLC"];

/** Code and comment of a line; a `;` between quotes is text. */
function split(line: string): [string, string] {
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    if (line[i] === '"') quoted = !quoted;
    else if (line[i] === ";" && !quoted) return [line.slice(0, i), line.slice(i)];
  }
  return [line, ""];
}

/** The variables `source` writes itself, without what is local to a function. */
export function assignedNames(source: string): Set<string> {
  const names = new Set<string>();
  const local = new Set<string>(APP_NAMES);
  for (const line of source.split("\n")) {
    const code = split(line)[0].replace(/"[^"]*"/g, '""');
    for (const found of code.matchAll(ASSIGN)) names.add(found[1]);
    const loop = LOOP.exec(code);
    if (loop) names.add(loop[1]);
    const own = LOCAL.exec(code);
    if (own) local.add(own[1]);
    for (const parameter of FUNCTION.exec(code)?.[1].split(",") ?? []) local.add(parameter.replace("#", "").trim());
  }
  for (const name of local) names.delete(name);
  return names;
}

/**
 * `source` with every variable it writes itself named `<prefix>_<name>`, in comments and
 * messages too. Names it only reads (a taught point, a list, `#VisionItems`) stay, and so do
 * those of `keep`: the names of steps the user wrote.
 */
export function own(prefix: string, source: string, keep: Iterable<string> = []): string {
  const names = assignedNames(source);
  for (const name of keep) names.delete(name);
  for (const name of names) if (name.startsWith(`${prefix}_`)) names.delete(name);
  if (names.size === 0) return source;
  const rename = (text: string) =>
    text.replace(/#([A-Za-z_]\w*)/g, (whole, word: string) => {
      if (names.has(word)) return `#${prefix}_${word}`;
      // The fields of a FOR EACH item: `#Place_current_X`.
      const at = word.indexOf("_current_");
      return at > 0 && names.has(word.slice(0, at)) ? `#${prefix}_${word}` : whole;
    });
  return source
    .split("\n")
    .map((line) => {
      const [code, comment] = split(line);
      const renamed = rename(code);
      if (!comment || !code.trim() || renamed === code) return renamed + rename(comment);
      // The comments keep their column where there is room.
      return `${renamed.trimEnd().padEnd(code.length - 1)} ${rename(comment)}`;
    })
    .join("\n");
}

/** Every variable `source` names, written or read. */
export function namesIn(source: string): Set<string> {
  return new Set([...source.matchAll(/#([A-Za-z_]\w*)/g)].map((m) => m[1].split("_current_")[0]));
}

/**
 * The prefix for a program of one robot: `Touch`, and `Touch1` on `robot1`, so that the same
 * program on two robots at once does not share its numbers.
 */
export function robotPrefix(base: string, robot: string | null | undefined): string {
  const n = /(\d+)$/.exec(robot ?? "")?.[1];
  return n && Number(n) > 0 ? `${base}${n}` : base;
}
