import { standardPack } from "../templates/packing";
import { parseNumber } from "../../components/format";
import { readyLine, type LineSetup } from "../templates/packingRun";

export const packingKey = "academy.packing.v1";
const objective = (answer: number, target: Partial<LineSetup> = {}, initial: Partial<LineSetup> = {}, run = false) =>
  ({ answer, target, initial, run });
const normal = readyLine(standardPack);

export const packingLessons = [
  objective(2),
  objective(4),
  objective(60, { infeed: 30, outfeed: 20 }),
  objective(.25),
  objective(160),
  objective(.25),
  objective(160, { bag: 40 }, { bag: 32 }),
  objective(0, { marked: true, incident: "hidden" }, { marked: false, incident: "hidden" }),
  objective(-25),
  objective(.25, { infeed: 40 }),
  objective(-12),
  objective(-135, { follow: true, align: true }, { follow: false, align: false }),
  objective(12.5, { outfeed: 20 }),
  objective(-78),
  objective(6, { rows: 2, columns: 3, bag: 40 }),
  objective(-36, { follow: true, outfeed: 28 }, { follow: false }),
  objective(4, { rows: 1, columns: 2 }, {}, true),
  objective(0, { incident: "normal" }, { incident: "reverse" }, true),
  objective(28, { infeed: 20, outfeed: 28, rows: 1, columns: 2 }, { infeed: 20, outfeed: 40 }, true),
  objective(2, normal, { bag: 32, length: 96, width: 60, rows: 2, columns: 1, infeed: 20,
    outfeed: 40, marked: false, follow: false, align: false }, true),
].map((row, i) => ({ ...row, id: i + 1, chapter: Math.floor(i / 4) }));

export const packingIds = packingLessons.map(l => l.id);
export type PackingLesson = typeof packingLessons[number];
export function setupFor(lesson: PackingLesson, demo: boolean): LineSetup {
  const p = { ...normal, ...(demo ? lesson.target : lesson.initial) };
  if (demo && lesson.id === 15) p.length = 144;
  if (demo && lesson.id === 18) p.incident = "reverse";
  return p;
}

export function packingCheck(lesson: PackingLesson, setup: LineSetup, answer: string, verified: boolean, sawFailure: boolean) {
  if (lesson.id === 18 && !sawFailure) return "recover";
  if (!Object.entries(lesson.target).every(([key, value]) => setup[key as keyof LineSetup] === value)) return "fail";
  if (lesson.run && !verified) return "end";
  return parseNumber(answer) === lesson.answer ? "ok" : "wrong";
}
