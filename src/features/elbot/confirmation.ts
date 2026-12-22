import type { CommandRecord, DeviceId } from "../../api/types";

/** A completed request alone is not evidence that the drive cleared its fault. */
export function driveResetConfirmed(device: DeviceId, record: Pick<CommandRecord, "device" | "state" | "text" | "replies">): boolean {
  return record.device === device && record.state === "done" && record.text === "M208" &&
    record.replies.some((line) => /^DriveFault:(ResetOK|None)$/.test(line.trim())) &&
    !record.replies.some((line) => line.trim() === "DriveFault:ResetFail");
}

export function homeConfirmed(device: DeviceId, record: Pick<CommandRecord, "device" | "state" | "text" | "replies" | "error">): boolean {
  return record.device === device && record.state === "done" && !record.error && record.text === "M209" &&
    record.replies.some(line => line.trim().toUpperCase() === "OK");
}

/** Reject a partial, mixed or ambiguous bank instead of guessing PNP. */
export function reportedOutputMode(device: DeviceId, record: Pick<CommandRecord, "device" | "state" | "text" | "replies" | "error">) {
  if (record.device !== device || record.state !== "done" || record.error || record.text !== "M12") return null;
  const modes = record.replies.map(line => line.trim()).filter(line => line.startsWith("DO MODE:"));
  if (modes.length !== 1) return null;
  if (modes[0] === "DO MODE:1,1,1,1,1,1,1,1") return "pnp";
  if (modes[0] === "DO MODE:2,2,2,2,2,2,2,2") return "npn";
  return null;
}
