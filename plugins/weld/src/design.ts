import type { App } from "../../sdk";
import { limit, sample, validJob, type Job, type Seam } from "./model";
import { extra, fitPart } from "./part";

export class Design {
  job: Job;
  private snapshots: Job[] = [];
  private pending = Promise.resolve();

  constructor(saved:Job|null, private storage:Pick<App,"save">) {
    if (saved !== null && !validJob(saved)) throw new Error("Invalid Weld design");
    const job = this.job = saved === null ? sample() : structuredClone(saved);
    job.part = job.part ? Object.assign({},extra,job.part) : fitPart(job);
  }

  // Capture the edit before queuing. A failed save must not block the next one.
  save() {
    const snapshot = structuredClone(this.job);
    const attempt = this.pending.then(() => this.storage.save(snapshot));
    this.pending = attempt.catch(()=>{});
    return attempt;
  }

  get canUndo() { return this.snapshots.length > 0; }
  get active() { return this.job.seams[this.job.selected]; }

  remember() {
    this.snapshots.push(structuredClone(this.job));
    if (this.snapshots.length > 50) this.snapshots.shift();
  }

  undo() {
    const previous = this.snapshots.pop();
    if (previous) this.job = {...previous,records:this.job.records};
  }

  add(seam:Seam) {
    if (this.job.seams.length >= limit || !validJob({seams:[seam],selected:0})) return false;
    this.remember();
    this.job.seams.push(seam);
    this.job.selected = this.job.seams.length-1;
    return true;
  }

  reorder(step:1|-1) {
    const job = this.job;
    const next = job.selected+step;
    if (!job.seams[next]) return;
    this.remember();
    const [seam] = job.seams.splice(job.selected,1);
    job.seams.splice(next,0,seam);
    job.selected = next;
  }

  remove() {
    const job = this.job;
    if (job.seams.length === 1) return;
    this.remember();
    job.seams.splice(job.selected,1);
    job.selected = Math.min(job.selected,job.seams.length-1);
  }

  reverse() {
    this.remember();
    const s = this.active;
    if (s.options?.work) s.options.work = -s.options.work;
    if (s.options?.travel) s.options.travel = -s.options.travel;
    s.via?.reverse();
    if (s.offsets && s.offsets.length>1) s.offsets=s.offsets.reverse().map(([pct,x,y,z])=>[100-pct,x,y,z]);
    [s.start,s.end] = [s.end,s.start];
  }
}
