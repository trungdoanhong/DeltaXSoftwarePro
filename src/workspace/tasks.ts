// Panels report completed UI actions without depending on any particular tutorial.
// Capture the observer before awaiting an operation. Late results cannot advance another task.
import { create } from "zustand";
import type { DryRunReport, ProjectInfo } from "../api/types";
import { useApp } from "../store/app";

export const projectKey = (p: ProjectInfo) => JSON.stringify([p.path, p.createdAt]);
export const runKey = (worker: { program: string; startedAt: number | null }) =>
  JSON.stringify([worker.program, worker.startedAt]);
export type TaskFact = "driveRead" | "anglesRead" | "home" | "ready" | "baseStep" | "inputs" | "pinOn" | "pinOff" |
  "taught" | "traySaved" | "reconciled" | "runProof" |
  "qualified" | "table" | "assembled" | "inspected" | "rejected" | "solo" | "jog" | "retry" | "visionStep" | "barsVisible" | "proposal" | "drawing" | "workspace" | "image" | "region" | "calibration" | "parts" | "sample" | "output" |
  "detected" | "dry" | "setup" | "operator" | "turned" | "tool" | "created" | "running";
export type TaskScene = "cell" | "tool" | "transfer" | "tray";
export interface Observer {
  history: { fact: TaskFact; value: string }[];
  trial?: { program: string; source: string; report: DryRunReport };
  scene?: TaskScene;
  attempt: symbol;
  key: string;
  step: number;
  facts: Partial<Record<TaskFact, string>>;
}
export const useTask = create<{ observer: Observer | null }>(() => ({ observer: null }));

// Leaving a project also expires pending reports if that project is later reopened.
useApp.subscribe((state, previous) => {
  const observer = useTask.getState().observer;
  if (observer && state.project !== previous.project && (!state.project || projectKey(state.project) !== observer.key)) {
    useTask.setState({ observer: null });
  }
});

export function observeTask(key: string, step: number, facts: Observer["facts"] = {}) {
  useTask.setState({ observer: { key, step, attempt: Symbol(), facts, history: [] } });
}

export function setTaskScene(scene?: TaskScene) {
  const observer = useTask.getState().observer;
  if (observer && observer.scene !== scene) useTask.setState({ observer: { ...observer, scene } });
}

const cameraInputs: TaskFact[] = ["sample", "region", "running"];

export function taskReporter() {
  const start = useTask.getState().observer;
  return (fact: TaskFact, value = "yes") => {
    const current = useTask.getState().observer;
    const { project } = useApp.getState();
    if (!start || !current || current.attempt !== start.attempt || !project || projectKey(project) !== start.key) return;
    if (fact === "detected" && cameraInputs.some(key => current.facts[key] !== start.facts[key])) return;
    const repeatedAction = fact === "home" || fact === "ready" || fact === "baseStep" || fact === "pinOn" ||
      fact === "pinOff" || fact === "driveRead" || fact === "reconciled";
    if (current.facts[fact] === value && (!repeatedAction || current.history.at(-1)?.fact === fact)) return;
    const facts = { ...current.facts, [fact]: value };
    const history = [...current.history.slice(-63), { fact, value }];
    const stopped = fact === "driveRead" && value === "stopped";
    if (stopped) {
      delete facts.reconciled;
      delete facts.runProof;
    }
    // Earlier camera results cannot verify a new sample, ROI or program run.
    if (cameraInputs.includes(fact) && !(fact === "running" && facts.qualified === value)) delete facts.detected;
    useTask.setState({ observer: { ...current, facts, history, trial: stopped ? undefined : current.trial } });
  };
}

// A successful preview belongs to one exact document and one attempt.
export function trialReporter() {
  const start = useTask.getState().observer;
  return (program: string, source: string, report?: DryRunReport) => {
    const current = useTask.getState().observer;
    if (!start || !current || current.attempt !== start.attempt || current.facts.created !== program) return;
    useTask.setState({ observer: { ...current, facts: { ...current.facts, runProof: undefined }, trial: report ? { program, source, report } : undefined } });
  };
}
