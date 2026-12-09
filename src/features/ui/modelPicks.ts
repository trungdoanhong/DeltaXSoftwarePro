// The device models offered in a model picker: the sizes of one robot (Delta X S D400, D600,
// D800) are one choice with a size beside it, not three lines that differ by their last word.
// OWNER: ui-workspace.
import type { ProfileInfo } from "../../api/types";

export interface ModelSize {
  /** The profile of this size. */
  id: string;
  /** Its size in mm (400 for "Delta X S D400"). */
  mm: number;
}

export interface ModelChoice {
  /** The value of the choice in a select: the id of its first profile. */
  key: string;
  /** "Delta X S" for the sizes of one robot, else the profile's name. */
  name: string;
  kind: ProfileInfo["kind"];
  /** The profiles of the choice; more than one when it comes in sizes, smallest first. */
  sizes: ModelSize[];
}

/** "Delta X S D400" → ["Delta X S", 400]. */
const SIZED = /^(.*\S)\s+D(\d{3,4})$/;

/** The choices, in the order of their first profile. */
export function modelPicks(profiles: readonly ProfileInfo[]): ModelChoice[] {
  const choices: ModelChoice[] = [];
  const byGroup = new Map<string, ModelChoice>();
  for (const p of profiles) {
    const sized = SIZED.exec(p.name);
    if (!sized) {
      choices.push({ key: p.id, name: p.name, kind: p.kind, sizes: [{ id: p.id, mm: 0 }] });
      continue;
    }
    // One robot in several sizes: the same family, kind and name but the size.
    const group = `${p.family}\u0000${p.kind}\u0000${sized[1]}`;
    const size = { id: p.id, mm: Number(sized[2]) };
    const known = byGroup.get(group);
    if (known) {
      known.sizes.push(size);
      continue;
    }
    const choice: ModelChoice = { key: p.id, name: sized[1], kind: p.kind, sizes: [size] };
    byGroup.set(group, choice);
    choices.push(choice);
  }
  for (const choice of choices) {
    if (choice.sizes.length === 1) {
      // A lone size keeps its whole name ("Delta X S D400").
      const only = profiles.find((p) => p.id === choice.sizes[0].id);
      choice.name = only?.name ?? choice.name;
      choice.sizes[0].mm = 0;
      continue;
    }
    choice.sizes.sort((a, b) => a.mm - b.mm);
    choice.key = choice.sizes[0].id;
  }
  return choices;
}

/** The choice a profile belongs to. */
export function choiceOf(choices: readonly ModelChoice[], profile: string): ModelChoice | undefined {
  return choices.find((c) => c.sizes.some((s) => s.id === profile));
}

/**
 * The profile to pick when the choice `key` is chosen while `current` is picked: the same
 * profile when it is one of the choice's sizes, else the choice's first size.
 */
export function profileFor(choices: readonly ModelChoice[], key: string, current: string): string {
  const choice = choices.find((c) => c.key === key);
  if (!choice) return key;
  return choice.sizes.some((s) => s.id === current) ? current : choice.sizes[0].id;
}
