import { describe, expect, it } from "vitest";
import { controlBlock, motionBlock } from "../../panels/control/guard";
import { readinessHint } from "../workbench/readiness";
import type { CameraInfo, CellState, DeviceInfo, OperatorSetup, ProgramMeta, WorkerInfo, WorkerState } from "../../api/types";
import {
  detectNames,
  elapsed,
  inputProblem,
  nudgeInput,
  nudgeStep,
  operatorView,
  runList,
  setupProblems,
  showValue,
  type ViewInput,
} from "./model";

const ready: CellState = { mode: "ready", fault: null, quarantined: [], running: [] };

function program(id: string, device: string | null, startOrder?: number): ProgramMeta {
  return { id, name: id, file: `${id}.gscript`, defaultDevice: device, startOrder, revision: 1, updatedAt: 0 };
}

function robot(id: string, connected = true, homed: "homed" | "unknown" | "homing" = "homed", stopped = false): DeviceInfo {
  return {
    config: { id, name: id.toUpperCase() },
    connection: connected ? "connected" : "disconnected",
    state: {
      robot: { homed, position: null, positionTrusted: homed === "homed", stopped },
      conveyor: null,
      encoder: null,
      slider: null,
    },
  } as unknown as DeviceInfo;
}

function worker(program: string, state: WorkerState, startedAt = 1000): WorkerInfo {
  return { program, state, line: null, revision: 1, startedAt, finishedAt: null, error: null };
}

const setup = (over: Partial<OperatorSetup> = {}): OperatorSetup => ({
  title: "",
  products: [
    { id: "p1", name: "Round", programs: ["round"], code: "", jobs: [] },
    { id: "p2", name: "Square", programs: ["square", "belt"], code: "", jobs: [] },
  ],
  product: "p1",
  values: [],
  inputs: [],
  camera: null,
  openAtStart: false,
  hasPin: false,
  ...over,
});

const programs = {
  round: program("round", "r1"),
  square: program("square", "r1"),
  belt: program("belt", "b1", 1),
};

function input(over: Partial<ViewInput> = {}): ViewInput {
  return {
    setup: setup(),
    cell: ready,
    devices: [robot("r1"), { ...robot("b1"), state: { robot: null, conveyor: null, encoder: null, slider: null } } as DeviceInfo],
    programs,
    workers: {},
    requireHome: true,
    ...over,
  };
}

describe("what Run starts", () => {
  it("is the chosen product's programs, in order, else the start list", () => {
    expect(runList(setup({ product: "p2" }), programs).list.map((p) => p.id)).toEqual(["square", "belt"]);
    const none = runList(setup({ products: [], product: null }), programs);
    expect(none.product).toBeNull();
    expect(none.list.map((p) => p.id)).toEqual(["belt"]);
  });

  it("names programs that are no longer in the project", () => {
    const view = operatorView(input({ setup: setup({ products: [{ id: "p1", name: "Round", programs: ["gone"], code: "", jobs: [] }] }) }));
    expect(view.missing).toEqual(["gone"]);
    expect(view.phase).toBe("nothingToRun");
  });
});

