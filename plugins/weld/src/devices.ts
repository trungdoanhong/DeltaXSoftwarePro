import type { App, DeviceInfo, Project, Robot } from "../../sdk";
import { sourceState } from "./model";

type Reader = Pick<App,"project"|"devices">;

export class WeldDevices {
  arms: Robot[] = [];
  arm?: Robot;
  sources: DeviceInfo[] = [];
  points: Project["points"] = [];
  error = false;
  // Keep the ID even if a source disappears. Only the operator can switch it.
  test: { id?: string } | null = null;
  private generation = 0;
  private reading = false;

  constructor(private app: Reader, private update: (changed:boolean, pointsChanged:boolean)=>void) {}

  get power() {
    const test = this.test;
    if (!test) return "off" as const;
    return this.sources.find(d => d.id === test.id);
  }

  get key() {
    return JSON.stringify([this.arm?.id, this.arm?.frames, this.test?.id, sourceState(this.power)]);
  }

  setTest(enabled:boolean) {
    this.cancel();
    this.test = enabled ? {} : null;
    this.sources = [];
  }

  selectArm(id:string) {
    this.arm = this.arms.find(r => r.id === id);
  }

  cancel() {
    this.generation++;
    this.reading = false;
  }

  // A full refresh supersedes a slow poll. Publish the project and source together.
  async refresh(full = true) {
    if (!full && (this.reading || (!this.test && !this.error))) return;
    const generation = ++this.generation;
    this.reading = true;
    const test = this.test;
    const previous = this.key;
    let pointsChanged = false;
    try {
      const project = full || this.error ? await this.app.project() : null;
      if (generation !== this.generation) return;
      const devices = test ? await this.app.devices() : [];
      if (generation !== this.generation) return;
      if (project) {
        pointsChanged = JSON.stringify(this.points) !== JSON.stringify(project.points);
        this.points = project.points;
        this.arms = project.robots.filter(r => r.model === "elbot" && r.arm && r.simulated && r.connected);
        this.arm = this.arms.find(r => r.id === this.arm?.id) ?? this.arms[0];
      }
      this.sources = devices.filter(d => d.model === "welder-sim" && d.simulated && d.kind === "io");
      if (test) test.id ??= (this.sources.find(d => d.connection === "connected") ?? this.sources[0])?.id;
      this.error = false;
    } catch {
      if (generation !== this.generation) return;
      this.arm = undefined;
      this.arms = [];
      this.sources = [];
      this.error = true;
    }
    this.reading = false;
    this.update(previous !== this.key, pointsChanged);
  }
}

export function watchDevices(app:App, devices:WeldDevices, invalidate:()=>void) {
  const off = app.onProjectChange(() => {
    invalidate();
    void devices.refresh();
  });
  const poll = window.setInterval(() => {
    if (!document.hidden) void devices.refresh(false);
  }, 1500);
  return () => {
    devices.cancel();
    window.clearInterval(poll);
    off();
  };
}
