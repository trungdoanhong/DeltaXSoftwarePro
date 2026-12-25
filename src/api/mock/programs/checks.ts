// The checks people gave programs, taken back like the core does (Shared::point_moved,
// Engine::update_device).
import { variablesNamed } from "../../programCheck";
import type { DeviceId, ProgramDoc, ProgramId, VarValue } from "../../types";
import { db, emit } from "../state";

export function forgetChecks(gone: (doc: ProgramDoc, on: DeviceId[]) => boolean) {
  for (const doc of [...db.programs.values()]) {
    if (!doc.meta.checkedOn || !gone(doc, doc.meta.checkedOn)) continue;
    const meta = { ...doc.meta, checkedOn: undefined };
    db.programs.set(meta.id, { ...doc, meta });
    emit({ kind: "program", program: meta });
  }
}

/** A saved point or list is another one now: who goes there was checked for the old one. */
export function pointMoved(name: string, writer: ProgramId | null) {
  const names = (doc: ProgramDoc) => [...variablesNamed(doc.source)].some((n) => n === name || n.startsWith(`${name}.`));
  forgetChecks((doc) => doc.meta.id !== writer && names(doc));
}

export const isPlace = (value: VarValue | undefined) => value?.type === "point3" || value?.type === "point2" || value?.type === "list";
