// Operator commands use the same product selection and jobs as the script runner.
import { checkedSetup, inputProblem, load, running, runList, save, select, view } from "./operatorProducts";
import { noteRunStarted, noteStop } from "./production";
import { programsMock } from "./programs";
import { db, fail, type OperatorApi } from "./state";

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
    const { list, what } = runList();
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
