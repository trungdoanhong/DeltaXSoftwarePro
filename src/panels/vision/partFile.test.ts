import * as THREE from "three";
import { describe, expect, it } from "vitest";
import { guessPose, mainFile, posed, sizeOf, sizeProblem, type LoadedPart } from "./partFile";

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
