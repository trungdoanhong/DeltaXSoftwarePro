// Manual reads offered by the desktop Console. The protocol profile decides
// admission on the real link. Never infer a read from the command prefix.
export const elbotDiagnostics = [
  "M463", "Angle", "Position", "M211", "M212", "M213", "M214", "M216", "M431", "M433", "M437", "M462",
] as const;
export type ElbotDiagnostic = typeof elbotDiagnostics[number];

export function isElbotDiagnostic(line: string): line is ElbotDiagnostic {
  return elbotDiagnostics.some(code => code === line);
}
