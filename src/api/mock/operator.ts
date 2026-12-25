// Operator commands use the same product selection and jobs as the script runner.
import { checkedSetup, inputProblem, load, running, runList, save, select, view } from "./operatorProducts";
import { noteRunStarted, noteStop } from "./production";
import { programsMock, refuseList } from "./programs";
import { db, fail, type OperatorApi } from "./state";

export const operatorMock: OperatorApi = {
  async operatorSetup() {
    return view(load());
  },

  async setOperatorSetup(next) {
    const stored = load();
    const programs = [...db.programs.values()].map((d) => d.meta);
    const now = stored.setup.revision ?? 0;
    if ((next.revision ?? 0) !== now) fail("conflict", `the operator setup is at revision ${now}, not ${next.revision ?? 0}: it was saved by someone else`);
    const setup = checkedSetup(next, programs);
    const busy = runList().list.filter((p) => running(p.id));
    const chosen = setup.products.find((p) => p.id === stored.setup.product);
    if (busy.length && !(stored.setup.products.length ? busy.every((p) => chosen?.programs.includes(p.id)) : setup.products.length === 0))
      fail("busy", "Stop the cell before changing the programs Run starts.");
    if (JSON.stringify(setup) === JSON.stringify({ ...stored.setup, hasPin: false })) return view(stored);
    return save({ ...stored, setup: { ...setup, revision: now + 1 } });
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
    const { list, what } = runList();
    if (list.length === 0) fail("invalidArgument", "Nothing is set to run yet: the engineer chooses the programs first.");
    refuseList(list, what);
    const started = [];
    for (const meta of list) started.push(await programsMock.runProgram(meta.id));
    const { setup } = load();
    const product = setup.products.find((p) => p.id === setup.product);
    noteRunStarted(product ? { id: product.id, name: product.name } : null, list.map((p) => p.id), "operator");
    return started;
  },

  async operatorStop() {
    const { list } = runList();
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
