// Practice parts from 3D files (stage 33): read a 3D file the user chose, with the files it
// refers to (textures, materials, buffers), turn it to lie the right way at the right size,
// and write it as the one kind of file the core reads: a GLB in metres, Y up.
// OWNER: ui-vision.
import * as THREE from "three";
import { GLTFExporter } from "three/addons/exporters/GLTFExporter.js";
import { ThreeMFLoader } from "three/addons/loaders/3MFLoader.js";
import { FBXLoader } from "three/addons/loaders/FBXLoader.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { MTLLoader } from "three/addons/loaders/MTLLoader.js";
import { OBJLoader } from "three/addons/loaders/OBJLoader.js";
import { PLYLoader } from "three/addons/loaders/PLYLoader.js";
import { STLLoader } from "three/addons/loaders/STLLoader.js";
import { TGALoader } from "three/addons/loaders/TGALoader.js";
import { USDLoader } from "three/addons/loaders/USDLoader.js";

export type PartFormat = "glb" | "gltf" | "obj" | "stl" | "fbx" | "3mf" | "ply" | "usdz";
/** The 3D files a part is made from, best first when several are chosen. */
export const PART_FORMATS: PartFormat[] = ["glb", "gltf", "fbx", "obj", "3mf", "usdz", "stl", "ply"];
/** What may come with a 3D file. */
export const PART_RESOURCES = ["mtl", "bin", "png", "jpg", "jpeg", "tga", "bmp", "webp"];

/** The most triangles and bytes of a part, as the core takes. */
export const MAX_TRIANGLES = 100_000;
export const MAX_BYTES = 20 * 1024 * 1024;
/** A part is 2 to 800 mm, as the core takes. */
export const MIN_SIZE_MM = 2;
export const MAX_SIZE_MM = 800;

export type Unit = "mm" | "cm" | "m" | "in";
export const UNITS: Unit[] = ["mm", "cm", "m", "in"];
const METRES: Record<Unit, number> = { mm: 0.001, cm: 0.01, m: 1, in: 0.0254 };

/** Which way of the file points down when the part lies on the table. */
export type Down = "-y" | "+y" | "-z" | "+z" | "-x" | "+x";
export const DOWNS: Down[] = ["-y", "-z", "+y", "+z", "-x", "+x"];

/** A 3D file read in the window. */
export interface LoadedPart {
  /** The model as read, in the file's own units and axes. */
  object: THREE.Object3D;
  /** The file's format, or "shape" for a part made in the window ([`simplePart`]). */
  format: PartFormat | "shape";
  /** The file's name without its extension. */
  name: string;
  textured: boolean;
  triangles: number;
  /** The colour of the first material, `#rrggbb`. */
  color: string;
  /** Files it refers to that were not chosen with it. */
  missing: string[];
}

/** How the part is turned and sized before it is sent. */
export interface PartPose {
  unit: Unit;
  down: Down;
  /** A quarter turn about the vertical: its length becomes its width. */
  quarter: boolean;
}

export const extensionOf = (name: string) => name.split(".").pop()?.toLowerCase() ?? "";
export const formatOf = (name: string): PartFormat | null => {
  const ext = extensionOf(name);
  return (PART_FORMATS as string[]).includes(ext) ? (ext as PartFormat) : null;
};
const baseName = (url: string) => decodeURIComponent(url.split("?")[0].split(/[\\/]/).pop() ?? "").toLowerCase();

/** The model file among the chosen files: the first in [`PART_FORMATS`]'s order. */
export function mainFile<T extends { name: string }>(files: readonly T[]): T | null {
  for (const format of PART_FORMATS) {
    const found = files.find((f) => formatOf(f.name) === format);
    if (found) return found;
  }
  return null;
}

