// An orthographic editor. Robot motion and collision checks belong to Workspace and the core.
import type { Job, Point } from "./model";

import { centreline, nodes, plan, round } from "./plan";

export const iso = { yaw: 0.55, pitch: 0.62 };
export function projection(job:Job,view:typeof iso) {
  const runs = plan([job.seams[job.selected]]).runs;
  const points = [...job.seams.flatMap(nodes),...runs.flatMap(r => [r.before,...r.poses,r.after].flatMap(p => p ? [p.point] : []))];
  const bounds = [0, 1, 2].map(i => {
    const values = points.map(p => p[i]);
    return [Math.min(...values), Math.max(...values)];
  });
  const mid = bounds.map(([a,b]) => (a+b)/2);
  const span = Math.max(20, ...bounds.map(([a,b]) => b-a));
  const unit = 10 ** Math.floor(Math.log10(span / 3));
  const grid = [1, 2, 5, 10].find(n => unit*n >= span / 9)! * unit;

  const { yaw, pitch } = view;
  const project = (x: number, y: number, z: number) => [
    x*Math.cos(yaw) + y*Math.sin(yaw),
    (x*Math.sin(yaw) - y*Math.cos(yaw))*Math.sin(pitch) - z*Math.cos(pitch),
  ];
  // Fit the selection in the view even when the seam is vertical.
  const extents = points.map(([x,y,z]) => project(x-mid[0],y-mid[1],z-mid[2]));
  const scale = Math.min(370/span, ...extents.map(([u,v]) =>
    Math.min(188/Math.max(0.01,Math.abs(u)), 115/Math.max(0.01,Math.abs(v)))));
  const at = ([x,y,z]: Point) => {
    const [u,v] = project(x-mid[0], y-mid[1], z-mid[2]);
    return [255 + u*scale, 148 + v*scale];
  };
  const shift = (origin:Point,dx:number,dy:number):Point => origin.map((v,i) => {
    const [x,y] = project(+(i===0),+(i===1),+(i===2));
    return round(v+(x*dx+y*dy)/scale);
  }) as Point;
  return {at,project,shift,grid,mid,base:bounds[2][0]};
}

export function scene(job: Job, view: typeof iso, camera=projection(job,view)) {
  const {at,project,grid,mid,base} = camera;
  const line = (a: number[], b: number[], cls: string) =>
    `<line x1="${a[0]}" y1="${a[1]}" x2="${b[0]}" y2="${b[1]}" class="${cls}"/>`;
  const gridAt = (u: number, v: number) => at([mid[0]+grid*u,mid[1]+grid*v,base]);
  let svg = "";
  for (let i=-5; i<=5; i++) {
    svg += line(gridAt(-5,i), gridAt(5,i), "grid") + line(gridAt(i,-5), gridAt(i,5), "grid");
  }
  for (const i of [...job.seams.keys()].sort((a,b) => Number(a===job.selected)-Number(b===job.selected))) {
    const s = job.seams[i], active = i === job.selected;
    const knots = nodes(s);
    const paths = active ? plan([s]).runs : [];
    const lines = paths.length ? paths.map(r=>r.poses.map(p=>p.point)) : [centreline(s)];
    svg += `<g class="${active ? "active" : "other"}" data-pick="${i}">`;
    for (const p of knots) svg += line(at(p), at([p[0],p[1],base]), "drop");
    for (const r of paths) {
      if (r.before) svg += line(at(r.before.point),at(r.poses[0].point),"drop");
      if (r.after) svg += line(at(r.after.point),at(r.poses[r.poses.length-1].point),"drop");
    }
    for (const path of lines) {
      const xy = (path.length ? path : knots).map(at);
      const pts = xy.join(" ");
      svg += `<polyline points="${pts}" class="hit"/><polyline points="${pts}" class="path"/>`;
      const j = Math.floor(xy.length/2), a = xy[j-1], b = xy[j];
      const angle = Math.atan2(b[1]-a[1], b[0]-a[0])*180/Math.PI;
      if (lines.length<12) svg += `<path transform="translate(${(a[0]+b[0])/2} ${(a[1]+b[1])/2}) rotate(${angle})" d="M-6 -8L9 0L-6 8Z"/>`;
    }
    for (const [k,p] of knots.map(at).entries()) {
      svg += `<circle cx="${p[0]}" cy="${p[1]}" r="${active?7:4}" ${active?'data-node="'+k+'"':''}/>`;
      if (active) svg += `<text x="${p[0]}" y="${p[1]+(k?23:-14)}" text-anchor="middle">${k===0?"A":k===knots.length-1?"B":k}</text>`;
    }
    svg += "</g>";
  }
  for (const [i,axis] of ["X","Y","Z"].entries()) {
    const [x,y] = project(+(i===0), +(i===1), +(i===2));
    if (Math.hypot(x,y)<0.1) continue;
    svg += `<g transform="translate(48 250)" style="color:${["#dc5345","#15996d","#3981db"][i]}">${line([0,0],[24*x,24*y],"axis")}<text x="${36*x}" y="${36*y+5}" text-anchor="middle">${axis}</text></g>`;
  }
  return svg + `<text x="492" y="284" text-anchor="end" class="unit">${grid} mm</text>`;
}
