// What a project may be called. OWNER: ui-workspace.

/** Why a project name cannot be used, as an i18n key; null when it is fine. */
export function projectNameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "project.name.empty";
  if (/[\\/:*?"<>|]/.test(trimmed)) return "project.name.chars";
  if (trimmed.length > 80) return "project.name.long";
  return null;
}
