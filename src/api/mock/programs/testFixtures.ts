// Test helper: the legacy example programs kept in fixtures/ (read-only), as raw text.
// Only imported by tests. OWNER: ui-program.
const files = import.meta.glob("../../../../fixtures/gscript/legacy-examples/**/*.{gcode,gscript-draft}", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

/** Path relative to `fixtures/gscript/legacy-examples/` → source text. */
export const legacyExamples: Record<string, string> = Object.fromEntries(
  Object.entries(files).map(([path, text]) => [path.split("legacy-examples/")[1], text]),
);
