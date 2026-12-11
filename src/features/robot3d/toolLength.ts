// How long a robot's tool is, flange to tip: the robot's own setting (`toolLength`), else a
// usual tool of its kind. One place for it: the 3D view draws it, the Cell section shows the
// usual one while none is set. No three.js here, so the Control panel can read it.
// OWNER: ui-robot3d.

/** A usual tool of each kind, from its flange to its tip, mm: drawn while none is set. */
export const USUAL_TOOL_LENGTH: Record<string, number> = { vacuum: 48, gripper: 82, pen: 64, laser: 58, custom: 40, none: 0 };

/** The usual length of a tool of this kind; 0 for none or a kind not known. */
export function usualToolLength(kind: string | null | undefined): number {
  return (kind && USUAL_TOOL_LENGTH[kind]) || 0;
}

/** How long the tool is drawn: the length set for the robot, else a usual one of its kind. */
export function toolLengthOf(kind: string | null | undefined, set: number | null | undefined): number {
  if (!kind || kind === "none") return 0;
  return set != null && Number.isFinite(set) && set > 0 ? set : usualToolLength(kind);
}

/** Whether an arm's tool is set: a length or an offset, so the app reports its tip. */
export function armToolSet(set: number | null | undefined, offset: readonly number[] | null | undefined): boolean {
  return (set != null && Number.isFinite(set) && set > 0) || (offset ?? []).some((v) => Number.isFinite(v) && v !== 0);
}

/**
 * The tool an arm is drawn with: its kind (one that is set is drawn even when no kind is
 * chosen) and its length along the tool's axis (a set tool exactly as set, else a usual one).
 */
export function armTool(
  kind: string | null | undefined,
  set: number | null | undefined,
  offset: readonly number[] | null | undefined,
): { kind: string | null; length: number } {
  if (!armToolSet(set, offset)) return { kind: kind ?? null, length: toolLengthOf(kind, set) };
  const shown = !kind || kind === "none" ? "custom" : kind;
  return { kind: shown, length: set != null && Number.isFinite(set) && set > 0 ? set : 0 };
}
