// The short lessons of the GScript reference panel: what to learn first, each with a program
// that can be inserted. Their texts and programs are in the program dictionary
// (`reference.guide.<id>.title`, `.text`, `.code`). The programs are saved under
// `fixtures/gscript/guides/` and the core's tests check and dry-run them
// (`crates/deltax-core/tests/dry_run.rs`).
// OWNER: ui-program.

export interface Guide {
  id: string;
  /** Reference entries to look at next (names as the reference has them). */
  related: string[];
  /** The program moves a robot and is dry-run on a simulated Delta X 3 by the core's tests. */
  runs: boolean;
}

export const GUIDES: readonly Guide[] = [
  { id: "start", related: ["G28", "G01", "logMessage"], runs: true },
  { id: "move", related: ["G01", "G04", "G28"], runs: true },
  { id: "variables", related: ["logMessage", "Map"], runs: true },
  { id: "decisions", related: ["IF", "ELIF", "ELSE", "FOR", "WHILE", "BREAK", "SWITCH"], runs: true },
  { id: "tool", related: ["M03", "M05", "M07", "#robot0.I0", "waitUntil"], runs: true },
  { id: "functions", related: ["FUNCTION", "RETURN", "LOCAL"], runs: true },
  { id: "safety", related: ["assert", "waitUntil", "delay"], runs: true },
  { id: "devices", related: ["SELECT", "#io0.Signal", "io0 Signal=value", "#device0.Text"], runs: false },
  { id: "vision", related: ["detect", "readDetection", "waitForPart", "claimObject"], runs: false },
];
