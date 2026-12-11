import * as THREE from "three";
import { describe, expect, it } from "vitest";
import { guessPose, mainFile, posed, simplePart, sizeOf, sizeProblem, type LoadedPart } from "./partFile";

/** A box 40 × 20 × 8 in the file's units: X long, Z wide, Y high (glTF's way). */
const box = (x = 40, y = 8, z = 20): LoadedPart => ({
  object: new THREE.Mesh(new THREE.BoxGeometry(x, y, z), new THREE.MeshStandardMaterial()),
  format: "stl",
  name: "box",
  textured: false,
  triangles: 12,
  color: "#9aa4b2",
  missing: [],
});

describe("practice parts from 3D files", () => {
  it("measures the posed part in millimetres, its length along X", () => {
    expect(sizeOf(posed(box(), { unit: "mm", down: "-y", quarter: false }))).toEqual([40, 20, 8]);
    // A quarter turn: the length becomes the width.
    expect(sizeOf(posed(box(), { unit: "mm", down: "-y", quarter: true }))).toEqual([20, 40, 8]);
    // Laid on its −Z side (a CAD file with Z up): 20 high.
    expect(sizeOf(posed(box(), { unit: "mm", down: "-z", quarter: false }))).toEqual([40, 8, 20]);
    expect(sizeOf(posed(box(4, 0.8, 2), { unit: "cm", down: "-y", quarter: false }))).toEqual([40, 20, 8]);
  });

  it("puts the part's bottom at 0 and its outline's middle on the origin", () => {
    const part = box();
    part.object.position.set(100, 50, -30);
    const root = posed(part, { unit: "mm", down: "+x", quarter: false });
    const b = new THREE.Box3().setFromObject(root, true);
    expect(b.min.y).toBeCloseTo(0, 9);
    expect((b.min.x + b.max.x) / 2).toBeCloseTo(0, 9);
    expect((b.min.z + b.max.z) / 2).toBeCloseTo(0, 9);
  });

  it("guesses the unit from the format and the size, and refuses sizes the core refuses", () => {
    expect(guessPose("glb", new THREE.Vector3(0.04, 0.01, 0.02)).unit).toBe("m");
    expect(guessPose("stl", new THREE.Vector3(40, 20, 8))).toEqual({ unit: "mm", down: "-z", quarter: false });
    // A glTF drawn in millimetres all the same.
    expect(guessPose("gltf", new THREE.Vector3(40, 8, 20)).unit).toBe("mm");
    expect(sizeProblem([1, 20, 5])).toBe("small");
    expect(sizeProblem([900, 20, 5])).toBe("large");
    expect(sizeProblem([40, 20, 8])).toBeNull();
  });

  it("takes the model among the chosen files, not its textures", () => {
    expect(mainFile([{ name: "skin.png" }, { name: "Gear.OBJ" }, { name: "gear.mtl" }])?.name).toBe("Gear.OBJ");
    expect(mainFile([{ name: "skin.png" }])).toBeNull();
  });
});

describe("simple parts made in the window", () => {
  it("are sized as asked, and the photo's top lies towards the part's +Y (glTF −Z)", () => {
    const box = simplePart({ shape: "box", length: 40, width: 20, height: 8, color: "#ff8800", photo: null }, "Box");
    expect(sizeOf(posed(box, { unit: "mm", down: "-y", quarter: false }))).toEqual([40, 20, 8]);
    const disc = simplePart({ shape: "cylinder", length: 30, width: 30, height: 5, color: "#ff8800", photo: null }, "Disc");
    expect(sizeOf(posed(disc, { unit: "mm", down: "-y", quarter: false }))).toEqual([30, 30, 5]);
    // The top face of the box: the corner at +X, −Z has the photo's top right (u 1, v 1).
    const g = (box.object as THREE.Mesh).geometry;
    const top = g.groups[2];
    const pos = g.getAttribute("position");
    const uv = g.getAttribute("uv");
    const index = g.index!;
    let seen = false;
    for (let i = top.start; i < top.start + top.count; i++) {
      const k = index.getX(i);
      if (pos.getX(k) > 0 && pos.getZ(k) < 0) {
        expect([uv.getX(k), uv.getY(k)]).toEqual([1, 1]);
        seen = true;
      }
    }
    expect(seen).toBe(true);
  });

  it("lays the photo on a cylinder's top the same way as on a box", () => {
    const disc = simplePart({ shape: "cylinder", length: 30, width: 30, height: 5, color: "#ff8800", photo: null }, "Disc");
    const g = (disc.object as THREE.Mesh).geometry;
    const top = g.groups[1];
    const pos = g.getAttribute("position");
    const uv = g.getAttribute("uv");
    const index = g.index!;
    for (let i = top.start; i < top.start + top.count; i++) {
      const k = index.getX(i);
      if (Math.hypot(pos.getX(k), pos.getZ(k)) < 1) continue;
      // u grows with X, v with −Z.
      expect(uv.getX(k) - 0.5).toBeCloseTo(pos.getX(k) / 30, 5);
      expect(uv.getY(k) - 0.5).toBeCloseTo(-pos.getZ(k) / 30, 5);
    }
  });
});
