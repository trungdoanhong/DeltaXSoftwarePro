// Registered measurements in robot axes. A single row is a fixture translation.
// Multiple rows describe the residual error along the nominal centreline, in order.
export type Offset = [percent:number,dx:number,dy:number,dz:number];
export function validOffsets(rows:Offset[]) {
  return Array.isArray(rows) && rows.length>0 && rows.length<=128 && rows.every((row,i)=>
    Array.isArray(row) && row.length===4 && row.every(Number.isFinite)
    && row.slice(1).every(v=>Math.abs(v)<=100) && (i===0 ? row[0]===0 : row[0]>rows[i-1][0]))
    && (rows.length===1 || rows[rows.length-1][0]===100);
}

export function readOffsets(text:string):Offset[]|null {
  if (text.length>16000) return null;
  const lines=text.trim().split(/\r?\n/);
  if (lines.shift()?.trim()!=="percent,dx,dy,dz") return null;
  const rows=lines.map(line=>line.split(",").map(v=>v.trim() ? Number(v) : NaN) as Offset);
  return validOffsets(rows) ? rows : null;
}
export function offsetAt(rows:Offset[],percent:number) {
  const i=rows.findIndex(row=>row[0]>=percent);
  if (i<1) return rows[i===0?0:rows.length-1].slice(1);
  const a=rows[i-1],b=rows[i],k=(percent-a[0])/(b[0]-a[0]);
  return a.slice(1).map((v,j)=>v+k*(b[j+1]-v));
}
