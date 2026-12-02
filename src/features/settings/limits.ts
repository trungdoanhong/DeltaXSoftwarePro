// Ranges the settings UI accepts. The mock backend enforces the same numbers, standing in
// for the core's own checks. OWNER: ui-workspace.

export const LIMITS = {
  /** Reply time limit for non-motion commands (ms). */
  commandTimeoutMs: { min: 200, max: 120_000 },
  /** Upper bound for one motion command (ms). */
  motionTimeoutMs: { min: 1_000, max: 600_000 },
  /** Jog feed (mm/s). */
  feed: { min: 1, max: 5_000 },
  /** One jog step (mm). */
  step: { min: 0.001, max: 500 },
  /** How many jog steps the control panel offers at most. */
  maxSteps: 8,
  /** Loopback port of the AI-control server. */
  port: { min: 1024, max: 65_535 },
} as const;
