// The practice cameras and jobs in the user's language. The core names them in English: a
// camera is known by its id, a job by the name a program calls it by, which stays as it is
// with what it means beside it. OWNER: ui-vision.
import type { CameraInfo } from "../../api/types";

export type Translate = (key: string, vars?: Record<string, string | number>) => string;

const CAMERAS: Record<string, string> = {
  sim: "vision.camera.table",
  "sim:belt": "vision.camera.belt",
  "sim:shapes": "vision.camera.shapes",
  "sim:checks": "vision.camera.checks",
  "sim:codes": "vision.camera.codes",
  "sim:text": "vision.camera.text",
  "sim:shiny": "vision.camera.shiny",
  "sim:clear": "vision.camera.clear",
  "sim:bin": "vision.camera.bin",
  "sim:kinds": "vision.camera.kinds",
  "sim:arm": "vision.camera.arm",
  "sim:left": "vision.camera.left",
  "sim:right": "vision.camera.right",
};

const JOBS: Record<string, string> = {
  Practice: "vision.practiceJob.table",
  "Belt practice": "vision.practiceJob.belt",
  "Checks practice": "vision.practiceJob.checks",
  "Codes practice": "vision.practiceJob.codes",
  "Text practice": "vision.practiceJob.text",
  "Glossy practice": "vision.practiceJob.shiny",
  "Clear practice": "vision.practiceJob.clear",
  "Bin practice": "vision.practiceJob.bin",
  "Kinds practice": "vision.practiceJob.kinds",
  "Arm practice": "vision.practiceJob.arm",
  "Two cameras practice": "vision.practiceJob.wide",
};

/** A camera's name to show. */
export function cameraName(camera: Pick<CameraInfo, "id" | "name">, t: Translate): string {
  const key = CAMERAS[camera.id];
  return key ? t(key) : camera.name;
}

/** A job's name to choose it by: a practice job says what it is in another language than its name's. */
export function jobLabel(name: string, t: Translate): string {
  const key = JOBS[name];
  const said = key ? t(key) : name;
  return said === name ? name : `${name} (${said})`;
}
