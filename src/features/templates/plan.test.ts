import { armAngles, platformAt } from "../../../shared/robot3d/rig";
import { cartonDefaults, travelTop, type Carton } from "./carton";
import { indexingDefaults } from "./indexing";
import { standardPack, pouchCamera, packingRig } from "./packing";
import { describe, expect, it } from "vitest";
import { mockProfiles } from "../../api/mock/devices/profiles";
import { validateGScript } from "../../api/mock/programs/checker";
import type { Point3, VarValue, Workspace } from "../../api/types";
import { templates } from "../../i18n/templates";
import { inside } from "../../panels/workspace/geometry";
import { listPoints } from "../paths/tray";
import {
  answersProblem,
  binSpots,
  buildPlan,
  CELL_TEMPLATES,
  DEFAULT_ANSWERS,
  FEEDER_MODEL,
  FEEDER_PROFILE,
  FEEDER_TABLE_Z,
  MAX_KINDS,
  practiceOf,
  unnamedKinds,
  type CellPlan,
  type CellTemplateId,
  type PlanRobot,
  type PlanVision,
} from "./plan";

const languages = ["en", "vi"] as const;

const translator = (lang: (typeof languages)[number]) => (key: string, vars?: Record<string, string | number>) => {
  let text = templates[lang][key];
  if (text === undefined) throw new Error(`missing ${lang} text: ${key}`);
  for (const [name, value] of Object.entries(vars ?? {})) text = text.replaceAll(`{${name}}`, String(value));
  return text;
};

/** The Delta X 3 of `profiles/delta-x-3.toml`, added by the simulator as `robot0`. */
const deltaX3: PlanRobot = {
  id: "robot0",
  workspace: { radius: 170, zMin: -518, zMax: -300, w: null, u: null, v: null },
  geometry: { f: 290, e: 105, rf: 120, re: 340, zOffset: 68, thetaMin: -35.5, thetaMax: 90 },
  tools: [{ kind: "vacuum", on: "M03 D4", onValue: null, off: "M05", level: null }],
};

/** The practice jobs of Vision, as the core makes them. */
const PRACTICE: Record<"table" | "belt", PlanVision> = {
  table: {
    job: "Practice",
    jobId: null,
    list: "Parts",
    kinds: [
      { type: 1, name: "Red disc" },
      { type: 2, name: "Blue bar" },
      { type: 3, name: "Green disc" },
      { type: 4, name: "White block" },
    ],
    window: null,
  },
  belt: { job: "Belt practice", jobId: null, list: "BeltParts", kinds: [], window: { axis: "X", from: -60, to: 40 } },
};

const visionFor = (template: CellTemplateId) => {
  const practice = practiceOf(template);
  return practice ? PRACTICE[practice] : null;
};

const d600 = { ...mockProfiles.find((p) => p.id === FEEDER_PROFILE)!, id: "robot0" };
const d800 = { ...mockProfiles.find(p => p.id === "delta-x-s-d800")!, id: "robot0", profile: "delta-x-s-d800" };
const robotFor = (template: CellTemplateId) => template === "feeder" ? d600 : deltaX3;

/** The English plan for each template, as saved in `fixtures/templates/`. */
function saved(template: CellTemplateId) {
  const vision = visionFor(template);
  if (template === "feeder") {
    const robot = robotFor(template);
    return {
      template, model: FEEDER_MODEL, profile: FEEDER_PROFILE, robot: robot.id,
      options: { extraAxes: 1, tableZ: FEEDER_TABLE_Z }, practice: "table", kinds: vision!.kinds,
      plan: buildPlan(template, translator("en"), robot, DEFAULT_ANSWERS, vision),
    };
  }
  return {
    template,
    model: "delta-x-3",
    robot: deltaX3.id,
    practice: practiceOf(template),
    kinds: vision?.kinds ?? [],
    plan: buildPlan(template, translator("en"), deltaX3, DEFAULT_ANSWERS, vision),
  };
}

const fixtures = import.meta.glob<string>("../../../fixtures/templates/*.json", { query: "?raw", import: "default", eager: true });

