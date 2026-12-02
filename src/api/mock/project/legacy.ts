// A believable legacy Delta X Software 2.0 installation for the import wizard: what a scan
// of `settings.ini` finds and what an import reports. Nothing is read from disk.
// OWNER: ui-workspace.

import type { ImportItem, LegacyProject, LegacyScan } from "../../types";

export const LEGACY_DEFAULT_PATH = "/mock/AppData/DeltaRobotSoftware/settings.ini";

/** Program file types the importer copies (brief §6.7). */
export const PROGRAM_EXTENSIONS = ["gcode", "gscript", "nc", "dtgc", "txt"];

interface LegacyFixture extends LegacyProject {
  imported: ImportItem[];
  skipped: ImportItem[];
}

const FIXTURES: LegacyFixture[] = [
  {
    name: "Pick and place",
    devices: ["robot0 — COM5 @115200", "conveyor0 — COM7 @115200", "encoder0 — COM8 @115200"],
    variableCount: 42,
    imported: [
      { kind: "device", name: "robot0", detail: "Robot on serial port COM5, 115200 baud" },
      { kind: "device", name: "conveyor0", detail: "Conveyor on serial port COM7, 115200 baud" },
      { kind: "device", name: "encoder0", detail: "Encoder on serial port COM8, 115200 baud" },
      { kind: "variable", name: "36 variables", detail: "Numbers, texts and points of the project" },
      { kind: "setting", name: "Jog step and feed", detail: "Jog defaults: 5 mm at 200 mm/s" },
    ],
    skipped: [
      {
        kind: "variable",
        name: "robot0.calibration.matrix",
        detail: "Stored as a Qt-only value; run the calibration again in this app",
      },
      { kind: "variable", name: "5 tracking parameters", detail: "Conveyor tracking arrives in a later version" },
      { kind: "setting", name: "customUI.ini", detail: "The Operator screen layout is not carried over" },
    ],
  },
  {
    name: "project0",
    devices: ["robot0 — 192.168.1.20:8080"],
    variableCount: 7,
    imported: [
      { kind: "device", name: "robot0", detail: "Robot on the network at 192.168.1.20:8080" },
      { kind: "variable", name: "7 variables", detail: "Numbers and texts of the project" },
    ],
    skipped: [{ kind: "setting", name: "Window layout", detail: "The new app arranges its own panels" }],
  },
];

export function legacyScan(found: boolean, path: string): LegacyScan {
  if (!found) {
    return {
      found: false,
      path: null,
      projects: [],
      notes: ["No settings.ini of Delta X Software was found in the usual place."],
    };
  }
  return {
    found: true,
    path,
    projects: FIXTURES.map(({ name, devices, variableCount }) => ({ name, devices, variableCount })),
    // Free text from the scanner (the wizard itself says that nothing of the old app changes).
    notes: ["customUI.ini was found next to it: the Operator screen layout is not imported."],
  };
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function extension(path: string): string {
  const name = fileName(path);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

/** What importing `project` (plus extra program files) brings in and leaves out; null when unknown. */
export function legacyImportItems(
  project: string,
  programFiles: string[],
): { imported: ImportItem[]; skipped: ImportItem[] } | null {
  const fixture = FIXTURES.find((p) => p.name === project);
  if (!fixture) return null;
  const imported = [...fixture.imported];
  const skipped = [...fixture.skipped];
  for (const file of programFiles) {
    const name = fileName(file);
    if (PROGRAM_EXTENSIONS.includes(extension(file))) {
      imported.push({ kind: "program", name, detail: "Copied into the project; runs unchanged" });
    } else {
      skipped.push({ kind: "program", name, detail: "Not a program file (.gcode, .gscript, .nc, .dtgc, .txt)" });
    }
  }
  return { imported, skipped };
}
