// Visuals for simulated welds. Robot coordinates, Z up, millimetres.
// The plates are illustrative. Nothing here participates in collision checks or I/O.
import * as THREE from "three";
import type { DryRunPoint } from "./types";
import type { WeldPass } from "./types";
import { weldTrack } from "./track";

const Z = new THREE.Vector3(0, 0, 1);
const metal = (color: number) => new THREE.MeshStandardMaterial({ color, metalness: 0.64, roughness: 0.36 });
const solid = (color: number) => new THREE.MeshBasicMaterial({ color, toneMapped: false });

export const torchLength = 150;

// Axial samples and radii in mm approximate the visual tool for clearance checks.
// Stretch along the same local Z axis as the rendered torch.
export function torchClearance(length = torchLength) {
  const samples = [[6,1],[13,5],[19,8],[28,10],[40,12],[53,10],[71,9],[88,14],[103,20],[121,20],[139,26],[148,30]];
  return samples.map(([z,radius]) => [z * length / torchLength, radius] as const);
}

export function torchModel(length = torchLength) {
  const torch = new THREE.Group();
  // From contact point towards the flange. Wire, copper nozzle, insulator,
  // neck, cooling fins and mounting collar.
  function section(lo: number, hi: number, bottom: number, top: number, color: number) {
    const shape = new THREE.CylinderGeometry(top, bottom, hi - lo, 32);
    shape.rotateX(Math.PI / 2);
    const part = new THREE.Mesh(shape, metal(color));
    part.position.z = (lo + hi) / 2;
    torch.add(part);
  }
  section(5, 19, 1.2, 1.2, 0xffb670);
  section(12, 18, 4, 5, 0xc57a4b);
  section(16, 40, 8, 12, 0xec9059);
  section(40, 47, 12, 12, 0xb55d39);
  section(47, 55, 13, 13, 0x273241);
  section(55, 86, 8, 9, 0xe3e9ed);
  section(86, 97, 10, 18, 0x566174);
  section(97, 134, 18, 18, 0x1d2733);
  for (let i = 0; i < 5; i++) section(98 + 5*i, 101 + 5*i, 20, 20, 0x495666);
  section(123, 130, 19, 19, 0xf88532);
  section(134, 143, 24, 24, 0x909aa8);
  section(143, torchLength, 30, 30, 0x313e50);
  torch.scale.z = length / torchLength;
  return torch;
}

function arcModel() {
  const arc = new THREE.Group();
  const core = new THREE.Mesh(new THREE.SphereGeometry(4, 20, 12), solid(0xffffff));
  core.position.z = 3;
  core.scale.z = 1.45;
  const pool = new THREE.Mesh(new THREE.SphereGeometry(1, 24, 12), solid(0xff9a2e));
  pool.scale.set(8, 5, 2);
  const light = new THREE.PointLight(0x57bcff, 4200, 115, 2);
  light.position.z = 13;
  // A camera-facing falloff without a texture or post-processing pass.
  const glow = new THREE.Mesh(new THREE.PlaneGeometry(76, 76), new THREE.ShaderMaterial({
    transparent: true, depthWrite: false,
    vertexShader: `varying vec2 v;
      void main(){ v = uv - .5; vec4 p = modelViewMatrix * vec4(0.,0.,0.,1.);
        p.xy += position.xy; gl_Position = projectionMatrix * p; }`,
    fragmentShader: `varying vec2 v;
      void main(){ float r = length(v);
        gl_FragColor = vec4(mix(vec3(1.), vec3(.1,.66,1.),smoothstep(.02,.18,r)),pow(max(0.,1.-2.*r),2.4)); }`,
  }));
  glow.position.z = 5;
  const sparks = new THREE.InstancedMesh(new THREE.SphereGeometry(1, 6, 4), solid(0xffb338), 24);
  sparks.frustumCulled = false;
  arc.add(pool, core, glow, light, sparks);
  // The generic scene cleanup owns geometries and materials. Release instance buffers too.
  sparks.geometry.addEventListener("dispose", () => sparks.dispose());
  const spark = new THREE.Object3D();
  return { arc, animate(ms: number) {
    const time = ms / 1000;
    light.intensity = 4200 + 500 * Math.sin(31 * time);
    for (let i = 0; i < sparks.count; i++) {
      const angle = i * 2.4;
      const speed = 105 + (i * 53) % 170;
      const age = (time + i * 0.071) % 0.32;
      const z = speed * age - 830 * age * age;
      spark.position.set(180 * Math.cos(angle) * age, 135 * Math.sin(angle) * age, z);
      if (z > 0) spark.scale.set(0.75, 0.75, 2.8);
      else spark.scale.setScalar(0);
      spark.quaternion.setFromUnitVectors(Z, new THREE.Vector3(180 * Math.cos(angle), 135 * Math.sin(angle), speed - 1660 * age).normalize());
      spark.updateMatrix();
      sparks.setMatrixAt(i, spark.matrix);
    }
    sparks.instanceMatrix.needsUpdate = true;
  }};
}