/** Every point a plan teaches, the places of a list included. */
function pointsOf(plan: CellPlan): Point3[] {
  const out: Point3[] = [];
  const add = (value: VarValue) => {
    if (value.type === "point3") out.push(value.value);
    else out.push(...(listPoints(value) ?? []));
  };
  for (const item of plan.vars) add(item.value);
  return out;
}

const reachable = (point: Point3, workspace: Workspace, lift: number) =>
  inside(workspace, point.x, point.y, point.z) && inside(workspace, point.x, point.y, point.z + lift);

describe("app templates", () => {
  it("have every text in both languages, in the same order", () => {
    expect(Object.keys(templates.vi)).toEqual(Object.keys(templates.en));
    for (const lang of languages) {
      for (const [key, text] of Object.entries(templates[lang])) expect(text.trim(), `${lang} ${key}`).not.toBe("");
    }
  });

  it("keep double quotes out of the texts placed inside programs", () => {
    const inPrograms = /^templates\.(program\.|(pickPlace|sort|belt|tray|pack)\.(c\d|look|again|choose|place|from|to|wait|follow|release|put|full|part|idle|noEdges|angleRange|edges\.c|idle\.practice)$|carton\.(c|check|checkDepth|up|layer|low|high)$|pack\.line\.)|^templates\.(kind|feeder\..+)$/;
    for (const lang of languages) {
      for (const [key, text] of Object.entries(templates[lang])) {
        if (inPrograms.test(key)) expect(text, `${lang} ${key}`).not.toMatch(/"/);
      }
    }
  });

  it("write programs the checker accepts, in both languages", () => {
    for (const lang of languages) {
      for (const template of CELL_TEMPLATES) {
        const plan = buildPlan(template, translator(lang), robotFor(template), DEFAULT_ANSWERS, visionFor(template));
        for (const program of [plan.program, ...plan.more]) {
          // The browser preview has no tracking (claimObject, waitSensor…): it warns that
          // those lines run in the desktop app, where the core's tests run them.
          const problems = validateGScript(program.source).diagnostics.filter((d) => !(template === "pack" && d.code === "GS2920"));
          expect(problems, `${lang} ${template} ${program.name}`).toEqual([]);
          expect(program.name).toMatch(/^[^\\/:*?"<>|.]+$/);
        }
      }
    }
  });

  it("stop a real robot at the first line and let a simulated one run", () => {
    for (const template of CELL_TEMPLATES) {
      const plan = buildPlan(template, translator("en"), robotFor(template), DEFAULT_ANSWERS, visionFor(template));
      const code = plan.program.source.split("\n").filter((text) => text.trim() && !text.trim().startsWith(";"));
      if (template === "feeder") {
        expect(code[0]).toContain("assert(#robot0.Simulated == 1,");
        expect(code[1]).toBe("practiceFeed()");
        expect(plan.program.source).not.toMatch(/#Checked|M6[012]|G28/);
        expect(plan.program.source).toContain("M03 D0 W1");
        expect(plan.program.source).toContain("M05 D0");
        continue;
      }
      expect(code[0]).toMatch(/^assert\(#Checked == 1 OR #robot0\.Simulated == 1, "/);
      // A project variable the Control panel ticks, not a line the program would reset.
      expect(plan.vars.find((v) => v.name === "Checked")).toEqual({ name: "Checked", value: { type: "number", value: 0 }, persistent: true });
    }
  });

  it("keep every taught point, and the lift above it, inside the reach of every robot", () => {
    for (const profile of mockProfiles.filter((p) => p.kind === "robot" && p.workspace)) {
      const robot: PlanRobot = { id: "robot0", workspace: profile.workspace, tools: profile.tools };
      for (const template of CELL_TEMPLATES) {
        if (template === "feeder" && profile.id !== FEEDER_PROFILE) continue;
        const vision = template === "sort" ? { ...PRACTICE.table, kinds: unnamedKinds(translator("en"), MAX_KINDS) } : visionFor(template);
        expect(answersProblem(template, DEFAULT_ANSWERS, profile.workspace), `${profile.id} ${template}`).toBeNull();
        const plan = buildPlan(template, translator("en"), robot, DEFAULT_ANSWERS, vision);
        for (const point of pointsOf(plan)) {
          expect(reachable(point, profile.workspace!, 30), `${profile.id} ${template} ${JSON.stringify(point)}`).toBe(true);
        }
      }
    }
  });

  it("give every kind of part its own bin", () => {
    const spots = binSpots(4, deltaX3.workspace);
    expect(new Set(spots.map((p) => `${p.x},${p.y}`)).size).toBe(4);
    // Away from the middle of the table, where the camera looks.
    for (const spot of spots) expect(spot.y).toBeLessThan(-0.5 * 170);
    const plan = buildPlan("sort", translator("en"), deltaX3, DEFAULT_ANSWERS, PRACTICE.table);
    for (const [i, kind] of PRACTICE.table.kinds.entries()) {
      expect(plan.program.source).toContain(`#VisionItems.P.Type == ${kind.type}\n`);
      expect(plan.program.source).toMatch(new RegExp(`#Bin = #Bin${i + 1} +; ${kind.name}`));
    }
  });

  it("refuse a tray that does not fit", () => {
    const ws = deltaX3.workspace;
    expect(answersProblem("tray", { ...DEFAULT_ANSWERS, rows: 0 }, ws)).toBe("templates.problem.traySize");
    expect(answersProblem("tray", { ...DEFAULT_ANSWERS, rows: 1, columns: 1 }, ws)).toBe("templates.problem.trayOne");
    expect(answersProblem("tray", { ...DEFAULT_ANSWERS, pitch: 2 }, ws)).toBe("templates.problem.pitch");
    expect(answersProblem("tray", { ...DEFAULT_ANSWERS, rows: 12, columns: 12, pitch: 40 }, ws)).toBe("templates.problem.trayReach");
    expect(answersProblem("sort", { ...DEFAULT_ANSWERS, kinds: 7 }, ws)).toBe("templates.problem.kinds");
    expect(answersProblem("pickPlace", DEFAULT_ANSWERS, ws)).toBeNull();
  });

  it("make the operator screen: one product, the count, the speed", () => {
    for (const template of CELL_TEMPLATES) {
      const plan = buildPlan(template, translator("en"), robotFor(template), DEFAULT_ANSWERS, visionFor(template));
      expect(plan.countVar).toBe("Made");
      expect(plan.operator.values[0].var).toBe("Made");
      expect(plan.operator.inputs.map((i) => i.var)).toEqual(["Speed"]);
      const speed = plan.vars.find((v) => v.name === "Speed")?.value;
      expect(speed?.type === "number" && speed.value >= 20 && speed.value <= 300).toBe(true);
      // The program reads the operator's speed and never sets it.
      expect(plan.program.source).toContain("F[#Speed]");
      expect(plan.program.source).not.toMatch(/^\s*#Speed\s*=/m);
      expect(plan.program.source).toContain("#Made = #Made + 1");
    }
  });

  it("keeps logo alignment opt-in and checks the directed pick and both wrist positions outside SYNC", () => {
    const camera = { ...PRACTICE.belt, job: "Belt" };
    for (const lang of languages) {
      const make = (logoReference?: number) => buildPlan("pack", translator(lang), d800, { ...DEFAULT_ANSWERS, logoReference }, camera);
      expect(make().program.source).not.toContain("G01 W");
      const plan = make(175);
      expect(plan.vars).toContainEqual({ name: "LogoReference", value: { type: "number", value: 175 }, persistent: true });
      const { source } = plan.program;
      expect(source).not.toContain("#Practice.");
      expect(source).toContain("#Checked == 1");
      const checks = [
        "G93", '#robot0.W != "robot0.W"', "G28", "#P.Directed == 1",
        "G01 W[#PickA]", "G93", "#robot0.W", "SYNC #P.Belt", "SYNC OFF",
        "G01 W0", "G93", "#robot0.W", "SYNC #S.Belt",
      ];
      let offset = 0;
      for (const check of checks) {
        const at = source.indexOf(check, offset);
        expect(at, check).toBeGreaterThanOrEqual(offset);
        offset = at + check.length;
      }
      expect(validateGScript(source).diagnostics.filter(d => d.code !== "GS2920")).toEqual([]);
      for (const ref of [-181, 181, NaN]) expect(() => make(ref)).toThrow();
    }
    expect(packingRig("delta-x-s-d400")).toBeNull();
    expect(() => buildPlan("pack", translator("en"), deltaX3, { ...DEFAULT_ANSWERS, logoReference: 0 }, camera)).toThrow();
  });

  it("indexes a stationary list with one drive owner and no carton tracking", () => {
    for (const language of languages) {
      const t = translator(language);
      for (const drive of ["practice", "conveyor", "plc"] as const) {
        const indexing = { ...indexingDefaults(drive === "practice"), drive, rows: 2, columns: 3, timeout: 12 };
        const plan = buildPlan("pack", t, d800, { ...DEFAULT_ANSWERS, indexing }, PRACTICE.belt);
        const source = plan.program.source;
        expect(source).toContain("#Checked == 1");
        expect(source).toContain("#Box.Count == 6");
        expect(source).toContain("waitUntil(#io0.Box == 0, 12000");
        expect(source).not.toContain("SYNC #S");
        expect(source).not.toContain("G01 W");
        expect(source).toMatch(/SELECT robot0[\s\S]*G28[\s\S]*waitUntil\(#io0.Box == 1[\s\S]*claimObject/);
        expect(source).toMatch(/G01 Z\[#TravelZ\]\s+G93\s+assert\(#abs\(#robot0.Z - #TravelZ\)[\s\S]*#Full = #Full \+ 1/);
        const box = plan.vars.find(v => v.name === "Box")!;
        expect(listPoints(box.value)).toHaveLength(6);
        expect(plan.more[0].source).toContain("captureAndDetect");
        expect(plan.more[0].source).not.toMatch(/M311|Advance|addCarton|waitSensor/);
        expect(!!plan.cartons).toBe(drive === "practice");
        expect(source.includes("io0 Advance=1")).toBe(drive === "plc");
        expect(source.includes("conveyor0 M311 28")).toBe(drive !== "plc");
        expect(source.includes("#io0.Stopped")).toBe(drive !== "practice");
        for (const program of [plan.program, ...plan.more]) {
          expect(validateGScript(program.source).diagnostics.filter(d => d.code !== "GS2920")).toEqual([]);
        }
      }
    }
  });

  it("uses a single carton geometry for marked practice and validates site signal names before generation", () => {
    const t = translator("en");
    const plan = buildPlan("pack", t, d800, { ...DEFAULT_ANSWERS, indexing: indexingDefaults(true),
      packing: { ...standardPack, outfeed: 20, rows: 2, columns: 3, length: 168 } }, PRACTICE.belt);
    expect(plan.program.source).toContain("conveyor0 M311 20");
    expect(plan.program.source).toContain("#Box.Count == 6");
    expect(plan.cartons?.speed).toBe(20);
    expect(plan.indexing).toMatchObject({ rows: 2, columns: 3, speed: 20 });
    const site = indexingDefaults(false);
    for (const patch of [{ timeout: 0 }, { timeout: 301 }, { speed: 0, drive: "conveyor" as const },
      { columns: 0 }, { rows: 1.5 }, { io: "robot0" }, { advance: "Advance=1" },
      { stopped: "bOx" }, { present: "Simulated" }, { present: "Box\nG28" }]) {
      expect(() => buildPlan("pack", t, d800, { ...DEFAULT_ANSWERS,
        indexing: { ...site, ...patch } }, PRACTICE.belt)).toThrow();
    }
    const custom = buildPlan("pack", t, d800, { ...DEFAULT_ANSWERS, logoReference: 12,
      indexing: { ...site, drive: "conveyor", io: "io2", conveyor: "conveyor1", speed: 60,
        present: "Carton", stopped: "AtRest" } }, PRACTICE.belt);
    expect(custom.program.source).toContain("conveyor1 M311 60");
    expect(custom.program.source).toContain("#io2.Carton == 1 AND #io2.AtRest == 1");
    expect(custom.program.source).toContain("G01 W0");
  });


  it("straightens a plain rectangle by its edges, never by a printed end", () => {
    const camera = { ...PRACTICE.belt, job: "Belt" };
    for (const lang of languages) {
      const make = (pouchAngle?: number | null) => buildPlan("pack", translator(lang), d800, { ...DEFAULT_ANSWERS, pouchAngle }, camera);
      const plan = make(90);
      const { source } = plan.program;
      expect(plan.vars).toContainEqual({ name: "PouchAngle", value: { type: "number", value: 90 }, persistent: true });
      expect(source).not.toMatch(/Directed|LogoReference/);
      expect(source).toMatch(/#P\.AngleKnown == 1[\s\S]*#PickA = #P\.A - #PouchAngle[\s\S]*#PickA > 90[\s\S]*- 180[\s\S]*#PickA < -90[\s\S]*\+ 180[\s\S]*G01 W\[#PickA\][\s\S]*SYNC #P\.Belt[\s\S]*SYNC OFF[\s\S]*G01 W0/);
      expect(validateGScript(source).diagnostics.filter(d => d.code !== "GS2920")).toEqual([]);
      for (const bad of [-91, 91, NaN, null]) expect(() => make(bad)).toThrow();
    }
    expect(answersProblem("pack", { ...DEFAULT_ANSWERS, pouchAngle: 0, logoReference: 0 }, d800.workspace)).toBe("templates.pack.angleRange");
    expect(() => buildPlan("pack", translator("en"), deltaX3, { ...DEFAULT_ANSWERS, pouchAngle: 0 }, camera)).toThrow();
  });

  it("crosses above the rim of the carton and never at a height of its own", () => {
    for (const lang of languages) {
      for (const indexing of [undefined, indexingDefaults(false)]) {
        const carton: Carton = { practice: false, depth: 120, layers: 1, thickness: 10 };
        const plan = buildPlan("pack", translator(lang), d800, { ...DEFAULT_ANSWERS, indexing, carton }, PRACTICE.belt);
        const { source } = plan.program;
        expect(plan.vars).toContainEqual({ name: "CartonDepth", value: { type: "number", value: 120 }, persistent: true });
        expect(source).toContain("#TravelZ = #max(#PartZ, #Box.0.Z + #CartonDepth) + #Lift");
        expect(source).toContain(`assert(#TravelZ <= ${d800.workspace!.zMax}, `);
        // Every move across, belt to carton and back, is at the travel height. Only the short
        // way to a part is lower, and it starts from a wait over the belt.
        const across = source.split("\n").filter(l => /G01 X\[/.test(l));
        const toPart = across.filter(l => l.includes("X[#P.X]"));
        expect(toPart).toEqual([expect.stringContaining("Z[#PartZ + #Lift]")]);
        for (const move of across.filter(l => !toPart.includes(l))) expect(move).toContain("Z[#TravelZ]");
        const wait = /IF #TravelZ > #PartZ \+ #Lift\s+G01 X\[\(#BeltFrom\.X \+ #BeltTo\.X\) \/ 2\] Y\[\(#BeltFrom\.Y \+ #BeltTo\.Y\) \/ 2\] Z\[#TravelZ\][^\n]*\s+G01 Z\[#PartZ \+ #Lift\]\s+ENDIF/g;
        expect(source.match(wait)).toHaveLength(indexing ? 1 : 2);
        // Following the belt never takes the climb over the rim along.
        expect(source).toMatch(/M03[^\n]*\s+G04 P100\s+G01 Z\[#PartZ \+ #Lift\]\s+SYNC OFF[^\n]*\s+G01 Z\[#TravelZ\]/);
        // The placeholder leaves room to rise clear of the rim.
        const box = listPoints(plan.vars.find(v => v.name === "Box")!.value)!;
        for (const place of box) expect(inside(d800.workspace!, place.x, place.y, place.z + 120 + 30)).toBe(true);
      }
    }
  });

  it("knows how high a robot can travel everywhere it reaches", () => {
    const deltas = mockProfiles.filter(p => p.geometry && p.workspace);
    expect(deltas.length).toBeGreaterThanOrEqual(5);
    for (const { id, geometry, workspace } of deltas) {
      const top = travelTop(workspace!, geometry);
      for (let r = 0; r <= workspace!.radius; r += workspace!.radius / 25) {
        for (let a = 0; a < 360; a += 7) {
          const at = { x: r * Math.cos(a * Math.PI / 180), y: r * Math.sin(a * Math.PI / 180), z: top };
          const angles = armAngles(geometry!, platformAt(at, geometry!.zOffset));
          expect(Math.min(...angles!), `${id} ${r} ${a}`).toBeGreaterThan(geometry!.thetaMin! - 0.3);
        }
      }
      // The flat practice carton of every model stays below it.
      expect(answersProblem("pack", DEFAULT_ANSWERS, workspace!, geometry), id).toBeNull();
    }
    const top = (id: string) => { const p = mockProfiles.find(p => p.id === id)!; return travelTop(p.workspace!, p.geometry); };
    expect(top("delta-x-s-d800")).toBe(d800.workspace!.zMax);
    expect(top("delta-x-3")).toBeLessThan(deltaX3.workspace!.zMax - 30);
    // The simulator refused this one on its way up: Z-317 is inside the workspace, not in reach.
    expect(answersProblem("pack", { ...DEFAULT_ANSWERS, carton: { ...cartonDefaults(true), depth: 40 } }, deltaX3.workspace, deltaX3.geometry)).toBe("templates.carton.reach");
    expect(travelTop(deltaX3.workspace!)).toBe(deltaX3.workspace!.zMax);
  });

  it("asks for the depth of a real carton and refuses one the robot cannot clear or fill", () => {
    const check = (patch: Partial<Carton>, indexed = true, practice = false) => answersProblem("pack", { ...DEFAULT_ANSWERS,
      indexing: indexed ? indexingDefaults(practice) : undefined, carton: { ...cartonDefaults(practice), ...patch } }, d800.workspace);
    expect(check({})).toBe("templates.carton.need");
    expect(check({}, true, true)).toBeNull();
    expect(check({ depth: 0 })).toBeNull();
    expect(check({ depth: 150, layers: 10, thickness: 15 })).toBeNull();
    expect(check({ depth: 149, layers: 10, thickness: 15 })).toBe("templates.carton.stack");
    expect(check({ depth: 150, layers: 2 }, false)).toBe("templates.carton.indexed");
    for (const bad of [{ depth: -1 }, { depth: 501 }, { depth: 100, layers: 0 }, { depth: 100, layers: 1.5 }, { depth: 100, layers: null },
      { depth: 100, layers: 2, thickness: 0 }, { depth: 100, layers: 2, thickness: null }]) expect(check(bad)).toBe("templates.carton.range");
    // 240 mm of vertical travel. The practice cartons cannot be lowered to make room.
    expect(check({ depth: 200 })).toBeNull();
    expect(check({ depth: 230 })).toBe("templates.carton.reach");
    expect(check({ depth: 60 }, true, true)).toBeNull();
    expect(check({ depth: 80 }, true, true)).toBe("templates.carton.reach");
  });

  it("stacks layers on a carton that stands still and picks between two taught corners", () => {
    const plan = buildPlan("pack", translator("en"), d800, { ...DEFAULT_ANSWERS, indexing: { ...indexingDefaults(false), rows: 2, columns: 3 },
      carton: { practice: false, depth: 100, layers: 4, thickness: 12 } }, PRACTICE.belt);
    const { source } = plan.program;
    const value = (name: string) => plan.vars.find(v => v.name === name)?.value;
    expect(value("Layers")).toEqual({ type: "number", value: 4 });
    expect(value("PartThickness")).toEqual({ type: "number", value: 12 });
    expect(value("PackingCapacity")).toEqual({ type: "number", value: 24 });
    // The list keeps one layer: teaching three corners stays enough.
    expect(listPoints(value("Box")!)).toHaveLength(6);
    expect(source).toMatch(/FOR #Layer = 0 TO \(#Layers - 1\)[\s\S]*FOR EACH #Slot IN #Box[\s\S]*#SlotZ = #Slot_current_Z \+ #Layer \* #PartThickness[\s\S]*G01 Z\[#SlotZ\]/);
    expect(source).toContain('claimObject("Belt practice", #P, "robot0", #BeltFrom.X, #BeltTo.X, #BeltFrom.Y, #BeltTo.Y)');
    expect(source).toMatch(/IF #Idle == 500\s+logMessage\("/);
    const moving = buildPlan("pack", translator("en"), d800, DEFAULT_ANSWERS, PRACTICE.belt);
    expect(moving.vars.some(v => v.name === "Layers")).toBe(false);
  });

  it("are the plans that the core's tests set up and run", async () => {
    // `crates/deltax-core/tests/templates.rs` puts these plans into a project the way the
    // wizard does and runs them on the simulators. After changing what a template writes,
    // regenerate them with
    //   UPDATE_FIXTURES=1 npx vitest run src/features/templates/plan.test.ts
    const text = (template: CellTemplateId) => `${JSON.stringify(saved(template), null, 2)}\n`;
    const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
    const pouches = (profile: string, indexed = false) => {
      const rig = packingRig(profile)!;
      const robot = { ...mockProfiles.find(p => p.id === profile)!, id: "robot0", profile };
      const station = (drive: "plc" | "conveyor") => buildPlan("pack", translator("en"), robot,
        { ...DEFAULT_ANSWERS, logoReference: 0, indexing: { ...indexingDefaults(false), drive, timeout: 2 } },
        { ...PRACTICE.belt, job: "Belt" });
      return JSON.stringify({
        model: rig.model, profile, robot: robot.id,
        options: { extraAxes: 1, tableZ: rig.tableZ }, practice: "belt", kinds: [],
        camera: pouchCamera("sim:belt", standardPack), ...standardPack,
        // Run the site programs on the same simulator with independent PLC inputs.
        direct: indexed ? station("conveyor") : undefined,
        site: indexed ? station("plc") : profile === d800.profile ? buildPlan("pack", translator("en"), robot,
          { ...DEFAULT_ANSWERS, logoReference: 180 }, { ...PRACTICE.belt, job: "Belt" }) : undefined,
        plan: buildPlan("pack", translator("en"), robot, { ...DEFAULT_ANSWERS, packing: standardPack,
          indexing: indexed ? indexingDefaults(true) : undefined }, PRACTICE.belt),
      }, null, 2) + "\n";
    };
    // Plain pouches in two layers. The rim is higher than the usual lift above a place.
    const layers = () => {
      const rig = packingRig(d800.profile)!;
      const indexing = indexingDefaults(true);
      return JSON.stringify({
        model: rig.model, profile: d800.profile, robot: d800.id,
        options: { extraAxes: 1, tableZ: rig.tableZ }, practice: "belt", kinds: [],
        camera: pouchCamera("sim:belt", standardPack), ...standardPack, edges: true,
        plan: buildPlan("pack", translator("en"), d800, { ...DEFAULT_ANSWERS, packing: standardPack, pouchAngle: 0, indexing,
          carton: { practice: true, depth: 40, layers: 2, thickness: 10 } }, PRACTICE.belt),
      }, null, 2) + "\n";
    };
    const examples = { pouches: pouches(FEEDER_PROFILE), pouchesD800: pouches(d800.profile),
      indexedD800: pouches(d800.profile, true), layersD800: layers() };
    if (env.UPDATE_FIXTURES) {
      // @ts-expect-error -- no Node type definitions in this project; this runs under vitest only
      const { writeFileSync } = await import("node:fs");
      const dir = new URL("../../../fixtures/templates/", import.meta.url);
      for (const [name, value] of Object.entries(examples)) writeFileSync(new URL(`${name}.json`, dir), value);
      for (const template of CELL_TEMPLATES) writeFileSync(new URL(`${template}.json`, dir), text(template));
      return;
    }
    for (const [name, value] of Object.entries(examples)) expect(fixtures[`../../../fixtures/templates/${name}.json`]).toBe(value);
    for (const template of CELL_TEMPLATES) {
      expect(fixtures[`../../../fixtures/templates/${template}.json`], template).toBe(text(template));
    }
  });
});
