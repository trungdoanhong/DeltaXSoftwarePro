// Architecture checks complement the core's camera and print round trips.
import { expect, it } from "vitest";
import ts from "typescript";

function read(path: string) {
  const text = ts.sys.readFile(path);
  if (!text) throw new Error(`Missing source: ${path}`);
  return text;
}

it("keeps simulation and device access out of the calibration calculations", () => {
  for (const unit of ["fit", "geometry", "detection"]) {
    const code = read(`crates/deltax-core/src/vision_home/${unit}.rs`).replace(/\/\/.*$/gm, "");
    expect(code, unit).not.toMatch(/\b(simulation|deltax_sim|Scene|Engine|DeviceManager|HomeView|OnceLock|TRAIN_BIAS|RESET_BIAS)\b/);
  }
});

it("keeps the vector writer independent of jobs, devices and paths", () => {
  const writer = read("crates/deltax-vision/src/document.rs").replace(/\/\/.*$/gm, "");
  expect(writer).not.toMatch(/\b(HomePrint|HomeBoard|VisionService|Engine|charuco|fs|PathBuf)\b/);
});

it("keeps application assets independent of the documentation tree", () => {
  const files = ts.sys.readDirectory("src", [".tsx", ".ts"], ["**/*.test.*"], ["**/*"]);
  expect(files.some((file) => file.endsWith("HomeBoards.tsx"))).toBe(true);
  const imports = files.flatMap((file) => ts.preProcessFile(read(file), true, true).importedFiles
    .filter(({ fileName }) => /(^|\/)docs\//.test(fileName))
    .map(({ fileName }) => `${file} → ${fileName}`));
  expect(imports).toEqual([]);
});

it("keeps camera work and job processing out of the project lifecycle module", () => {
  const lifecycle = read("crates/deltax-vision/src/service.rs");
  const handlers = ["set_camera_settings", "capture", "save_job", "teach", "allow_detector", "detect", "set_calibration"];
  for (const name of handlers) {
    expect(lifecycle).not.toMatch(new RegExp(`\\bfn\\s+${name}\\s*\\(`));
  }
});
