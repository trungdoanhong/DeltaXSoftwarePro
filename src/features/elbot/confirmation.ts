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
