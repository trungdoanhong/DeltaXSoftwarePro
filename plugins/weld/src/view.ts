// An orthographic editor. Robot motion and collision checks belong to Workspace and the core.
import type { Job, Point } from "./model";

export const iso = { yaw: 0.55, pitch: 0.62 };
export function scene(job: Job, view: typeof iso) {
  const points = job.seams.flatMap(s => [s.start, s.end]);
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
  const line = (a: number[], b: number[], cls: string) =>
    `<line x1="${a[0]}" y1="${a[1]}" x2="${b[0]}" y2="${b[1]}" class="${cls}"/>`;
  const base = bounds[2][0];
  const gridAt = (u: number, v: number) => at([mid[0]+grid*u,mid[1]+grid*v,base]);
  let svg = "";
  for (let i=-5; i<=5; i++) {
    svg += line(gridAt(-5,i), gridAt(5,i), "grid") + line(gridAt(i,-5), gridAt(i,5), "grid");
  }
  for (const i of [...job.seams.keys()].sort((a,b) => Number(a===job.selected)-Number(b===job.selected))) {
    const s = job.seams[i], a = at(s.start), b = at(s.end);
    const active = i === job.selected;
    const angle = Math.atan2(b[1]-a[1], b[0]-a[0])*180/Math.PI;
    svg += `<g class="${active ? "active" : "other"}" data-pick="${i}">`;
    for (const p of [s.start, s.end]) svg += line(at(p), at([p[0],p[1],base]), "drop");
    svg += line(a,b,"hit") + line(a,b,"path");
    if (Math.hypot(a[0]-b[0],a[1]-b[1]) > 24) {
      svg += `<path transform="translate(${(a[0]+b[0])/2} ${(a[1]+b[1])/2}) rotate(${angle})" d="M-6 -7L8 0L-6 7Z"/>`;
    }
    for (const [k,p] of [a,b].entries()) {
      svg += `<circle cx="${p[0]}" cy="${p[1]}" r="${active?6:4}"/>`;
      if (active) svg += `<text x="${p[0]}" y="${p[1]+(k?23:-14)}" text-anchor="middle">${k?"B":"A"}</text>`;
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