describe("shared motion readiness", () => {
  it.each([
    ["unknown", false, false, null, null, "ready"],
    ["unknown", false, true, "notHomed", "op.phase.needsHome", "needsHome"],
    ["homed", true, false, "stopped", "wb.cell.stopped", "needsHome"],
    ["unknown", true, true, "stopped", "wb.cell.stopped", "needsHome"],
    ["homing", true, false, "homing", "control.homing", "homing"],
    ["homing", false, true, "homing", "control.homing", "homing"],
    ["homed", false, true, null, null, "ready"],
  ] as const)("reports %s, stopped=%s, requireHome=%s consistently", (home, stopped, requireHome, block, hint, phase) => {
    const devices = [robot("r1", true, home, stopped)];
    expect(motionBlock(controlBlock(null, stopped), home, requireHome)).toBe(block);
    expect(readinessHint(devices, requireHome)).toBe(hint);
    expect(operatorView(input({ devices, requireHome })).phase).toBe(phase);
    expect(motionBlock(controlBlock("fault", stopped), home, requireHome)).toBe("fault");
  });

  it("waits for a second robot before offering Home only for the stopped product robot", () => {
    const options = {
      setup: null, requireHome: false,
      programs: { a: program("a", "r1", 1), b: program("b", "r2", 2) },
      devices: [robot("r1", true, "homed", true), robot("r2", true, "homing"), robot("unused", true, "unknown", true)],
    };
    expect(operatorView(input(options)).phase).toBe("homing");
    options.devices[1] = robot("r2", true, "unknown");
    const view = operatorView(input(options));
    expect(view.phase).toBe("needsHome");
    expect(view.unhomed.map((d) => d.config.id)).toEqual(["r1"]);
    options.devices[0] = robot("r1");
    expect(operatorView(input(options)).phase).toBe("ready");
    expect(readinessHint(options.devices, false)).toBe("wb.cell.stopped");
  });
});

describe("the phase of the operator screen", () => {
  it("is ready when every device is connected and homed", () => {
    expect(operatorView(input()).phase).toBe("ready");
  });

  it("asks for Home before Run, unless the safety settings do not", () => {
    const devices = [robot("r1", true, "unknown")];
    const view = operatorView(input({ devices }));
    expect(view.phase).toBe("needsHome");
    expect(view.unhomed.map((d) => d.config.id)).toEqual(["r1"]);
    expect(operatorView(input({ devices, requireHome: false })).phase).toBe("ready");
    // A robot whose stop is latched must be homed again too.
    expect(operatorView(input({ devices: [robot("r1", true, "homed", true)] })).phase).toBe("needsHome");
  });

  it("requires recovery after STOP even if initial homing is optional", () => {
    for (const homed of ["homed", "unknown"] as const) {
      const devices = [robot("r1", true, homed, true)];
      const view = operatorView(input({ devices, requireHome: false }));
      expect(view.phase).toBe("needsHome");
      expect(view.unhomed).toEqual(devices);
    }
  });

  it("never offers Run or another Home while the selected robot is homing", () => {
    const d = robot("r1");
    d.state.robot!.homed = "homing";
    for (const requireHome of [true, false]) {
      const view = operatorView(input({ devices: [d], requireHome }));
      expect(view.phase).toBe("homing");
      expect(view.unhomed).toHaveLength(0);
    }
  });

  it("names the devices that are not connected before anything else", () => {
    const view = operatorView(input({ devices: [robot("r1", false, "unknown")] }));
    expect(view.phase).toBe("notConnected");
    expect(view.offline.map((d) => d.config.name)).toEqual(["R1"]);
  });

  it("shows running with the earliest start, and stopping while Stop ends them", () => {
    const run = operatorView(
      input({ setup: setup({ product: "p2" }), workers: { square: worker("square", "running", 5000), belt: worker("belt", "waitingForTimer", 3000) } }),
    );
    expect(run.phase).toBe("running");
    expect(run.startedAt).toBe(3000);
    const stopping = operatorView(input({ workers: { round: worker("round", "stopping") } }));
    expect(stopping.phase).toBe("stopping");
    // Programs of another product do not count.
    expect(operatorView(input({ workers: { square: worker("square", "running") } })).phase).toBe("ready");
  });

  it("keeps the program that stopped on an error until the next Run", () => {
    const failed: WorkerInfo = {
      ...worker("round", "failed"),
      finishedAt: 2000,
      line: 11,
      error: { code: "GSR1501", message: "No device is chosen for this line.", line: 11, severity: "error" },
    } as WorkerInfo;
    const view = operatorView(input({ workers: { round: failed } }));
    expect(view.phase).toBe("ready");
    expect(view.failure).toMatchObject({ program: { id: "round" }, line: 11, error: { message: "No device is chosen for this line." } });
    // Running again clears it; a program of another product does not count.
    expect(operatorView(input({ workers: { round: worker("round", "running") } })).failure).toBeNull();
    expect(operatorView(input({ workers: { square: { ...failed, program: "square" } } })).failure).toBeNull();
    // A run that was stopped or finished is not a failure.
    expect(operatorView(input({ workers: { round: worker("round", "completed") } })).failure).toBeNull();
  });

  it("is a fault whatever else is true", () => {
    const fault: CellState = {
      mode: "faulted",
      fault: { code: "timeout", message: "no reply", device: "r1", program: null, at: 1 },
      quarantined: ["r1"],
      running: [],
    };
    expect(operatorView(input({ cell: fault, workers: { round: worker("round", "running") } })).phase).toBe("fault");
    expect(operatorView(input({ cell: { ...fault, mode: "recovering" } })).phase).toBe("fault");
    expect(operatorView(input({ cell: { ...ready, mode: "recovering" } })).phase).toBe("ready");
  });
});