export function buildWeld(pass: WeldPass, path: readonly DryRunPoint[]) {
  if (pass.runs) return buildRuns(pass,path,pass.runs);
  const track = weldTrack(pass, path);
  const group = new THREE.Group();
  const joint = new THREE.Group();
  const start = new THREE.Vector3(...pass.start);
  const end = new THREE.Vector3(...pass.end);
  const length = start.distanceTo(end);
  const along = end.clone().sub(start).normalize();
  const side = new THREE.Vector3().crossVectors(Z, along);
  if (side.lengthSq() < 1e-8) side.set(0, 1, 0);
  side.normalize();
  const normal = new THREE.Vector3().crossVectors(along, side);
  joint.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(along, side, normal));
  joint.position.copy(start);
  const torch = torchModel(pass.torchLength);
  group.add(joint, torch);
  const width = THREE.MathUtils.clamp(length * 0.38, 50, 150);
  for (const sign of [-1, 1]) {
    const geometry = new THREE.BoxGeometry(length + 52, width, 12);
    const plate = new THREE.Mesh(geometry, metal(sign < 0 ? 0x8999af : 0x9faec0));
    plate.position.set(length / 2, sign * (width / 2 + 1), -6);
    plate.add(new THREE.LineSegments(new THREE.EdgesGeometry(geometry), solid(0x485668)));
    joint.add(plate);
  }
  const guide = new THREE.Mesh(new THREE.BoxGeometry(1, 3, 1), solid(0x00cfff));
  const bead = new THREE.Mesh(new THREE.CylinderGeometry(3.8, 3.8, 1, 16).rotateZ(Math.PI / 2), metal(0xe8ae69));
  const { arc, animate } = arcModel();
  joint.add(guide, bead, arc);
  // Use the same camera side after reversing a path, so direction changes are visible.
  const direction = side.clone().multiplyScalar(side.y < 0 || (side.y === 0 && side.x > 0) ? 1 : -1);
  direction.addScaledVector(along, along.x < 0 ? -0.36 : 0.36).addScaledVector(normal, 0.55).normalize();
  const centre = start.clone().lerp(end, 0.5).addScaledVector(Z, pass.torchLength * 0.42);
  return {
    group, torch, arc, guide, bead, centre, direction,
    span: Math.max(length + 132, pass.torchLength * 2.1),
    update(t: number, p: Pick<DryRunPoint, "x" | "y" | "z">, flange: readonly number[] | null) {
      torch.position.set(p.x, p.y, p.z);
      // Both the tip and the joint angles come from the same dry-run sample.
      if (flange) torch.quaternion.setFromUnitVectors(Z, new THREE.Vector3(...flange).sub(torch.position).normalize());
      const { mm, arc: on } = track?.at(t, p) ?? { mm: 0, arc: false };
      guide.position.set((length + mm) / 2, 0, 1);
      guide.scale.x = length - mm;
      guide.visible = mm < length;
      bead.position.x = mm / 2;
      bead.scale.x = mm;
      bead.visible = mm > 0;
      arc.visible = on;
      if (on) {
        arc.position.x = mm;
        animate(t);
      }
    },
  };
}

