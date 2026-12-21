import type { Incident } from "./curriculum";

export type Remedy = "align" | "home" | "inspect" | "isolate" | "refill" | "exchange" | "calibrate" | "teach";
export const remedies: Remedy[] = ["inspect", "teach", "calibrate", "home", "refill", "align", "isolate", "exchange"];

export function incident(kind: Incident) {
  return {
    kind, homed: kind !== "stopped", offset: kind === "miss" ? 22 : 0,
    error: kind === "drift" ? 6 : 0, stock: kind === "empty" ? 0 : 3,
    capacity: kind === "full" ? 0 : 3, overlap: kind === "overlap",
    blue: kind !== "wrong", image: false, released: 0,
  };
}
export type Drill = ReturnType<typeof incident>;

// Changing the scene invalidates the image. One verification cycle consumes one
// actual simulated slot and part. No action in this exercise has a device handle.
export function correct(s: Drill, action: Remedy): Drill {
  if (s.released) return s;
  if (action === "inspect") return { ...s, image: s.homed && s.stock > 0 && !s.overlap && s.blue && s.error <= 0.5 };
  const next = { ...s, image: false };
  switch (action) {
    case "align": return { ...next, offset: 0 };
    case "home": return { ...next, homed: true };
    case "isolate": return { ...next, overlap: false };
    case "refill": return s.stock ? s : { ...next, stock: 3 };
    case "exchange": return s.capacity ? s : { ...next, capacity: 3 };
    case "calibrate": return { ...next, error: 0 };
    case "teach": return { ...next, blue: true };
  }
}

export function verifyCycle(s: Drill): Drill {
  if (s.released || !s.homed || !s.image || !s.stock || !s.capacity || !s.blue ||
    s.overlap || s.offset > 1 || s.error > 0.5) return s;
  return { ...s, image: false, stock: s.stock - 1, capacity: s.capacity - 1, released: 1 };
}

export const shapes = [
  { length: 32, width: 12, blue: true }, { length: 31, width: 12, blue: true },
  { length: 32, width: 13, blue: true }, { length: 32, width: 12, blue: false },
  { length: 32, width: 22, blue: true }, { length: 27, width: 12, blue: true },
];
export function classify(index: number, tolerance: number) {
  const model = shapes[index];
  const matches = shapes.map(item => model && model.blue === item.blue &&
    Math.abs(item.length - model.length) <= tolerance && Math.abs(item.width - model.width) <= tolerance);
  const good = matches.filter((v, i) => v && i < 3).length;
  const falsePositives = matches.filter((v, i) => v && i >= 3).length;
  return { good, falsePositives, matches, passed: good === 3 && falsePositives === 0 };
}
