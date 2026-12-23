// Expand single-arm programs with the browser interpreter, isolated from the mock
// project. Keep the original line number on every iteration for preview diagnostics.
import { tipAt } from "../../armPose";
import type { DeviceInfo, VarValue } from "../../types";
import { toolTip } from "../devices/armTool";
import { elbotPose } from "../devices/elbotArm";
import { ScriptError } from "./expr";
import { ToyRunner } from "./runner";

export interface MotionLine { line: number; text: string }

export async function motionTrace(source: string, robot: DeviceInfo, initial: Map<string, VarValue>) {
  const lines: MotionLine[] = [];
  const writes = new Map<string, VarValue>();
  let line = 1;
  const runner = new ToyRunner(source, {
    getVar: name => writes.get(name) ?? initial.get(name),
    setVar: (name, value) => { writes.set(name, value); },
    varNames: () => new Set([...initial.keys(), ...writes.keys()]),
    output: () => {},
    state: (_, n) => { if (n) line = n; },
    send: async (device, command) => {
      if (device && device !== robot.config.id) throw new ScriptError("GSR1501", "Expected one arm in this preview.");
      let text = command;
      // The browser estimates travel with line segments. Resolve an absolute
      // six-joint target to its TCP endpoint with the mock arm's kinematics.
      if (/^G0?7\b/i.test(command)) {
        const q = [..."XYZWUR"].map(axis => Number(new RegExp("\\b" + axis + "([-+.0-9]+)", "i").exec(command)?.[1]));
        if (!q.every(Number.isFinite)) throw new ScriptError("GSR1502", "The preview needs all six joint targets.");
        const flange = elbotPose(q);
        const tip = toolTip(robot.config.options);
        const p = tip ? tipAt(flange, tip) : flange;
        text = `G01 X${p.x} Y${p.y} Z${p.z} F200`;
      }
      lines.push({ line, text });
      return "Ok";
    },
  }, { traceMotion: true });
  const result = await runner.run();
  const variables = [...writes].map(([name, after]) => ({ name, before: initial.get(name), after }));
  return { lines, variables, result };
}
