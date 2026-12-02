// Example programs offered in an empty project or an empty program. Their comments are
// translated; the code is not. The one that moves a robot never runs as inserted: it stops
// at its first line until the user has checked the positions for their own machine.
// OWNER: ui-program.
import type { ToolInfo, Workspace } from "../../api/types";

type Translate = (key: string, vars?: Record<string, string | number>) => string;

export type ExampleId = "count" | "pick";

export interface Example {
  id: ExampleId;
  /** i18n key of its name. */
  titleKey: string;
  /** i18n key of one line about what it shows. */
  hintKey: string;
  /** Name for a program created from it. */
  nameKey: string;
  /** True when it sends commands to a robot. */
  moves: boolean;
}

/** What an example needs to know about the robot it is written for. */
export interface ExampleRobot {
  workspace: Workspace | null;
  tools: readonly ToolInfo[];
}

export const EXAMPLES: Example[] = [
  { id: "count", titleKey: "program.example.count.title", hintKey: "program.example.count.hint", nameKey: "program.example.count.name", moves: false },
  { id: "pick", titleKey: "program.example.pick.title", hintKey: "program.example.pick.hint", nameKey: "program.example.pick.name", moves: true },
];

/** Pad code so the comments line up in a column. */
function line(code: string, comment?: string): string {
  return comment ? `${code.padEnd(20)} ; ${comment}` : code;
}

function countExample(t: Translate): string {
  return [
    `; ${t("program.example.count.c1")}`,
    `; ${t("program.example.count.c2")}`,
    "#Tray.Rows = 3",
    "#Tray.Columns = 4",
    line("#Tray.Spacing = 25", t("program.example.count.spacing")),
    "#Tray.Count = 0",
    "",
    "FOR #Tray.Row = 0 TO (#Tray.Rows - 1)",
    "    FOR #Tray.Column = 0 TO (#Tray.Columns - 1)",
    "        #Tray.X = #Tray.Column * #Tray.Spacing",
    "        #Tray.Y = #Tray.Row * #Tray.Spacing",
    "        #Tray.Count = #Tray.Count + 1",
    "        delay(150)",
    "    ENDFOR",
    `    logMessage("${t("program.example.count.row")}")`,
    "ENDFOR",
    "",
    "IF #Tray.Count == #Tray.Rows * #Tray.Columns",
    `    logMessage("${t("program.example.count.all")}")`,
    "ELSE",
    `    logMessage("${t("program.example.count.some")}")`,
    "ENDIF",
    "",
  ].join("\n");
}

/** Whole numbers well inside a robot's reach, or zeros when the robot is not known. */
export function pickPositions(workspace: Workspace | null): { x: number; safeZ: number; partZ: number } {
  if (!workspace || !(workspace.zMax > workspace.zMin) || !(workspace.radius > 0)) return { x: 0, safeZ: 0, partZ: 0 };
  const depth = workspace.zMax - workspace.zMin;
  return {
    x: Math.round((workspace.radius * 0.35) / 5) * 5,
    safeZ: Math.round(workspace.zMax - depth * 0.2),
    partZ: Math.round(workspace.zMax - depth * 0.4),
  };
}

/** How this robot switches its vacuum; the plain `M03`/`M05` when the robot is not known. */
export function vacuumLines(tools: readonly ToolInfo[]): { on: string; off: string } {
  const vacuum = tools.find((tool) => tool.kind === "vacuum");
  return { on: vacuum?.on ?? "M03", off: vacuum?.off ?? "M05" };
}

function pickExample(t: Translate, robot: ExampleRobot | null): string {
  const p = pickPositions(robot?.workspace ?? null);
  const vacuum = vacuumLines(robot?.tools ?? []);
  return [
    `; ${t("program.example.pick.c1")}`,
    `; ${t("program.example.pick.c2")}`,
    `; ${t("program.example.pick.c3")}`,
    "#Checked = 0",
    "",
    `#Pick.X = ${-p.x}`,
    "#Pick.Y = 0",
    `#Place.X = ${p.x}`,
    "#Place.Y = 0",
    line(`#SafeZ = ${p.safeZ}`, t("program.example.pick.safeZ")),
    line(`#PartZ = ${p.partZ}`, t("program.example.pick.partZ")),
    line("#Speed = 100", t("program.example.pick.speed")),
    "",
    `assert(#Checked == 1, "${t("program.example.pick.assert")}")`,
    "",
    line("G28", t("program.example.pick.home")),
    "G01 Z[#SafeZ] F[#Speed]",
    "",
    `; ${t("program.example.pick.pick")}`,
    "G01 X[#Pick.X] Y[#Pick.Y]",
    "G01 Z[#PartZ]",
    line(vacuum.on, t("program.example.pick.on")),
    "G04 P300",
    "G01 Z[#SafeZ]",
    "",
    `; ${t("program.example.pick.place")}`,
    "G01 X[#Place.X] Y[#Place.Y]",
    "G01 Z[#PartZ]",
    line(vacuum.off, t("program.example.pick.off")),
    "G04 P300",
    "G01 Z[#SafeZ]",
    "",
    `logMessage("${t("program.example.pick.done")}")`,
    "",
  ].join("\n");
}

/** The text of an example, with comments in the current language, written for `robot`. */
export function exampleSource(id: ExampleId, t: Translate, robot: ExampleRobot | null = null): string {
  return id === "count" ? countExample(t) : pickExample(t, robot);
}