/** A first guess of the file's unit and its down side, from its format and its size. */
export function guessPose(format: PartFormat | "shape", rawSize: THREE.Vector3): PartPose {
  if (format === "shape") return { unit: "mm", down: "-y", quarter: false };
  // glTF and USD are in metres with Y up; CAD exports (STL, 3MF, PLY) in mm with Z up.
  const yUp = format === "glb" || format === "gltf" || format === "obj" || format === "fbx" || format === "usdz";
  const first: Unit = format === "glb" || format === "gltf" || format === "usdz" ? "m" : format === "fbx" ? "cm" : "mm";
  const longest = Math.max(rawSize.x, rawSize.y, rawSize.z);
  const fits = (u: Unit) => {
    const mm = longest * METRES[u] * 1000;
    return mm >= 5 && mm <= 500;
  };
  const unit = fits(first) ? first : (UNITS.find(fits) ?? first);
  return { unit, down: yUp ? "-y" : "-z", quarter: false };
}

const DIRECTION: Record<Down, THREE.Vector3> = {
  "-y": new THREE.Vector3(0, -1, 0),
  "+y": new THREE.Vector3(0, 1, 0),
  "-z": new THREE.Vector3(0, 0, -1),
  "+z": new THREE.Vector3(0, 0, 1),
  "-x": new THREE.Vector3(-1, 0, 0),
  "+x": new THREE.Vector3(1, 0, 0),
};

/** The turn that puts the chosen side down (glTF's −Y), then the quarter turn about Y. */
export function poseQuaternion(pose: PartPose): THREE.Quaternion {
  const from = DIRECTION[pose.down];
  const down = new THREE.Vector3(0, -1, 0);
  const lay =
    from.dot(down) < -0.5
      ? new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), Math.PI)
      : new THREE.Quaternion().setFromUnitVectors(from, down);
  const quarter = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 1, 0), pose.quarter ? Math.PI / 2 : 0);
  return quarter.multiply(lay);
}

/**
 * The part posed: a group in metres, Y up, its outline centred on the origin and its bottom
 * at 0, holding the model as read.
 */
export function posed(part: LoadedPart, pose: PartPose): THREE.Group {
  const turn = new THREE.Group();
  turn.quaternion.copy(poseQuaternion(pose));
  turn.scale.setScalar(METRES[pose.unit]);
  turn.add(part.object);
  const box = new THREE.Box3().setFromObject(turn, true);
  const centre = box.getCenter(new THREE.Vector3());
  turn.position.set(-centre.x, -box.min.y, -centre.z);
  const root = new THREE.Group();
  root.name = part.name;
  root.add(turn);
  root.updateMatrixWorld(true);
  return root;
}

/** Length (along the part's direction, the file's X), width and height of a posed part, mm. */
export function sizeOf(root: THREE.Object3D): [number, number, number] {
  const size = new THREE.Box3().setFromObject(root, true).getSize(new THREE.Vector3());
  const mm = (v: number) => Math.round(v * 1000 * 10) / 10;
  return [mm(size.x), mm(size.z), mm(size.y)];
}

/** Why a part of this size cannot be used, or null. */
export function sizeProblem(size: [number, number, number]): "small" | "large" | null {
  if (Math.min(size[0], size[1]) < MIN_SIZE_MM) return "small";
  if (Math.max(...size) > MAX_SIZE_MM) return "large";
  return null;
}

/** Paint every material without a texture in this colour. */
export function paint(part: LoadedPart, color: string) {
  part.object.traverse((o) => {
    const mesh = o as THREE.Mesh;
    if (!mesh.isMesh) return;
    for (const m of [mesh.material].flat() as THREE.MeshStandardMaterial[]) {
      if (!m.map) {
        m.color.set(color);
        m.vertexColors = false;
        m.needsUpdate = true;
      }
    }
  });
}

