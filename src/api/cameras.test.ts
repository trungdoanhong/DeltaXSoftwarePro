import { describe, expect, it } from "vitest";
import { readRust } from "../testing/rust";
import { cameraOf } from "./cameras";

describe("a camera's id", () => {
  it("says what the camera is", () => {
    expect(cameraOf("sim")).toEqual({ kind: "simulated", rest: "sim", depth: false });
    expect(cameraOf("sim:bin")).toEqual({ kind: "simulated", rest: "bin", depth: true });
    expect(cameraOf("usb:FaceTime: HD")).toEqual({ kind: "usb", rest: "FaceTime: HD", depth: false });
    expect(cameraOf("depth:/a/b.png")).toEqual({ kind: "file", rest: "/a/b.png", depth: true });
    expect(cameraOf("3d:http://10.0.0.5")).toEqual({ kind: "network", rest: "http://10.0.0.5", depth: true });
    expect(cameraOf("u3v:77")).toEqual({ kind: "industrial", rest: "77", depth: false });
    expect(cameraOf("Old camera")).toEqual({ kind: "usb", rest: "Old camera", depth: false });
  });

  it("is read as the core reads it", () => {
    const source = readRust("crates/deltax-contract/src/vision.rs").text;
    const arms = [...source.slice(source.indexOf("pub fn of(id: &str)")).matchAll(/^\s+((?:"\w+"(?: \| )?)+) => \(Self::(\w+), rest\)/gm)];
    const core = arms.flatMap(([, names, kind]) => [...names.matchAll(/"(\w+)"/g)].map(([, name]) => [name, kind.toLowerCase()]));
    expect(core.length).toBe(8);
    for (const [prefix, kind] of core) expect(cameraOf(`${prefix}:x`).kind, prefix).toBe(kind);
  });
});
