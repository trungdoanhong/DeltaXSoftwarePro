import { api } from "../../../api";
import { projectKey, observeTask } from "../../../workspace/tasks";
import { restore, save, type Mode } from "../progress";
import { courseKey, ids, samples, tcp } from "./course";

export const resultKey = (session: string) => courseKey + "." + session;

export function resumeElbot(session: string, step?: number, mode?: Mode) {
  const key = resultKey(session);
  const prior = restore(key, ids);
  const next = { ...prior, step: step ?? prior.step, mode: mode ?? prior.mode };
  save(key, next);
  observeTask(session, next.step, next.mode === "solo" ? { solo: "yes" } : {});
}

// Only a new, empty practice project reaches this branch of the wizard.
// Never add a device to the project from which Academy was opened.
export async function createElbotLab(session: string, id: number) {
  const current = async () => projectKey(await api.projectInfo()) === session;
  if (!await current()) return;
  const sim = await api.startDemo("elbot");
  if (!await current() || sim.config.profile !== "elbot" || sim.config.link.type !== "simulated") return;
  await api.updateDevice({ ...sim.config, options: { ...sim.config.options,
    endEffector: "vacuum", toolLength: id > 4 ? tcp : null } });
  if (id >= 7) for (const [name, value] of Object.entries(samples(id))) {
    if (!await current()) return;
    await api.setVar(name, value, true);
  }
  if (!await current()) return;
  await api.setVar("ElbotAcademy", { type: "number", value: 1 }, true);
  return await current() ? sim : undefined;
}
