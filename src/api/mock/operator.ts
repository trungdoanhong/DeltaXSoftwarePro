// Mock backend slice: the operator screen's setup, kept per project in `localStorage` like
// the layout, with the same checks as the core (`crates/deltax-core/src/operator.rs`).
// OWNER: ui-operator.

import type { OperatorInput, OperatorSetup, ProgramMeta } from "../types";
import { noteRunStarted, noteStop } from "./production";
import { programsMock } from "./programs";
import { readJson, writeJson } from "./project/storage";
import { db, fail, type OperatorApi } from "./state";

interface Stored {
  setup: OperatorSetup;
  pin: string | null;
}

export function emptyOperatorSetup(): OperatorSetup {
  return {
    title: "",
    products: [],
    product: null,
    values: [],
    inputs: [],
    camera: null,
    openAtStart: false,
    hasPin: false,
  };
}

const key = () => `deltax.mock.operator:${db.project.path}`;

function load(): Stored {
  const stored = readJson<Partial<Stored>>(key());
  return {
    setup: { ...emptyOperatorSetup(), ...(stored?.setup ?? {}) },
    pin: typeof stored?.pin === "string" ? stored.pin : null,
  };
}

function save(stored: Stored): OperatorSetup {
  writeJson(key(), stored);
  return view(stored);
}

function view(stored: Stored): OperatorSetup {
  return { ...stored.setup, hasPin: stored.pin !== null };
}

const ACTIVE = new Set(["validating", "running", "waitingForDevice", "waitingForTimer", "waitingForCondition", "stopping"]);
const running = (id: string) => ACTIVE.has(db.workers.get(id)?.state ?? "idle");

/** The same rules as the core; returns the setup to store. */
export function checkedSetup(next: OperatorSetup, programs: ProgramMeta[]): OperatorSetup {
  const setup: OperatorSetup = { ...emptyOperatorSetup(), ...next, title: next.title.trim(), hasPin: false };
  if (setup.title.length > 100) fail("invalidArgument", "The title is longer than 100 characters.");
  if (setup.products.length > 20) fail("invalidArgument", "At most 20 products.");
  const ids = new Set<string>();
  const names = new Set<string>();
  setup.products = setup.products.map((p) => ({ ...p, name: p.name.trim() }));
  for (const product of setup.products) {
    if (!product.name) fail("invalidArgument", "Every product needs a name.");
    if (names.has(product.name.toLowerCase())) fail("invalidArgument", `Two products are called “${product.name}”.`);
    names.add(product.name.toLowerCase());
    if (product.programs.length === 0) fail("invalidArgument", `“${product.name}” starts no program: choose at least one.`);
    product.programs.forEach((id, n) => {
      if (!programs.some((p) => p.id === id)) fail("notFound", `program ${id}`);
      if (product.programs.indexOf(id) !== n) fail("invalidArgument", `“${product.name}” lists a program twice.`);
    });
    if (product.id) {
      if (ids.has(product.id)) fail("invalidArgument", `Two products have the id ${product.id}.`);
      ids.add(product.id);
    }
  }
  let n = 1;
  for (const product of setup.products) {
    if (product.id) continue;
    while (ids.has(`product-${n}`)) n++;
    product.id = `product-${n}`;
    ids.add(product.id);
  }
  if (!setup.product || !ids.has(setup.product)) setup.product = setup.products[0]?.id ?? null;
  if (setup.values.length > 24) fail("invalidArgument", "At most 24 values to show.");
  setup.values = setup.values.map((v) => ({ var: v.var.trim(), label: v.label.trim(), unit: v.unit.trim() }));
  if (setup.values.some((v) => !v.var)) fail("invalidArgument", "Every value to show needs a variable.");
  if (setup.inputs.length > 12) fail("invalidArgument", "At most 12 values to change.");
  const vars = new Set<string>();
  setup.inputs = setup.inputs.map((i) => ({ ...i, var: i.var.trim(), label: i.label.trim(), unit: i.unit.trim() }));
  for (const input of setup.inputs) {
    if (!input.var) fail("invalidArgument", "Every value to change needs a variable.");
    if (vars.has(input.var)) fail("invalidArgument", `${input.var} is in the values to change twice.`);
    vars.add(input.var);
    if (!Number.isFinite(input.min) || !Number.isFinite(input.max) || input.min >= input.max) {
      fail("invalidArgument", `${input.var}: the smallest value must be below the largest.`);
    }
    if (input.step !== null && !(Number.isFinite(input.step) && input.step > 0)) {
      fail("invalidArgument", `${input.var}: the step must be more than 0.`);
    }
  }
  if (setup.camera !== null && !setup.camera.trim()) setup.camera = null;
  return setup;
}

