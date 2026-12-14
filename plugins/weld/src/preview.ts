import { torchLength } from "../../../shared/robot3d";
import type { App } from "../../sdk";
import type { RecordEntry } from "./model";
import { measure, type Run } from "./plan";

interface Selection {
  revision: number;
  device?: string;
  sourceId?: string;
  source: string | null;
  reviewed: boolean;
}

export function weldScene(runs:Run[], sourceId?:string) {
  const paths = runs.map(r => r.poses.map(p => p.point));
  return {
    start: paths[0][0], end: paths[0][paths[0].length-1], torchLength,
    ...(sourceId ? {sourceId} : {}),
    process:runs.map(({seam,options:{pre,current,crater,post}})=>({seam:seam+1,pre,current,crater,post})),
    runs:paths.length===1 && paths[0].length===2 ? undefined : paths,
  };
}

// The twin starts with fresh signals. Check the live selection before dispatch
// and again before delivering the result to either the scene or the job history.
export async function requestPreview(
  app: Pick<App,"dryRun">, refresh:()=>Promise<void>, selection:()=>Selection,
  runs:Run[], name:string, inline:boolean,
) {
  const {revision, device, sourceId, source, reviewed} = selection();
  if (!source || !device || !reviewed || !runs.length) return;
  const current = () => {
    const now = selection();
    return now.revision === revision && now.reviewed && now.device === device &&
      now.sourceId === sourceId && now.source === source;
  };
  await refresh();
  if (!current()) return;
  const weld = weldScene(runs,sourceId);
  const report = await app.dryRun({
    device, source, homed:true, path:true, pathPoints:3000, show:true, inline, name, scene:{weld},
  });
  if (!current()) return;
  const trace = report.devices.find(d => d.id === device)?.robot?.path ?? [];
  return {report,trace,weld,device};
}

export function previewRecords(runs:Run[], ok:boolean, simulatedMs:number):RecordEntry[] {
  const date = Date.now();
  return [...new Set(runs.map(r=>r.seam))].map(seam => {
    const subset = runs.filter(r=>r.seam===seam);
    const mm = subset.reduce((n,r)=>n+measure(r.poses.map(p=>p.point)),0);
    return {seam,date,ok,runs:subset.length,mm,seconds:simulatedMs/1000};
  });
}