describe("what the operator reads", () => {
  it("groups numbers and adds the unit", () => {
    expect(showValue({ type: "number", value: 1245 }, "pcs", "en")).toBe("1,245 pcs");
    expect(showValue({ type: "number", value: 2.5 }, "", "en")).toBe("2.5");
    expect(showValue(undefined, "pcs", "en")).toBe("—");
    expect(showValue({ type: "bool", value: true }, "", "en")).toBe("✓");
  });

  it("writes the elapsed time", () => {
    expect(elapsed(65_000)).toBe("1:05");
    expect(elapsed(3_725_000)).toBe("1:02:05");
  });
});

describe("inputProblem", () => {
  const input = { var: "speed", label: "Speed", unit: "mm/s", min: 100, max: 500, step: 50 };
  it("accepts values on the steps within the limits", () => {
    expect(inputProblem(input, 100)).toBeNull();
    expect(inputProblem(input, 350)).toBeNull();
    expect(inputProblem(input, 500)).toBeNull();
    expect(inputProblem({ ...input, step: 0.1 }, 100.3)).toBeNull();
  });
  it("refuses values outside the limits, off the steps or not numbers", () => {
    expect(inputProblem(input, 99)).toBe("range");
    expect(inputProblem(input, 501)).toBe("range");
    expect(inputProblem(input, Number.NaN)).toBe("range");
    expect(inputProblem(input, 120)).toBe("step");
    expect(inputProblem({ ...input, step: null }, 120)).toBeNull();
  });
});

describe("− and + on a value", () => {
  const speed = { var: "speed", label: "Speed", unit: "mm/s", min: 20, max: 300, step: null };
  it("step by a round part of the range when the input has no steps", () => {
    expect(nudgeStep(speed)).toBe(10);
    expect(nudgeStep({ ...speed, min: 0, max: 1 })).toBe(0.05);
    expect(nudgeInput(speed, "100", 1)).toBe("110");
    expect(nudgeInput(speed, "100", -1)).toBe("90");
  });
  it("stay in the range", () => {
    expect(nudgeInput(speed, "295", 1)).toBe("300");
    expect(nudgeInput(speed, "300", 1)).toBe("300");
    expect(nudgeInput(speed, "25", -1)).toBe("20");
  });
  it("land on the input's own steps", () => {
    const steps = { ...speed, min: 100, max: 500, step: 50 };
    expect(nudgeInput(steps, "100", 1)).toBe("150");
    expect(nudgeInput(steps, "170", 1)).toBe("200");
    expect(nudgeInput(steps, "170", -1)).toBe("100");
    const fine = { ...speed, min: 0, max: 1, step: 0.1 };
    expect(nudgeInput(fine, "0.2", 1)).toBe("0.3");
  });
  it("start from an end when nothing readable is typed", () => {
    expect(nudgeInput(speed, "", 1)).toBe("20");
    expect(nudgeInput(speed, "abc", -1)).toBe("300");
    expect(nudgeInput(speed, "1,5", 1)).toBe("20");
  });
});

