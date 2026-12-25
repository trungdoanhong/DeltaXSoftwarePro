// The Markdown guide is read inside the app and on GitHub: both languages keep the same steps,
// every on-screen name in it exists, and what it says about the cell is what the wizard makes.
import { describe, expect, it } from "vitest";
import en from "./guide/packing-cartons.md?raw";
import vi from "./guide/packing-cartons.vi.md?raw";
import { mockProfiles } from "../../api/mock/devices/profiles";
import { templates } from "../../i18n/templates";
import { cartonDefaults } from "./carton";
import { GUIDE_STEP } from "./guideStore";
import { inline, parseGuide, type Block } from "./guideText";
import { indexingDefaults } from "./indexing";
import { answersProblem, buildPlan, DEFAULT_ANSWERS, type TemplateAnswers } from "./plan";

const guides = { en: parseGuide(en), vi: parseGuide(vi) };
const languages = ["en", "vi"] as const;

type Dictionary = Record<(typeof languages)[number], Record<string, string>>;
const files = import.meta.glob(["../../i18n/*.ts", "!**/*.test.ts"], { eager: true }) as Record<string, Record<string, unknown>>;
const dictionaries = Object.values(files).flatMap((file) => Object.values(file))
  .filter((value): value is Dictionary => typeof value === "object" && value !== null && "en" in value && "vi" in value);

/** Every piece of text of a block, as it is written in the file. */
const texts = (block: Block): string[] =>
  block.kind === "list" ? block.items
    : block.kind === "table" ? [...block.head, ...block.rows.flat()]
      : block.kind === "image" || block.kind === "code" ? [] : [block.text];
const parts = (language: "en" | "vi", kind: "strong" | "code") =>
  guides[language].steps.flatMap((step) => step.blocks).flatMap(texts).flatMap(inline)
    .filter((part) => part.kind === kind).map((part) => part.text);

describe("reading a guide", () => {
  it("splits it into steps and blocks", () => {
    const guide = parseGuide([
      "# Title", "", "First", "line.", "", "- a", "- b", "1. c", "", "> Careful", "> now", "",
      "## One", "", "| A | B |", "|---|---|", "| `x` | y |", "", "```", "- raw", "", "| text", "```", "![Alt](p.svg)",
    ].join("\n"));
    expect(guide).toEqual({
      title: "Title",
      steps: [
        { title: "", blocks: [
          { kind: "text", text: "First line." },
          { kind: "list", ordered: false, items: ["a", "b"] },
          { kind: "list", ordered: true, items: ["c"] },
          { kind: "note", text: "Careful now" },
        ] },
        { title: "One", blocks: [
          { kind: "table", head: ["A", "B"], rows: [["`x`", "y"]] },
          { kind: "code", text: "- raw\n\n| text" },
          { kind: "image", alt: "Alt", src: "p.svg" },
        ] },
      ],
    });
  });

  it("finds names and code inside a line", () => {
    expect(inline("Press **Home**, send `G28`.")).toEqual([
      { kind: "text", text: "Press " }, { kind: "strong", text: "Home" }, { kind: "text", text: ", send " },
      { kind: "code", text: "G28" }, { kind: "text", text: "." },
    ]);
  });
});

describe("the carton packing guide", () => {
  it("has the same steps and blocks in both languages", () => {
    const shape = (language: "en" | "vi") => guides[language].steps.map((step) => step.blocks.map((block) =>
      block.kind === "list" ? `list ${block.items.length}`
        : block.kind === "table" ? `table ${block.rows.length} × ${block.head.length}`
          : block.kind === "image" ? block.src : block.kind));
    expect(shape("vi")).toEqual(shape("en"));
    expect(guides.en.steps.length).toBeGreaterThan(10);
    expect([...new Set(parts("vi", "code"))].sort()).toEqual([...new Set(parts("en", "code"))].sort());
  });

  it("opens from the wizard at the signals and at connecting the robot", () => {
    expect(guides.en.steps[GUIDE_STEP.signals].title).toBe("Prepare the PLC signals");
    expect(guides.en.steps[GUIDE_STEP.connect].title).toBe("Connect the robot and check axis W");
  });

  // In the guide, bold is kept for what is written on the screen: a whole text, or its
  // first sentences for a long message.
  it.each(languages)("names only what the app shows (%s)", (language) => {
    const shown = dictionaries.flatMap((dictionary) => Object.values(dictionary[language]));
    // A text with a blank for a name ("Checked on {device}") is shown with a name in it.
    const plain = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const filled = shown.filter((text) => /\{\w+\}/.test(text) && text.replace(/\{\w+\}/g, "").trim().length > 5)
      .map((text) => new RegExp(`^${text.split(/\{\w+\}/).map(plain).join(".+")}$`));
    const whole = { has: (name: string) => shown.includes(name) || filled.some((text) => text.test(name)) };
    const unknown = parts(language, "strong").filter((name) =>
      !whole.has(name) && !(name.endsWith(".") && shown.some((text) => text.startsWith(name))));
    expect(unknown).toEqual([]);
  });

  it("gives the deepest carton of the simulated D800", () => {
    const profile = mockProfiles.find((p) => p.id === "delta-x-s-d800")!;
    const problem = (depth: number) => answersProblem("pack", {
      ...DEFAULT_ANSWERS, pouchAngle: 0, indexing: indexingDefaults(true), carton: { ...cartonDefaults(true), depth },
    }, profile.workspace, profile.geometry);
    expect(problem(66)).toBeNull();
    expect(problem(67)).not.toBeNull();
    for (const text of [en, vi]) expect(text).toContain("66 mm");
  });

  it("describes the cell that the wizard makes for a D800 and a PLC", () => {
    const profile = mockProfiles.find((p) => p.id === "delta-x-s-d800")!;
    const answers: TemplateAnswers = {
      ...DEFAULT_ANSWERS, pouchAngle: 0, indexing: { ...indexingDefaults(false), rows: 2, columns: 3 },
      carton: { ...cartonDefaults(false), depth: 60, layers: 5, thickness: 12 },
    };
    expect(answersProblem("pack", answers, profile.workspace, profile.geometry)).toBeNull();
    const text = (key: string, vars?: Record<string, string | number>) =>
      templates.en[key as keyof typeof templates.en].replace(/\{(\w+)\}/g, (_, name: string) => String(vars?.[name]));
    const robot = { profile: profile.id, id: "robot0", workspace: profile.workspace, geometry: profile.geometry, tools: profile.tools };
    const vision = { job: "Belt", jobId: null, list: "Belt", kinds: [], window: null };
    const plan = buildPlan("pack", text, robot, answers, vision);
    const named = new Set(parts("en", "code"));
    const signals = plan.indexing!;
    for (const name of [signals.io, signals.present, signals.stopped, signals.advance]) expect(named).toContain(name);
    for (const name of ["Part", "BeltFrom", "BeltTo", "BoxFirst", "BoxRowEnd", "BoxLastRow", "Box", "CartonDepth", "PartThickness", "PouchAngle"]) {
      expect(named).toContain(name);
      expect(plan.vars.map((v) => v.name)).toContain(name);
    }
    expect(plan.program.source).toContain("#TravelZ <= -728");
    expect(plan.program.source).toContain("delay(100)");
  });
});
