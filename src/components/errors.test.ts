// Every error the core can name has one text in each language, and a person reads that text:
// the core's own (English) message is a detail under it. OWNER: ui-core.
import { describe, expect, it } from "vitest";
import { dicts } from "../i18n";

const rust = Object.values(import.meta.glob("../../crates/deltax-contract/src/error.rs", { eager: true, query: "?raw", import: "default" }))[0] as string;
const types = Object.values(import.meta.glob("../api/types.ts", { eager: true, query: "?raw", import: "default" }))[0] as string;
const screens = import.meta.glob("../**/*.{ts,tsx}", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;

/** Files that show `.message` on purpose, and why. Anything else uses `errorText` or ErrorNote. */
const SHOWS_A_MESSAGE: Record<string, string> = {
  "./ErrorNote.tsx": "the detail under the headline",
  "../screens/workbench/FaultBanner.tsx": "the detail of a fault, under its headline",
  "../screens/workbench/TopBar.tsx": "what a safety signal said, in a tooltip",
  "../screens/workbench/Dock.tsx": "a panel that crashed: the browser's own words",
  "../screens/workbench/RunProject.tsx": "what a program's checker or a failed line said",
  "../panels/control/ControlPanel.tsx": "the detail of a fault or safety signal, under its headline",
  "../panels/control/OutputMode.tsx": "the detail of a toast with a headline",
  "../panels/control/ArmTeaching.tsx": "the detail of a toast with a headline",
  "../features/elbot/ElbotReview.tsx": "the detail of a toast with a headline",
  "../features/academy/Guide.tsx": "the failed line of a program, after a headline",
  "../features/academy/elbot/ElbotGuide.tsx": "the failed line of a program, after a headline",
  "../panels/production/ProductionPanel.tsx": "the history keeps what the core said",
  "../panels/program/ProgramPanel.tsx": "the detail of a banner with a headline",
  "../panels/program/ProblemsList.tsx": "the checker's sentence",
  "../panels/program/GScriptEditor.tsx": "the checker's sentence",
  "../panels/program/DryRunPane.tsx": "the failed line of a dry run",
  "../panels/vision/CalibrationStep.tsx": "the detail under a headline",
  "../features/plugins/PluginFrame.tsx": "passes a safety signal's words to the plugin",
  "../panels/vision/PracticeParts.tsx": "the browser could not read a file",
  "../features/paths/DrawingDialog.tsx": "the browser could not read a file",
  "../features/robot3d/Robot3DView.tsx": "the browser could not load a model",
};

describe("errors", () => {
  const inRust = [...(/pub enum ErrorCode \{([\s\S]*?)\n\}/.exec(rust)?.[1] ?? "").matchAll(/^ {4}(\w+),/gm)]
    .map(([, name]) => name[0].toLowerCase() + name.slice(1))
    .sort();
  const inTypes = [...(/export type ErrorCode =([\s\S]*?);/.exec(types)?.[1] ?? "").matchAll(/"(\w+)"/g)].map(([, name]) => name).sort();

  it("are the same in the core and here", () => {
    expect(inRust.length).toBeGreaterThan(20);
    expect(inTypes).toEqual(inRust);
  });

  it("have a text each, in both languages, and no text is left over", () => {
    for (const lang of ["en", "vi"] as const) {
      const texts = Object.keys(dicts[lang]).filter((key) => /^error\.\w+$/.test(key));
      // `portMissing` is `notFound` for a serial port: format.ts tells it apart.
      expect(texts.map((key) => key.slice("error.".length)).sort(), lang).toEqual([...inRust, "portMissing"].sort());
    }
  });

  it("are put into words in one place", () => {
    const makers = Object.entries(screens)
      .filter(([path, text]) => !path.endsWith(".test.ts") && text.includes("`error.${"))
      .map(([path]) => path);
    expect(makers).toEqual(["./format.ts"]);
  });

  it("are not shown as the core's raw English", () => {
    const showing = Object.entries(screens)
      .filter(([path, text]) => path.endsWith(".tsx") && /\.message\b/.test(text))
      .map(([path]) => path);
    expect(showing.filter((path) => !(path in SHOWS_A_MESSAGE))).toEqual([]);
    // A reason that no longer applies goes too.
    expect(Object.keys(SHOWS_A_MESSAGE).filter((path) => !showing.includes(path))).toEqual([]);
  });
});
