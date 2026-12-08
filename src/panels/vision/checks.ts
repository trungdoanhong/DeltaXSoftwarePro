// What the Parts step needs to check parts: new checks, their units and limits, what the
// picture measured for each, and where a pointer lands on a part's sample. OWNER: ui-vision.
import type { CheckKind, CheckResult, CheckUnit, FoundPart, PartCheck, VisionPart, VisionRegion } from "../../api/types";

type Xy = [number, number];

/** The kinds of check one part can have: drawn on its sample when found by its shape, its size otherwise. */
export type CheckTool = "distance" | "circle" | "present" | "compare" | "compareAll" | "learned" | "width" | "length";

export const SHAPE_TOOLS: CheckTool[] = ["distance", "circle", "present", "compare", "compareAll", "learned"];
export const LOOK_TOOLS: CheckTool[] = ["width", "length"];

/** Whether a tool is drawn as a line, as a box, or not at all (added at once). */
export const drawnAs = (tool: CheckTool): "line" | "box" | null =>
  tool === "distance" ? "line" : tool === "circle" || tool === "present" || tool === "compare" ? "box" : null;

/** The parts of a kind with checks switched on. */
export const checksOf = (part: VisionPart): PartCheck[] => (part.checks ?? []).filter((c) => c.enabled);

/** The name a check's value has in a program: what a variable name cannot hold becomes `_` (as the core does). */
export function checkKey(name: string): string {
  const key = name.trim().replace(/[^A-Za-z0-9]/g, "_");
  return /^[0-9]/.test(key) ? `_${key}` : key;
}

/** The kind of a new check made with `tool` from what was drawn (sample pixels). */
export function kindFor(tool: CheckTool, drawn: { from: Xy; to: Xy } | null): CheckKind | null {
  const box = (): VisionRegion | null => {
    if (!drawn) return null;
    const [x0, y0] = [Math.min(drawn.from[0], drawn.to[0]), Math.min(drawn.from[1], drawn.to[1])];
    const [w, h] = [Math.abs(drawn.to[0] - drawn.from[0]), Math.abs(drawn.to[1] - drawn.from[1])];
    return w >= 4 && h >= 4 ? { x: round1(x0), y: round1(y0), width: round1(w), height: round1(h) } : null;
  };
  switch (tool) {
    case "width":
      return { type: "width" };
    case "length":
      return { type: "length" };
    case "compareAll":
      return { type: "compare", area: null, threshold: 40 };
    case "learned":
      return { type: "learned", area: null, tolerance: 5, look: null };
    case "distance": {
      if (!drawn || Math.hypot(drawn.to[0] - drawn.from[0], drawn.to[1] - drawn.from[1]) < 3) return null;
      return { type: "distance", from: drawn.from.map(round1) as Xy, to: drawn.to.map(round1) as Xy };
    }
    case "circle": {
      const area = box();
      return area ? { type: "circle", area, maxOffset: null } : null;
    }
    case "present": {
      const area = box();
      return area ? { type: "present", area } : null;
    }
    case "compare": {
      const area = box();
      return area ? { type: "compare", area, threshold: 40 } : null;
    }
  }
}

const NAMES: Record<CheckKind["type"], string> = {
  width: "Width",
  length: "Length",
  distance: "Distance",
  circle: "Hole",
  present: "Present",
  compare: "Surface",
  learned: "Defects",
};

/**
 * A new check of `kind` for `part`: the next free number, a name programs can use, and limits
 * that need no calibration to make sense (a likeness of 70 %; no spot larger than 1 mm², or
 * 16 px² on a camera not calibrated). Lengths start without limits: type them from what the
 * picture measures.
 */
export function newCheck(part: VisionPart, kind: CheckKind, calibrated: boolean): PartCheck {
  const checks = part.checks ?? [];
  const id = Math.max(0, ...checks.map((c) => c.id)) + 1;
  const base = NAMES[kind.type];
  const taken = new Set(checks.map((c) => c.name.toLowerCase()));
  let name = base;
  for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${base}${n}`;
  const min = kind.type === "present" ? 70 : null;
  const max = kind.type === "compare" || kind.type === "learned" ? (calibrated ? 1 : 16) : null;
  return { id, name, kind, min, max, enabled: true };
}

/** The unit shown after a check's value and limits. */
export function unitOf(kind: CheckKind, calibrated: boolean): CheckUnit {
  if (kind.type === "present") return "percent";
  if (kind.type === "compare" || kind.type === "learned") return calibrated ? "mm2" : "px2";
  return calibrated ? "mm" : "px";
}

export const UNIT_LABEL: Record<CheckUnit, string> = { mm: "mm", px: "px", percent: "%", mm2: "mm²", px2: "px²" };

/** What the picture measured for check `id` of `part`: on the first part of that kind it checked. */
export function latestResult(found: readonly FoundPart[], part: number, id: number): CheckResult | null {
  for (const f of found) {
    if (f.part !== part || f.unclear) continue;
    const result = f.checks?.find((c) => c.check === id);
    if (result) return result;
  }
  return null;
}

/** How many parts of a kind passed and failed on the picture. */
export function passCount(found: readonly FoundPart[], part: number): { passed: number; failed: number } {
  let passed = 0;
  let failed = 0;
  for (const f of found) {
    if (f.part !== part || f.unclear || f.pass == null) continue;
    if (f.pass) passed++;
    else failed++;
  }
  return { passed, failed };
}

/** A value as it is shown: three significant places at most, its unit after it. */
export function showValue(value: number | null | undefined, unit: CheckUnit): string {
  if (value == null) return "—";
  const digits = unit === "percent" ? 0 : Math.abs(value) >= 100 ? 1 : Math.abs(value) >= 10 ? 2 : 3;
  return `${value.toFixed(digits)} ${UNIT_LABEL[unit]}`;
}

/** The sample pixel under a pointer over a picture of the sample shown `rect` large. */
export function toSamplePoint(clientX: number, clientY: number, rect: DOMRect, size: { width: number; height: number }): Xy {
  const x = ((clientX - rect.left) / rect.width) * size.width;
  const y = ((clientY - rect.top) / rect.height) * size.height;
  return [round1(clamp(x, 0, size.width)), round1(clamp(y, 0, size.height))];
}

/** Width and height of a PNG given as base64, read from its header; null when it is not one. */
export function pngSize(base64: string): { width: number; height: number } | null {
  if (!base64) return null;
  try {
    const head = atob(base64.slice(0, 44));
    if (head.slice(1, 4) !== "PNG") return null;
    const word = (at: number) => ((head.charCodeAt(at) << 24) | (head.charCodeAt(at + 1) << 16) | (head.charCodeAt(at + 2) << 8) | head.charCodeAt(at + 3)) >>> 0;
    const size = { width: word(16), height: word(20) };
    return size.width > 0 && size.height > 0 ? size : null;
  } catch {
    return null;
  }
}

/** How many good parts a check learned from good parts has learned (0 for any other check). */
export const partsLearned = (kind: CheckKind): number => (kind.type === "learned" ? (kind.look?.parts ?? 0) : 0);

/** Whether a part of the job checks something. */
export function hasChecks(parts: readonly VisionPart[]): boolean {
  return parts.some((p) => p.enabled && checksOf(p).length > 0);
}

const round1 = (v: number) => Math.round(v * 10) / 10;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
