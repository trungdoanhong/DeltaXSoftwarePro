import { startList as ordered } from "../../programState";
import type { ProgramMeta } from "../../types";
import { db } from "../state";

/** The programs Run project starts, in order. */
export function startList(): ProgramMeta[] {
  return ordered([...db.programs.values()].map((p) => p.meta));
}