/** Read a 3D file with the files that came with it. */
export async function loadPart(files: readonly File[]): Promise<LoadedPart> {
  const main = mainFile(files);
  if (!main) throw new Error("no-model");
  const format = formatOf(main.name) as PartFormat;
  const urls = new Map<string, string>();
  for (const f of files) urls.set(f.name.toLowerCase(), URL.createObjectURL(f));
  const missing = new Set<string>();
  const manager = new THREE.LoadingManager();
  manager.setURLModifier((url) => {
    if (/^(data|blob):/.test(url)) return url;
    const found = urls.get(baseName(url));
    if (!found) missing.add(baseName(url));
    return found ?? url;
  });
  manager.addHandler(/\.tga$/i, new TGALoader(manager));
  // Textures load after the model is read: wait for them, or for a little while.
  let pending = false;
  const loaded = new Promise<void>((resolve) => {
    manager.onLoad = () => resolve();
    manager.onError = (url) => missing.add(baseName(url));
  });
  manager.onStart = () => {
    pending = true;
  };
  const text = (f: File) => f.text();
  const buffer = await main.arrayBuffer();
  let object: THREE.Object3D;
  try {
    switch (format) {
      case "glb":
      case "gltf": {
        const gltf = await new GLTFLoader(manager).parseAsync(format === "glb" ? buffer : new TextDecoder().decode(buffer), "");
        object = gltf.scene;
        break;
      }
      case "obj": {
        const loader = new OBJLoader(manager);
        const mtl = files.find((f) => extensionOf(f.name) === "mtl");
        if (mtl) {
          const materials = new MTLLoader(manager).parse(await text(mtl), "");
          materials.preload();
          loader.setMaterials(materials);
        }
        object = loader.parse(new TextDecoder().decode(buffer));
        break;
      }
      case "fbx":
        object = new FBXLoader(manager).parse(buffer, "");
        break;
      case "3mf":
        object = new ThreeMFLoader(manager).parse(buffer);
        break;
      case "usdz":
        object = await new Promise<THREE.Object3D>((resolve, reject) => {
          new USDLoader(manager).parse(buffer, "", resolve, reject);
        });
        break;
      case "stl":
      case "ply": {
        const geometry = format === "stl" ? new STLLoader(manager).parse(buffer) : new PLYLoader(manager).parse(buffer);
        // STL files often carry zero normals: worked out from the faces.
        if (format === "stl" || !geometry.getAttribute("normal")) geometry.computeVertexNormals();
        const coloured = Boolean(geometry.getAttribute("color"));
        object = new THREE.Mesh(geometry, new THREE.MeshStandardMaterial({ color: coloured ? 0xffffff : 0x9aa4b2, vertexColors: coloured }));
        break;
      }
    }
  } catch (e) {
    for (const url of urls.values()) URL.revokeObjectURL(url);
    throw new Error(`unreadable: ${e instanceof Error ? e.message : String(e)}`);
  }
  if (pending) await Promise.race([loaded, new Promise((r) => setTimeout(r, 15000))]);
  // Animated files: as they stand, without bones.
  const meshes: THREE.Mesh[] = [];
  object.traverse((o) => {
    if ((o as THREE.Mesh).isMesh) meshes.push(o as THREE.Mesh);
  });
  if (meshes.length === 0) throw new Error("no-triangles");
  let triangles = 0;
  let textured = false;
  let color = "#9aa4b2";
  for (const mesh of meshes) {
    const g = mesh.geometry;
    triangles += Math.floor((g.index ? g.index.count : (g.getAttribute("position")?.count ?? 0)) / 3);
    mesh.material = ([mesh.material].flat() as THREE.Material[]).map(standard) as unknown as THREE.Material;
    if (Array.isArray(mesh.material) && mesh.material.length === 1) mesh.material = mesh.material[0];
    for (const m of [mesh.material].flat() as THREE.MeshStandardMaterial[]) {
      if (m.map) textured = true;
      else if (color === "#9aa4b2") color = `#${m.color.getHexString()}`;
    }
  }
  const name = main.name.replace(/\.[^.]+$/, "");
  return { object, format, name, textured, triangles, color, missing: [...missing].filter((m) => m && !urls.has(m)) };
}