/** Whether the operator may give `input` this value; the core's message when not. */
export function inputProblem(input: OperatorInput, value: number): string | null {
  const name = input.label || input.var;
  if (!Number.isFinite(value) || value < input.min || value > input.max) {
    return `${name} must be between ${input.min} and ${input.max}.`;
  }
  if (input.step !== null) {
    const steps = (value - input.min) / input.step;
    if (Math.abs(steps - Math.round(steps)) > 1e-6) return `${name} must go in steps of ${input.step}.`;
  }
  return null;
}

/** The programs Run starts: the chosen product's, else the start list. */
async function runList(): Promise<{ list: ProgramMeta[]; what: string }> {
  const { setup } = load();
  const product = setup.products.find((p) => p.id === setup.product);
  if (!product) return { list: await programsMock.projectStartList(), what: "Run" };
  const list = product.programs.map((id) => {
    const doc = db.programs.get(id);
    if (!doc) fail("notFound", `program ${id} of “${product.name}”: it is no longer in the project`);
    return doc.meta;
  });
  return { list, what: `“${product.name}”` };
}

export const operatorMock: OperatorApi = {
  async operatorSetup() {
    return view(load());
  },

  async setOperatorSetup(next) {
    const stored = load();
    const programs = [...db.programs.values()].map((d) => d.meta);
    return save({ ...stored, setup: checkedSetup(next, programs) });
  },

  async setOperatorPin(pin) {
    if (pin !== null && !/^[0-9]{4,8}$/.test(pin)) fail("invalidArgument", "The PIN must be 4 to 8 digits.");
    return save({ ...load(), pin });
  },

  async checkOperatorPin(pin) {
    const { pin: stored } = load();
    return stored === null || stored === pin;
  },

  async operatorSelectProduct(id) {
    const stored = load();
    if (!stored.setup.products.some((p) => p.id === id)) fail("notFound", `product ${id}`);
    const { list } = await runList();
    if (list.some((p) => running(p.id))) fail("busy", "Stop the cell before choosing another product.");
    return save({ ...stored, setup: { ...stored.setup, product: id } });
  },

  async operatorRun() {
    const { list, what } = await runList();
    if (list.length === 0) fail("invalidArgument", "Nothing is set to run yet: the engineer chooses the programs first.");
    const problems: string[] = [];
    for (const meta of list) {
      if (running(meta.id)) problems.push(`“${meta.name}” is running`);
      const device = meta.defaultDevice ? db.devices.get(meta.defaultDevice) : undefined;
      if (meta.defaultDevice && !device) problems.push(`“${meta.name}” is set to a device the project no longer has`);
      if (device && device.connection !== "connected") {
        const line = `${device.config.name} is not connected`;
        if (!problems.includes(line)) problems.push(line);
      }
    }
    if (problems.length) {
      fail(problems.some((p) => p.endsWith("is running")) ? "busy" : "notConnected", `${what} did not start: ${problems.join("; ")}.`);
    }
    const started = [];
    for (const meta of list) started.push(await programsMock.runProgram(meta.id));
    const { setup } = load();
    const product = setup.products.find((p) => p.id === setup.product);
    noteRunStarted(product ? { id: product.id, name: product.name } : null, list.map((p) => p.id), "operator");
    return started;
  },

  async operatorStop() {
    const { list } = await runList();
    noteStop(list.map((p) => p.id), "operator", false);
    for (const meta of list) if (running(meta.id)) await programsMock.stopProgram(meta.id);
  },

  async operatorSetValue(variable, value) {
    const input = load().setup.inputs.find((i) => i.var === variable);
    if (!input) fail("permissionDenied", `${variable} is not one of the values the operator may change.`);
    const problem = inputProblem(input, value);
    if (problem) fail("invalidArgument", problem);
    const persistent = db.vars.get(variable)?.persistent ?? true;
    await programsMock.setVar(variable, { type: "number", value }, persistent);
  },
};