describe("what Run needs that is not set up", () => {
  const real = (id: string) => ({ ...robot(id), config: { id, name: id.toUpperCase(), link: { type: "serial", port: "COM3", baud: 115200 } } }) as unknown as DeviceInfo;
  const sim = (id: string) => ({ ...robot(id), config: { id, name: id.toUpperCase(), link: { type: "simulated", model: "x3" } } }) as unknown as DeviceInfo;
  const of = (...sources: string[]) => sources.map((source) => ({ meta: { id: "p", name: "P", defaultDevice: null } as unknown as ProgramMeta, source }));
  const guarded = 'assert(#Checked == 1 OR #robot0.Simulated == 1, "Check first")\nG28';

  it("reads the jobs a program looks with, not the ones in comments", () => {
    expect(detectNames('detect("Parts", "Found")\n; detect("Old")\n  detect(\'Top camera\')\ndetect("Parts")')).toEqual(["Parts", "Top camera"]);
  });

  it("finds a job without a camera, by its name or by a product's role", () => {
    const jobs = [
      { id: "j1", name: "Parts", camera: null },
      { id: "j2", name: "Lids", camera: "sim:practice" },
      { id: "j3", name: "Boxes", camera: null },
    ];
    const product = { id: "p", name: "P", programs: [], code: "", jobs: [{ role: "Top camera", job: "j3" }] };
    expect(setupProblems({ programs: of('detect("Parts")\ndetect("Lids")'), jobs, product: null, cameras: [], devices: [] })).toEqual([
      { kind: "noCamera", job: "Parts" },
    ]);
    expect(setupProblems({ programs: of('detect("Top camera")', 'detect("Top camera")'), jobs, product, cameras: [], devices: [] })).toEqual([
      { kind: "noCamera", job: "Boxes" },
    ]);
  });

  it("finds a camera that is listed as gone, of the job's own or one beside it", () => {
    const camera = (id: string, kind: CameraInfo["kind"], missing?: boolean): CameraInfo => ({ id, name: id.toUpperCase(), kind, missing });
    const jobs = [{ id: "j1", name: "Parts", camera: "usb:a", moreCameras: ["usb:b"] }];
    const ask = (cameras: CameraInfo[]) => setupProblems({ programs: of('detect("Parts")'), jobs, product: null, cameras, devices: [] });
    expect(ask([camera("usb:a", "usb"), camera("usb:b", "usb")])).toEqual([]);
    expect(ask([camera("usb:a", "usb"), camera("usb:b", "usb", true)])).toEqual([{ kind: "cameraMissing", job: "Parts", camera: "USB:B" }]);
    // The list of industrial cameras is of the last search: it does not say one is gone.
    expect(ask([camera("usb:a", "industrial", true), camera("usb:b", "usb")])).toEqual([]);
  });

  it("asks for the check of each program on a real robot only", () => {
    const meta = (checkedOn?: string[]) => ({ id: "pick", name: "Pick", defaultDevice: null, checkedOn }) as unknown as ProgramMeta;
    const ask = (source: string, device: DeviceInfo, checkedOn?: string[]) =>
      setupProblems({ programs: [{ meta: meta(checkedOn), source }], jobs: [], product: null, cameras: [], devices: [device] });
    expect(ask(guarded, sim("robot0"))).toEqual([]);
    expect(ask(guarded, real("robot0"))).toEqual([{ kind: "notChecked", program: "Pick", robot: "ROBOT0" }]);
    expect(ask(guarded, real("robot0"), ["robot0"])).toEqual([]);
    // Older programs answer in their own text, above the guard.
    expect(ask("#Checked = 0\n" + guarded, real("robot0"))).toHaveLength(1);
    expect(ask("#Checked = 1 ; done\n" + guarded, real("robot0"))).toEqual([]);
  });

  it("keeps Run back while something is not set up", () => {
    const problems = [{ kind: "noCamera" as const, job: "Parts" }];
    expect(operatorView(input({ problems })).phase).toBe("notSetUp");
    expect(operatorView(input({ problems })).problems).toEqual(problems);
    expect(operatorView(input({ problems: [] })).phase).toBe("ready");
  });
});