/** A material the GLB keeps as it looks: its colour, its texture, its vertex colours. */
function standard(m: THREE.Material): THREE.Material {
  if (m instanceof THREE.MeshStandardMaterial || m instanceof THREE.MeshBasicMaterial) return m;
  const old = m as THREE.MeshPhongMaterial;
  const next = new THREE.MeshStandardMaterial({
    name: old.name,
    color: old.color ?? new THREE.Color(0x9aa4b2),
    map: old.map ?? null,
    vertexColors: old.vertexColors,
    transparent: old.transparent,
    opacity: old.opacity,
    alphaTest: old.alphaTest,
    side: old.side,
    roughness: 0.7,
    metalness: 0,
  });
  return next;
}

export type SimpleShape = "box" | "cylinder";
export const SIMPLE_SHAPES: SimpleShape[] = ["box", "cylinder"];

/** A part made in the window: a box or a cylinder, in mm. */
export interface SimpleSpec {
  shape: SimpleShape;
  /** Box: length (X) and width; cylinder: its diameter is `length`. */
  length: number;
  width: number;
  height: number;
  /** `#rrggbb`. */
  color: string;
  /** A photo of its top, stretched over the top face; null: plain colour. */
  photo: HTMLImageElement | HTMLCanvasElement | null;
}

/**
 * A box or a cylinder made from its sizes, Y up, in mm (pose it with unit "mm", down "-y").
 * A photo of the top is drawn on the top face, the other faces are in the colour.
 */
export function simplePart(spec: SimpleSpec, name: string): LoadedPart {
  const plain = () => new THREE.MeshStandardMaterial({ color: spec.color, roughness: 0.7, metalness: 0 });
  let top: THREE.Material = plain();
  if (spec.photo) {
    const texture = new THREE.Texture(spec.photo);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.needsUpdate = true;
    top = new THREE.MeshStandardMaterial({ color: 0xffffff, map: texture, roughness: 0.7, metalness: 0 });
  }
  let mesh: THREE.Mesh;
  if (spec.shape === "box") {
    // Faces: +X, −X, +Y (the top), −Y, +Z, −Z. The photo's top edge lies towards −Z (the
    // part's +Y, away from the viewer looking down with X to the right).
    const geometry = new THREE.BoxGeometry(spec.length, spec.height, spec.width);
    mesh = new THREE.Mesh(geometry, [plain(), plain(), top, plain(), plain(), plain()]);
  } else {
    // Groups: the side, the top, the bottom.
    const r = spec.length / 2;
    // Turned so that the photo's top lies towards −Z, as on the box.
    const geometry = new THREE.CylinderGeometry(r, r, spec.height, 64).rotateY(Math.PI / 2);
    mesh = new THREE.Mesh(geometry, [plain(), top, plain()]);
  }
  const g = mesh.geometry;
  const triangles = Math.floor((g.index ? g.index.count : g.getAttribute("position").count) / 3);
  return { object: mesh, format: "shape", name, textured: Boolean(spec.photo), triangles, color: spec.color, missing: [] };
}

/** A picture file read into an image the exporter can draw. */
export function imageOf(file: File): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file);
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error("not a picture"));
    };
    image.src = url;
  });
}

/** The posed part as a GLB, in base64. */
export async function toGlb(root: THREE.Object3D): Promise<{ base64: string; bytes: number }> {
  const out = await new GLTFExporter().parseAsync(root, { binary: true, maxTextureSize: 2048, onlyVisible: true, animations: [] });
  const blob = new Blob([out as ArrayBuffer], { type: "model/gltf-binary" });
  const url = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
  return { base64: url.slice(url.indexOf(",") + 1), bytes: blob.size };
}

/** A GLB in base64 read back for the 3D view. */
export async function fromGlb(base64: string): Promise<THREE.Object3D> {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const gltf = await new GLTFLoader().parseAsync(bytes.buffer, "");
  return gltf.scene;
}
