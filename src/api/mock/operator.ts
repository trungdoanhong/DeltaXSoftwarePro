// Mock backend slice: the operator screen's setup, kept per project in `localStorage` like
// the layout, with the same checks as the core (`crates/deltax-core/src/operator.rs`).
// OWNER: ui-operator.

import type { OperatorInput, OperatorProduct, OperatorSetup, ProgramMeta } from "../types";
import { noteChangeover, noteRunStarted, noteStop } from "./production";
import { programsMock } from "./programs";
import { readJson, writeJson } from "./project/storage";
import { db, emit, fail, type OperatorApi } from "./state";
import { mockJobById } from "./vision";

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

/** A product stored before products had codes and jobs. */
const filled = (p: OperatorProduct): OperatorProduct => ({ ...p, code: p.code ?? "", jobs: p.jobs ?? [] });

function load(): Stored {
  const stored = readJson<Partial<Stored>>(key());
  const setup = { ...emptyOperatorSetup(), ...(stored?.setup ?? {}) };
  return {
    setup: { ...setup, products: setup.products.map(filled) },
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
  const codes = new Set<string>();
  setup.products = setup.products.map((p) => {
    const f = filled(p);
    return { ...f, name: f.name.trim(), code: f.code.trim(), jobs: f.jobs.map((j) => ({ ...j, role: j.role.trim() })) };
  });
  for (const product of setup.products) {
    if (!product.name) fail("invalidArgument", "Every product needs a name.");
    if (names.has(product.name.toLowerCase())) fail("invalidArgument", `Two products are called “${product.name}”.`);
    names.add(product.name.toLowerCase());
    if (product.programs.length === 0) fail("invalidArgument", `“${product.name}” starts no program: choose at least one.`);
    product.programs.forEach((id, n) => {
      if (!programs.some((p) => p.id === id)) fail("notFound", `program ${id}`);
      if (product.programs.indexOf(id) !== n) fail("invalidArgument", `“${product.name}” lists a program twice.`);
    });
    if (product.code.length > 60) fail("invalidArgument", `The code of “${product.name}” is longer than 60 characters.`);
    if (product.code && codes.has(product.code.toLowerCase())) fail("invalidArgument", `Two products have the code “${product.code}”.`);
    if (product.code) codes.add(product.code.toLowerCase());
    if (product.jobs.length > 8) fail("invalidArgument", `“${product.name}” names more than 8 Vision jobs.`);
    const roles = new Set<string>();
    for (const job of product.jobs) {
      if (!job.role) fail("invalidArgument", `A Vision job of “${product.name}” has no name for the programs.`);
      if (job.role.length > 60) fail("invalidArgument", `“${job.role}” is longer than 60 characters.`);
      if (!job.job.trim()) fail("invalidArgument", `“${job.role}” of “${product.name}” names no Vision job.`);
      if (roles.has(job.role.toLowerCase())) fail("invalidArgument", `“${product.name}” names two Vision jobs for “${job.role}”.`);
      roles.add(job.role.toLowerCase());
      if (!mockJobById(job.job)) fail("notFound", `the Vision job “${job.job}” of “${product.name}” names for “${job.role}” not found`);
    }
    if (product.id) {
      if (ids.has(product.id)) fail("invalidArgument", `Two products have the id ${product.id}.`);
      ids.add(product.id);
    }
  }
  const allRoles = new Map<string, string>();
  for (const p of setup.products) for (const j of p.jobs) if (!allRoles.has(j.role.toLowerCase())) allRoles.set(j.role.toLowerCase(), j.role);
  for (const product of setup.products) {
    for (const [lower, shown] of allRoles) {
      if (!product.jobs.some((j) => j.role.toLowerCase() === lower)) {
        fail("invalidArgument", `“${product.name}” names no Vision job for “${shown}”: every product names one for each.`);
      }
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

/** The Vision job (its id) the product chosen now names for `role`; null when it is no role. */
export function roleJob(role: string): string | null {
  const { setup } = load();
  const product = setup.products.find((p) => p.id === setup.product);
  const wanted = role.trim().toLowerCase();
  return product?.jobs.find((j) => j.role.toLowerCase() === wanted)?.job ?? null;
}

/** Choose the product, as the core does for every door: while the cell runs, only one that
 * runs the same programs (the run ends as a changeover). */
async function select(id: string): Promise<OperatorSetup> {
  const stored = load();
  const next = stored.setup.products.find((p) => p.id === id) ?? fail("notFound", `product ${id}`);
  if (stored.setup.product === id) return view(stored);
  const { list } = await runList();
  const busy = list.some((p) => running(p.id));
  if (busy) {
    const now = new Set(list.map((p) => p.id));
    const same = now.size === new Set(next.programs).size && next.programs.every((p) => now.has(p));
    if (!same) fail("busy", `Stop the cell before choosing “${next.name}”: it runs other programs.`);
  }
  const saved = save({ ...stored, setup: { ...stored.setup, product: id } });
  if (busy) noteChangeover([...list.map((p) => p.id)], { id: next.id, name: next.name });
  emit({ kind: "operator" });
  return saved;
}

/** `selectProduct`: the product by its name, its code or its number (from 1). */
export async function selectProductBy(key: string | number): Promise<void> {
  const { setup } = load();
  let product: OperatorProduct | undefined;
  if (typeof key === "number") {
    product = setup.products[key - 1] ?? fail("notFound", `product ${key}: the project has ${setup.products.length}`);
  } else {
    const k = key.trim().toLowerCase();
    product =
      setup.products.find((p) => p.id === key.trim()) ??
      setup.products.find((p) => p.name.toLowerCase() === k) ??
      setup.products.find((p) => p.code !== "" && p.code.toLowerCase() === k) ??
      fail("invalidArgument", `No product has the name or the code “${key}”.`);
  }
  await select(product.id);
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
    return select(id);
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