// Curves and separated passes share a plate and two instanced strokes.
// Only the current segment has to be shortened as the replay advances.
export function buildRuns(pass: WeldPass, path: readonly DryRunPoint[], runs: NonNullable<WeldPass["runs"]>, withPlate = true,
  profile?: {width:number; height:number}[]) {
  const group = new THREE.Group(), torch = torchModel(pass.torchLength);
  const track = weldTrack(pass,path);
  const {arc,animate} = arcModel();
  const bounds = new THREE.Box3();
  let length = 0;
  const edges = runs.flatMap((run,index) => run.slice(1).map((p,i) => {
    const a = new THREE.Vector3(...run[i]), b = new THREE.Vector3(...p);
    bounds.expandByPoint(a).expandByPoint(b);
    const start = length;
    length += a.distanceTo(b);
    return {a,b,start,end:length,profile:profile?.[index]};
  }));
  const centre = bounds.getCenter(new THREE.Vector3()), size = bounds.getSize(new THREE.Vector3());
  if (withPlate) {
    const plate = new THREE.Mesh(new THREE.BoxGeometry(size.x+90,size.y+110,12),metal(0x889cb0));
    plate.position.set(centre.x,centre.y,bounds.min.z-6);
    plate.add(new THREE.LineSegments(new THREE.EdgesGeometry(plate.geometry),solid(0x485668)));
    group.add(plate);
  }
  centre.z += pass.torchLength*0.38;
  const stroke = (r:number, material:THREE.Material) => {
    const mesh = new THREE.InstancedMesh(new THREE.CylinderGeometry(r,r,1,12).rotateX(Math.PI/2),material,edges.length);
    mesh.geometry.addEventListener("dispose", () => mesh.dispose());
    mesh.frustumCulled = false;
    group.add(mesh);
    return mesh;
  };
  const guide = stroke(1.6,solid(0x00cfff)), bead = stroke(3.4,metal(0xe8ae69));
  const pose = new THREE.Object3D();
  function segment(mesh:typeof guide, i:number, part:number) {
    const {a,b,end,start} = edges[i];
    pose.position.copy(a).lerp(b,part/2);
    pose.quaternion.setFromUnitVectors(Z,b.clone().sub(a).normalize());
    const shape=mesh===bead ? edges[i].profile : undefined;
    if (shape) {
      const along=b.clone().sub(a).normalize();
      const side=Z.clone().cross(along);
      if (side.lengthSq()<1e-9) side.set(1,0,0);
      side.normalize();
      pose.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(side,along.clone().cross(side),along));
    }
    pose.scale.set(shape ? shape.width/6.8 : 1,shape ? shape.height/3.4 : 1,(end-start)*part);
    pose.updateMatrix();
    mesh.setMatrixAt(i,pose.matrix);
  }
  edges.forEach((_,i) => {segment(guide,i,1);segment(bead,i,1);});
  bead.count = 0;
  group.add(torch,arc);
  let partial = -1;
  return {
    group, torch, arc, guide, bead, centre,
    direction: new THREE.Vector3(0.36,1,0.65).normalize(),
    span: Math.max(size.length()+115, pass.torchLength*2.1),
    update(t:number,p:Pick<DryRunPoint,"x"|"y"|"z">,flange:readonly number[]|null) {
      torch.position.set(p.x,p.y,p.z);
      if (flange) torch.quaternion.setFromUnitVectors(Z,new THREE.Vector3(...flange).sub(torch.position).normalize());
      const {mm,arc:on} = track?.at(t,p) ?? {mm:0,arc:false};
      if (partial >= 0) segment(bead,partial,1);
      partial = edges.findIndex(e => e.end > mm);
      if (partial >= 0) {
        const e = edges[partial];
        segment(bead,partial,(mm-e.start)/(e.end-e.start));
      }
      bead.count = partial < 0 ? edges.length : partial+1;
      bead.instanceMatrix.needsUpdate = true;
      bead.visible = mm > 0;
      guide.visible = mm < length;
      arc.position.copy(torch.position);
      arc.visible = on;
      if (on) animate(t);
    },
  };
}
